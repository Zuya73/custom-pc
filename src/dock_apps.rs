//! Enumerate windows and resolve taskbar links off the compositor thread.
mod actions;
mod badges;
pub mod groups;
mod icons;
pub mod personal;
mod progress;
mod shell_drop;
pub(crate) use shell_drop::{start_drop, DropResult};
#[cfg(test)]
mod tests;
use crate::layer::wide;
pub(crate) use actions::focus;
use actions::pin_text;
pub use actions::{activate, context};
pub(crate) use badges::enabled as badges_enabled;
pub(crate) use badges::notification_counts;
pub use badges::notifications_enabled;
pub use icons::file_icon;
pub(crate) use icons::window_icon;
use progress::native_progress;
use std::{
    cell::RefCell,
    collections::HashMap,
    mem,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    rc::Rc,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};
#[cfg(test)]
pub use tests::{test_pin, test_windows};
use tiny_skia::Pixmap;
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        System::Com::*,
        UI::Shell::{IShellLinkW, ShellLink},
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::Threading::*,
    UI::{
        Controls::{ImageList_GetIcon, ILD_TRANSPARENT},
        Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_SYSICONINDEX},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, PartialEq)]
pub struct App {
    pub name: String,
    pub icon: Option<Pixmap>,
    pub active: bool,
    pub running: bool,
    pub notifications: u32,
    pub progress: Option<u8>,
    link: Option<PathBuf>,
    target: Option<PathBuf>,
    window: usize,
    pid: u32,
    siblings: Vec<usize>,
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn shortcut(path: &Path) -> Option<PathBuf> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(wide_path(path).as_ptr()), STGM_READ)
            .ok()?;
        let mut buf = [0; 1024];
        link.GetPath(&mut buf, null_mut(), 0).ok()?;
        let n = buf.iter().position(|v| *v == 0)?;
        (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}
fn executable(pid: u32) -> Option<PathBuf> {
    neon_platform::process::path_for_pid(pid).map(PathBuf::from)
}
type Id = (usize, u32);
unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 || hwnd == GetShellWindow() {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == GetCurrentProcessId() {
        return 1;
    }
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
        || (ex & WS_EX_APPWINDOW == 0 && !GetWindow(hwnd, GW_OWNER).is_null())
    {
        return 1;
    }
    let mut cloak = 0u32;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut cloak as *mut u32).cast(),
        4,
    );
    if cloak != 0 || GetWindowTextLengthW(hwnd) == 0 {
        return 1;
    }
    let mut buf = [0; 128];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), 128);
    if matches!(
        String::from_utf16_lossy(&buf[..n as usize]).as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "Shell_InputSwitchTopLevelWindow"
            | "TaskSwitcherWnd"
            | "MultitaskingViewFrame"
            | "NeonTokyoRustLayer"
    ) {
        return 1;
    }
    (*(data as *mut Vec<Id>)).push((hwnd as usize, pid));
    1
}

#[derive(serde::Serialize, serde::Deserialize, Default, Clone, PartialEq, Eq)]
#[serde(default)]
struct Preferences {
    added: Vec<PathBuf>,
    hidden: Vec<PathBuf>,
    order: Vec<PathBuf>,
}
impl Preferences {
    fn load(dir: &Path) -> std::io::Result<Self> {
        match std::fs::read(dir.join("dock.json")) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("dock.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, dir.join("dock.json"))
    }
    // Apply just the drag, keeping other monitors' changes, filtered pins and
    // keys outside this monitor's window list in their existing relative order.
    fn move_key(&mut self, list: &[App], from: usize, to: usize) {
        let Some(key) = list.get(to).and_then(App::key) else {
            return;
        };
        if from == to {
            return;
        }
        let anchor = |a: &&App| a.key().is_some_and(|p| p != key);
        let other = if from < to {
            list[..to].iter().rev().find(anchor)
        } else {
            list[to + 1..].iter().find(anchor)
        };
        let Some(other) = other.and_then(App::key) else {
            return;
        };
        self.order.retain(|p| p != key);
        for path in list.iter().filter_map(App::key) {
            if path != key && !self.order.contains(path) {
                self.order.push(path.clone());
            }
        }
        if let Some(i) = self.order.iter().position(|p| p == other) {
            self.order.insert(i + usize::from(from < to), key.clone());
        }
    }
    fn toggle(&mut self, path: &Path, unpin: bool) {
        self.added.retain(|p| p != path);
        self.hidden.retain(|p| p != path);
        if unpin {
            self.hidden.push(path.into());
        } else {
            self.added.push(path.into());
        }
    }
    fn sort(&self, apps: &mut [App]) {
        apps.sort_by_key(|app| {
            app.key()
                .and_then(|path| self.order.iter().position(|p| p == path))
                .unwrap_or(usize::MAX)
        });
    }
}
impl App {
    pub fn pinned(&self) -> bool {
        self.link.is_some()
    }
    pub fn same_slot(&self, other: &Self) -> bool {
        if self.link.is_some() {
            self.link == other.link
        } else {
            self.window != 0 && self.window == other.window && self.pid == other.pid
        }
    }
    fn key(&self) -> Option<&PathBuf> {
        self.link.as_ref().or(self.target.as_ref())
    }
    pub fn event_name(&self) -> Option<(usize, String)> {
        if !self.running {
            return None;
        }
        let name = self.key()?.file_stem()?.to_string_lossy().to_string();
        Some((self.window, name))
    }
    pub fn group_count(&self) -> usize {
        self.siblings.len()
    }
    pub fn preview_sources(&self) -> Vec<HWND> {
        if self.siblings.len() < 2 {
            return self.source().into_iter().collect();
        }
        self.siblings
            .iter()
            .filter(|&&id| belongs_to(id, self.pid))
            .map(|&id| id as HWND)
            .collect()
    }
    pub fn cycle_window(&self, back: bool) {
        let windows = self.preview_sources();
        if windows.len() < 2 {
            return;
        }
        let active = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) };
        let current = windows.iter().position(|&w| w == active);
        let target = windows[wheel_index(windows.len(), current, back)];
        if self.matches_preview(target) {
            focus(target)
        }
    }
    pub fn matches_preview(&self, h: HWND) -> bool {
        let id = h as usize;
        (id == self.window || self.siblings.contains(&id)) && belongs_to(id, self.pid)
    }
    pub fn preview_target(&self, h: HWND) -> Option<Self> {
        let id = h as usize;
        if !self.matches_preview(h) {
            return None;
        }
        let mut target = self.clone();
        target.window = id;
        Some(target)
    }
    pub fn source(&self) -> Option<HWND> {
        valid(self).then_some(self.window as HWND)
    }
}
// Use the measured process id, never a partial match on executable or title.
// The taskbar still keeps individually addressable windows. A context menu can
// also reach siblings that did not fit on a small display.
fn wheel_index(n: usize, pos: Option<usize>, back: bool) -> usize {
    match (pos, back) {
        (None, true) => n - 1,
        (None, false) => 0,
        (Some(i), true) => (i + n - 1) % n,
        (Some(i), false) => (i + 1) % n,
    }
}
fn sibling_windows(ids: &[Id]) -> HashMap<u32, Vec<usize>> {
    let mut groups = HashMap::<u32, Vec<usize>>::new();
    for &(hwnd, pid) in ids {
        if hwnd != 0 && pid != 0 {
            groups.entry(pid).or_default().push(hwnd);
        }
    }
    groups.retain(|_, group| group.len() > 1);
    groups
}
type WindowInfo = (Option<PathBuf>, Option<Pixmap>);
type Pin = (PathBuf, Option<PathBuf>, Option<Pixmap>);

// Some windows become visible before their icon or process path is available.
// Retry missing fields on the slow shell refresh without losing a resolved icon.
fn resolve_window(
    (path, icon): &mut WindowInfo,
    executable: impl FnOnce() -> Option<PathBuf>,
    image: impl FnOnce(Option<&Path>) -> Option<Pixmap>,
) {
    if path.is_none() {
        *path = executable();
    }
    if icon.is_none() {
        *icon = image(path.as_deref());
    }
}
struct Cache {
    badges: badges::Badges,
    prefs: Preferences,
    pinned: Vec<Pin>,
    refresh: Instant,
    order: Vec<Id>,
    windows: HashMap<Id, WindowInfo>,
}
impl Cache {
    fn pins(&mut self) {
        let Some(dir) = std::env::var_os("APPDATA") else {
            return;
        };
        let path = PathBuf::from(dir)
            .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        let mut links: Vec<_> = std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("lnk")))
            .collect();
        links.retain(|p| !self.prefs.hidden.contains(p));
        links.sort();
        for p in &self.prefs.added {
            if p.is_absolute() && p.is_file() && !links.contains(p) {
                links.push(p.clone())
            }
        }
        self.pinned.retain(|(p, _, _)| links.contains(p));
        for p in links {
            if let Some((_, _, image)) = self.pinned.iter_mut().find(|(path, _, _)| path == &p) {
                if image.is_none() {
                    *image = file_icon(&p);
                }
            } else {
                let target = if p.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe")) {
                    Some(p.clone())
                } else {
                    shortcut(&p)
                };
                let icon = file_icon(&p);
                self.pinned.push((p, target, icon));
            }
        }
    }
    fn scan(&mut self, limit: usize, progress: bool) -> Vec<App> {
        let now = Instant::now();
        let retry = now >= self.refresh;
        if retry {
            self.refresh = now + Duration::from_secs(8);
            self.pins();
        }
        let mut ids: Vec<Id> = Vec::new();
        unsafe {
            EnumWindows(Some(collect), (&mut ids as *mut Vec<Id>) as LPARAM);
        }
        self.windows.retain(|k, _| ids.contains(k));
        self.order.retain(|k| ids.contains(k));
        for id in ids {
            use std::collections::hash_map::Entry;
            let info = match self.windows.entry(id) {
                Entry::Vacant(slot) => {
                    self.order.push(id);
                    slot.insert(WindowInfo::default())
                }
                Entry::Occupied(slot) if retry => slot.into_mut(),
                Entry::Occupied(_) => continue,
            };
            resolve_window(
                info,
                || executable(id.1),
                |path| window_icon(id.0 as HWND).or_else(|| path.and_then(file_icon)),
            );
        }
        let front = unsafe { GetForegroundWindow() };
        let root = unsafe { GetAncestor(front, GA_ROOTOWNER) };
        let mut apps = Vec::new();
        let groups = sibling_windows(&self.order);
        let mut unused = self.order.clone();
        for (link, target, image) in &self.pinned {
            let name = link
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let found = unused.iter().position(|id| {
                let Some(path) = &self.windows[id].0 else {
                    return false;
                };
                if let Some(t) = target {
                    if path.as_os_str().eq_ignore_ascii_case(t.as_os_str()) {
                        return true;
                    }
                    if t.file_name()
                        .is_some_and(|f| f.eq_ignore_ascii_case("Update.exe"))
                    {
                        return t.parent().is_some_and(|parent| path.starts_with(parent));
                    }
                }
                false
            });
            let (window, pid) = found.map(|i| unused.remove(i)).unwrap_or_default();
            apps.push(App {
                name,
                icon: image
                    .clone()
                    .or_else(|| self.windows.get(&(window, pid))?.1.clone()),
                active: window != 0 && (window == front as usize || window == root as usize),
                running: window != 0,
                progress: if progress {
                    native_progress(window as HWND)
                } else {
                    None
                },
                window,
                pid,
                notifications: 0,
                siblings: groups.get(&pid).cloned().unwrap_or_default(),
                link: Some(link.clone()),
                target: target.clone(),
            });
        }
        for id in unused {
            let hwnd = id.0 as HWND;
            let mut buf = [0u16; 256];
            let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), 256) };
            if n == 0 {
                continue;
            }
            apps.push(App {
                name: String::from_utf16_lossy(&buf[..n as usize]),
                icon: self.windows[&id].1.clone(),
                active: front == hwnd || root == hwnd,
                running: true,
                progress: if progress {
                    native_progress(hwnd)
                } else {
                    None
                },
                window: id.0,
                pid: id.1,
                notifications: 0,
                siblings: groups.get(&id.1).cloned().unwrap_or_default(),
                link: None,
                target: self.windows[&id].0.clone(),
            });
        }
        if apps.len() > limit {
            self.prefs.sort(&mut apps);
            // Preserve a slot for the active window on small displays.
            if limit > 0 {
                if let Some(i) = apps
                    .iter()
                    .position(|a| a.active && a.running)
                    .filter(|i| *i >= limit)
                {
                    apps.swap(i, limit - 1)
                }
            }
            apps.truncate(limit);
        }
        self.badges.update(&mut apps);
        apps
    }
}
// All panels live on the UI thread. Scanners only receive immutable snapshots.
thread_local! {
    static PINS: Rc<RefCell<PinStore>> =
        Rc::new(RefCell::new(PinStore::open(crate::config::folder())));
}
pub(crate) fn poll_pin_error() -> Option<&'static str> {
    PINS.with(|pins| pins.borrow_mut().error.take())
}
struct PinStore {
    dir: PathBuf,
    current: Preferences,
    revision: u64,
    readable: bool,
    error: Option<&'static str>,
}
impl PinStore {
    fn open(dir: PathBuf) -> Self {
        let loaded = Preferences::load(&dir);
        Self {
            dir,
            readable: loaded.is_ok(),
            current: loaded.unwrap_or_default(),
            revision: 0,
            error: None,
        }
    }
    fn edit(&mut self, change: impl FnOnce(&mut Preferences)) -> bool {
        let mut next = if self.readable {
            self.current.clone()
        } else if let Ok(prefs) = Preferences::load(&self.dir) {
            prefs
        } else {
            self.error = Some("Не удалось прочитать закрепления панели");
            return false;
        };
        change(&mut next);
        if next == self.current && self.readable {
            return true;
        }
        if next.save(&self.dir).is_err() {
            self.error = Some("Не удалось сохранить закрепления панели");
            return false;
        }
        self.current = next;
        self.readable = true;
        self.revision = self.revision.wrapping_add(1);
        true
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct ScanVersion {
    explorer: u64,
    pins: u64,
}
// Keep every pin accessible in Start, including those outside the selected
// group. Running windows are never hidden by a pin filter.
fn arrange_rows(
    apps: &mut [App],
    set: usize,
    limit: usize,
    group: impl Fn(&App) -> usize,
    second: bool,
) -> usize {
    let show =
        |a: &App| a.running || ((set == 0 || group(a) == set) && !(second && personal::second(a)));
    if set != 0 || second {
        apps.sort_by_cached_key(|a| !show(a));
    }
    let visible = apps.iter().take(limit).take_while(|a| show(a)).count();
    if visible > 0 {
        if let Some(i) = apps
            .iter()
            .position(|a| a.active && a.running)
            .filter(|i| *i >= visible)
        {
            apps.swap(i, visible - 1)
        }
    }
    visible
}
pub struct Apps {
    pins: Rc<RefCell<PinStore>>,
    generation: u64,
    request: SyncSender<(ScanVersion, usize, Preferences, bool)>,
    ready: Receiver<(ScanVersion, Vec<App>)>,
    list: Vec<App>,
    visible: usize,
    set: usize,
    pub second: bool,
}
impl Apps {
    pub fn new() -> Self {
        let (request, rx) = mpsc::sync_channel::<(ScanVersion, usize, Preferences, bool)>(1);
        let (tx, ready) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            let mut cache = Cache {
                badges: Default::default(),
                pinned: Vec::new(),
                prefs: Preferences::default(),
                refresh: Instant::now(),
                order: Vec::new(),
                windows: HashMap::new(),
            };
            let mut generation = 0;
            while let Ok((token, limit, prefs, progress)) = rx.recv() {
                if token.explorer != generation {
                    generation = token.explorer;
                    cache.pinned.clear();
                    cache.windows.clear();
                    cache.order.clear();
                    cache.badges = Default::default();
                    cache.refresh = Instant::now();
                }
                if prefs != cache.prefs {
                    cache.prefs = prefs;
                    cache.refresh = Instant::now();
                }
                if tx.send((token, cache.scan(limit, progress))).is_err() {
                    break;
                }
            }
            if com {
                unsafe { CoUninitialize() }
            }
        });
        Self {
            request,
            pins: PINS.with(Rc::clone),
            generation: 0,
            ready,
            list: Vec::new(),
            visible: 0,
            set: 0,
            second: false,
        }
    }
    pub fn explorer_changed(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
    pub fn select(&mut self, set: usize, limit: usize) {
        self.set = set.min(groups::NAMES.len() - 1);
        if !badges::enabled() {
            for a in &mut self.list {
                a.notifications = 0;
            }
        }
        self.pins.borrow().current.sort(&mut self.list);
        self.visible = arrange_rows(&mut self.list, self.set, limit, groups::group, self.second);
    }
    pub fn visible(&self) -> usize {
        self.visible
    }
    #[cfg(test)]
    pub fn request(&mut self, limit: usize) {
        self.request_data(limit, true)
    }
    pub fn request_data(&mut self, limit: usize, progress: bool) {
        let pins = self.pins.borrow();
        let _ = self.request.try_send((
            ScanVersion {
                explorer: self.generation,
                pins: pins.revision,
            },
            limit.max(128),
            pins.current.clone(),
            progress,
        ));
    }
    #[cfg(test)]
    pub fn receive(&mut self, limit: usize) -> bool {
        self.update(limit, |_, _| {})
    }
    pub fn update(&mut self, limit: usize, replace: impl FnOnce(&[App], &[App])) -> bool {
        if let Ok((token, mut next)) = self.ready.try_recv() {
            if token.explorer != self.generation || token.pins != self.pins.borrow().revision {
                return false;
            }
            if !badges::enabled() {
                for a in &mut next {
                    a.notifications = 0;
                }
            }
            self.pins.borrow().current.sort(&mut next);
            let visible = arrange_rows(&mut next, self.set, limit, groups::group, self.second);
            personal::decorate(&mut next);
            if next != self.list || self.visible != visible {
                replace(&self.list[..self.visible], &next[..visible]);
                self.visible = visible;
                self.list = next;
                return true;
            }
        }
        false
    }
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from != to && from < self.list.len() && to < self.list.len() {
            let app = self.list.remove(from);
            self.list.insert(to, app);
        }
    }
    pub fn save_order(&mut self, from: usize, to: usize) -> bool {
        let saved = self
            .pins
            .borrow_mut()
            .edit(|p| p.move_key(&self.list, from, to));
        if !saved {
            self.reorder(to, from);
        }
        saved
    }
    pub fn try_pin(&mut self, path: &Path, unpin: bool) -> bool {
        self.pins.borrow_mut().edit(|p| p.toggle(path, unpin))
    }
    pub fn toggle_pin(&mut self, path: &Path, unpin: bool) {
        self.try_pin(path, unpin);
    }
    pub fn pin_entry(
        &mut self,
        path: &Path,
        owner: HWND,
        p: POINT,
        names: &[String],
        selected: Option<&str>,
    ) -> i32 {
        if !path.is_absolute() {
            return 0;
        }
        // Explorer copies a pinned shortcut into TaskBar. Recognize the copy
        // without modifying the original Explorer shortcut.
        let linked = self
            .list
            .iter()
            .filter_map(|app| app.link.as_deref())
            .find(|link| {
                *link == path
                    || (link.file_name() == path.file_name()
                        && path
                            .extension()
                            .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
                        && path.metadata().is_ok_and(|m| m.len() <= 1024 * 1024)
                        && link.metadata().is_ok_and(|m| m.len() <= 1024 * 1024)
                        && std::fs::read(path).is_ok_and(|bytes| {
                            std::fs::read(link).is_ok_and(|other| bytes == other)
                        }))
            })
            .map(Path::to_owned);
        let pinned = {
            let pins = self.pins.borrow();
            linked
                .as_ref()
                .is_some_and(|p| !pins.current.hidden.contains(p))
                || pins.current.added.iter().any(|p| p == path)
        };
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return 0;
            }
            AppendMenuW(menu, MF_STRING, 1, wide(pin_text(pinned)).as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, 2, wide("Новая папка в «Пуске»…").as_ptr());
            if selected.is_some() {
                AppendMenuW(menu, MF_STRING, 3, wide("Убрать из папки Neon").as_ptr());
            }
            if !names.is_empty() {
                let sub = CreatePopupMenu();
                if !sub.is_null() {
                    for (i, name) in names.iter().enumerate() {
                        AppendMenuW(
                            sub,
                            MF_STRING
                                | if Some(name.as_str()) == selected {
                                    MF_CHECKED
                                } else {
                                    0
                                },
                            10 + i,
                            wide(name).as_ptr(),
                        );
                    }
                    if AppendMenuW(menu, MF_POPUP, sub as usize, wide("В папку Neon").as_ptr()) == 0
                    {
                        DestroyMenu(sub);
                    }
                }
            }
            let cmd = crate::context_menu::track(menu, p, owner);

            if cmd == 1 {
                self.toggle_pin(linked.as_deref().unwrap_or(path), pinned);
            }
            cmd
        }
    }
    pub fn list(&self) -> &[App] {
        &self.list
    }
}
fn valid(app: &App) -> bool {
    belongs_to(app.window, app.pid)
}
fn belongs_to(window: usize, owner: u32) -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(window as HWND, &mut pid);
    }
    pid != 0 && pid == owner
}
