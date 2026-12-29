//! Local Start menu. Never interpret a search string as an executable or a URI.
#[path = "dock_calc.rs"]
mod calc;
#[path = "dock_collections.rs"]
mod collections;
#[path = "dock_commands.rs"]
mod commands;
#[cfg(test)]
#[path = "dock_showcase.rs"]
mod showcase;
use crate::{
    dock_apps::{self, App},
    draw::{
        circle, edge, fill, gradient, line, round, solid, text, Fonts, Ink, ICE, LILAC, PALE, PINK,
        WHITE,
    },
    layer::wide,
};
use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use tiny_skia::{PathBuilder, Pixmap, PixmapPaint, Transform};
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL};

pub const W: i32 = 704;
pub const H: i32 = 688;
const QUICK: [&str; 4] = [
    "Избранное",
    "Параметры",
    "Диспетчер задач",
    "Все приложения",
];
const T: Transform = Transform {
    sx: 1.,
    sy: 1.,
    kx: 0.,
    ky: 0.,
    tx: 0.,
    ty: 0.,
};
const MUTED: Ink = [187, 170, 213, 255];
thread_local! {static DEADLINE:std::cell::Cell<Option<Instant>>=const{std::cell::Cell::new(None)};}
pub(crate) fn cancel_timer() {
    DEADLINE.set(None);
}
fn timer_minutes() -> Option<u64> {
    DEADLINE.get().map(|t| {
        t.saturating_duration_since(Instant::now())
            .as_secs()
            .div_ceil(60)
            .max(1)
    })
}
pub(super) fn check_timer(now: Instant) -> bool {
    if let Some(t) = DEADLINE.get().filter(|t| *t <= now) {
        cancel_timer();
        // A suspended PC must not shut down unexpectedly when it wakes hours later.
        if now.duration_since(t) < Duration::from_secs(8) {
            #[cfg(not(test))]
            crate::ui::power_confirmed(30);
            return true;
        }
    }
    false
}

struct Entry {
    name: String,
    folded: String,
    path: PathBuf,
}
fn folder(csidl: u32) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let hr = unsafe { SHGetFolderPathW(null_mut(), csidl as i32, null_mut(), 0, buf.as_mut_ptr()) };
    let n = buf.iter().position(|&x| x == 0)?;
    (hr == 0 && n != 0).then(|| PathBuf::from(OsString::from_wide(&buf[..n])))
}
fn scan(dir: &Path, depth: u8, out: &mut Vec<Entry>) {
    let Ok(items) = fs::read_dir(dir) else { return };
    for f in items.flatten() {
        let Ok(meta) = f.metadata() else { continue };
        if meta.file_attributes() & 0x406 != 0 {
            continue;
        } // skip hidden/system files and reparse points
        let path = f.path();
        if meta.is_dir() {
            if depth < 8
                && !path
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("Startup"))
            {
                scan(&path, depth + 1, out);
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "lnk" | "appref-ms" | "exe") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let folded = name.to_lowercase();
        if folded.starts_with("uninstall") || folded.starts_with("удалить ") {
            continue;
        }
        out.push(Entry {
            name: name.to_owned(),
            folded,
            path,
        });
    }
}
enum Update {
    Index(Vec<Entry>),
    Icon(PathBuf, Pixmap),
}
fn index() -> Receiver<Update> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut entries = Vec::new();
        for id in [CSIDL_PROGRAMS, CSIDL_COMMON_PROGRAMS] {
            if let Some(dir) = folder(id) {
                scan(&dir, 0, &mut entries);
            }
        }
        // Some system actions do not have a Start Menu shortcut.
        if let Some(system) = folder(CSIDL_SYSTEM) {
            entries.push(Entry {
                name: "Диспетчер задач".into(),
                folded: "диспетчер задач".into(),
                path: system.join("Taskmgr.exe"),
            });
        }
        entries.push(Entry {
            name: "Параметры".into(),
            folded: "параметры".into(),
            path: PathBuf::from("ms-settings:"),
        });
        for (name, path) in crate::search::settings() {
            entries.push(Entry {
                name: name.into(),
                folded: name.to_lowercase(),
                path: path.into(),
            });
        }
        entries.sort_by(|a, b| a.folded.cmp(&b.folded));
        entries.dedup_by(|a, b| a.folded == b.folded);
        let paths: Vec<_> = entries
            .iter()
            .filter(|e| e.path.is_absolute())
            .map(|e| e.path.clone())
            .collect();
        if tx.send(Update::Index(entries)).is_err() {
            return;
        }
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        for path in paths {
            if let Some(icon) = dock_apps::file_icon(&path) {
                if tx.send(Update::Icon(path, icon)).is_err() {
                    break;
                }
            }
        }
        if com {
            unsafe { CoUninitialize() }
        }
    });
    rx
}
fn open(path: &Path) -> bool {
    let target: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}
fn quick(i: usize) -> bool {
    match i {
        0 => folder(CSIDL_PERSONAL).is_some_and(|p| open(&p)),
        1 => open(Path::new("ms-settings:")),
        2 => folder(CSIDL_SYSTEM).is_some_and(|p| open(&p.join("Taskmgr.exe"))),
        3 => open(Path::new("shell:AppsFolder")),
        _ => false,
    }
}
#[path = "dock_lookup.rs"]
pub(crate) mod lookup;
use lookup::rank;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Answer,
    FolderDialog(bool),
    Favorite(usize),
    RemoveFavorite(usize),
    AddFolder,
    Folders,
    Search,
    Close,
    Clear,
    Group(usize),
    Pin(usize),
    Item(usize),
    Pins(i32),
    Page(i32),
    Quick(usize),
    Center,
    Power,
    PowerAction(usize),
    Delay(u64),
    ConfirmPower(bool),
    Dismiss,
}
fn group(path: &Path) -> &str {
    if !path.is_absolute() {
        return "Параметры Windows";
    }
    match path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
    {
        Some(dir) if !dir.eq_ignore_ascii_case("Programs") => dir,
        _ => "Программы",
    }
}
#[derive(Default)]
enum View {
    #[default]
    All,
    Folders,
    Folder(String),
}
pub struct Launcher {
    owner: windows_sys::Win32::Foundation::HWND,
    tool: calc::Tool,
    answer: Option<calc::Answer>,
    favorites: bool,
    pub dirs: Vec<PathBuf>,
    favorite_index: usize,
    picker: Option<Receiver<Option<PathBuf>>>,
    backdrop: Option<(bool, Pixmap)>,
    view: View,
    folders: Vec<(String, usize)>,
    pub acrylic: bool,
    entries: Vec<Entry>,
    icons: HashMap<PathBuf, Pixmap>,
    updates: Receiver<Update>,
    scanned: Instant,
    results: Vec<usize>,
    query: String,
    selected: usize,
    pins: usize,
    group: usize,
    pub dock_group: usize,
    dragging: bool,
    magnification: [f32; 8],
    pub columns: usize,
    pub icon_style: u8,
    custom: collections::Collections,
    creating: Option<(PathBuf, String)>,
    frame: Instant,
    hits: Vec<(Hit, [i32; 4])>,
    dirty: bool,
    loading: bool,
    focus: bool,
    failed: bool,
    recent: Vec<PathBuf>,
    history: bool,
    pub pending_panel: Option<usize>,
    power: Option<usize>,
    confirm: Option<usize>,
    approve: bool,
    pressed_confirm: bool,
    delay: u64,
    timer_label: Option<u64>,
}
pub(crate) fn pick_dir() -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::*,
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
            SIGDN_FILESYSPATH,
        },
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let path = (|| {
            let picker: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            picker
                .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            picker.Show(None).ok()?;
            let s = picker
                .GetResult()
                .ok()?
                .GetDisplayName(SIGDN_FILESYSPATH)
                .ok()?;
            let path = PathBuf::from(OsString::from_wide(s.as_wide()));
            CoTaskMemFree(Some(s.0.cast()));
            Some(path)
        })();
        CoUninitialize();
        path
    }
}
impl Launcher {
    fn favorite_file() -> PathBuf {
        crate::config::folder().join("favorite-folders.json")
    }
    pub fn load_dirs(&mut self) {
        self.dirs = fs::read(Self::favorite_file())
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok())
            .unwrap_or_else(|| {
                [CSIDL_PERSONAL, CSIDL_MYPICTURES, CSIDL_MYMUSIC]
                    .into_iter()
                    .filter_map(folder)
                    .collect()
            });
        self.dirs.retain(|p| p.is_absolute());
        self.dirs.truncate(8)
    }
    fn save_dirs(&mut self) {
        let dir = crate::config::folder();
        let tmp = dir.join("favorite-folders.tmp");
        self.failed = (|| -> std::io::Result<()> {
            fs::create_dir_all(dir)?;
            fs::write(&tmp, serde_json::to_vec(&self.dirs)?)?;
            fs::rename(tmp, Self::favorite_file())
        })()
        .is_err();
    }
    pub fn favorite_open(&mut self, i: usize) -> bool {
        if let Some(path) = self.dirs.get(i) {
            self.failed = !path.is_dir() || !open(path);
            return !self.failed;
        }
        if self.picker.is_none() && self.dirs.len() < 8 {
            let (tx, rx) = mpsc::channel();
            self.picker = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(pick_dir());
            });
            return true;
        }
        false
    }
    pub fn add_favorites(&mut self, dirs: Vec<PathBuf>) {
        self.load_dirs();
        for p in dirs {
            if self.dirs.len() < 8 && p.is_absolute() && p.is_dir() && !self.dirs.contains(&p) {
                self.dirs.push(p);
            }
        }
        self.save_dirs();
        self.dirty = true;
    }
    pub fn new() -> Self {
        Self::with_index(index())
    }
    fn with_index(updates: Receiver<Update>) -> Self {
        Self {
            backdrop: None,
            owner: null_mut(),
            tool: calc::Tool::default(),
            answer: None,
            favorites: false,
            dirs: Vec::new(),
            favorite_index: 0,
            picker: None,
            view: View::All,
            folders: Vec::new(),
            acrylic: false,
            entries: Vec::new(),
            icons: HashMap::new(),
            updates,
            scanned: Instant::now(),
            results: Vec::new(),
            query: String::new(),
            selected: 0,
            pins: 0,
            group: 0,
            dock_group: 0,
            dragging: false,
            magnification: [0.; 8],
            columns: 6,
            icon_style: 0,
            custom: Default::default(),
            creating: None,
            frame: Instant::now(),
            hits: Vec::new(),
            dirty: true,
            loading: true,
            focus: false,
            failed: false,
            recent: Vec::new(),
            history: false,
            pending_panel: None,
            power: None,
            confirm: None,
            approve: false,
            pressed_confirm: false,
            delay: 0,
            timer_label: None,
        }
    }
    pub fn bind(&mut self, owner: windows_sys::Win32::Foundation::HWND) {
        self.owner = owner;
    }
    fn copy_answer(&mut self) {
        if let Some(a) = self.answer.as_mut() {
            if let Some(v) = a.value.as_deref() {
                let ok = calc::copy(v, self.owner);
                let note = if ok {
                    "Скопировано"
                } else {
                    "Не удалось скопировать"
                };
                a.info = format!(
                    "{}  •  {note}",
                    a.info.split("  •  ").next().unwrap_or_default()
                );
                self.dirty = true;
            }
        }
    }
    pub fn show(&mut self, search: bool) {
        self.favorites = false;
        if self.scanned.elapsed() > Duration::from_secs(120) {
            self.updates = index();
            self.scanned = Instant::now();
            self.loading = true;
        }
        self.hits.clear();
        self.power = None;
        self.confirm = None;
        self.pressed_confirm = false;
        self.query.clear();
        self.view = View::All;
        self.pins = 0;
        self.group = 0;
        self.magnification = [0.; 8];
        self.creating = None;
        self.dragging = false;
        self.focus = search;
        self.filter();
    }
    fn switch_folders(&mut self) {
        self.custom = collections::Collections::read();
        self.view = match &self.view {
            View::Folders => View::All,
            View::All | View::Folder(_) => View::Folders,
        };
        self.filter()
    }
    fn filter(&mut self) {
        // Old hit regions may point at a different shortcut after re-indexing.
        self.hits.clear();
        if self.commands() {
            self.filter_commands();
            return;
        }
        self.answer = self.tool.eval(&self.query);
        if self.answer.is_some() {
            self.results.clear();
            self.dirty = true;
            self.selected = 0;
            self.failed = false;
            return;
        }
        if self.query.is_empty() && matches!(self.view, View::Folders) {
            let mut groups = std::collections::BTreeMap::new();
            for entry in &self.entries {
                *groups
                    .entry(group(&entry.path).to_owned())
                    .or_insert(0usize) += 1;
                if let Some(name) = self.custom.find(&entry.path) {
                    *groups
                        .entry(format!("{}{name}", collections::PREFIX))
                        .or_insert(0usize) += 1;
                }
            }
            self.folders = groups.into_iter().collect();
            self.folders
                .sort_by_key(|(name, _)| !name.starts_with(collections::PREFIX));
            self.results = (0..self.folders.len()).collect();
            self.selected = 0;
            self.failed = false;
            self.dirty = true;
            return;
        }
        let q = self.query.trim().to_lowercase();
        let other = lookup::alternate(&q);
        let mut matches: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                !self.query.is_empty()
                    || match &self.view {
                        View::Folder(dir) => {
                            if let Some(name) = dir.strip_prefix(collections::PREFIX) {
                                self.custom.find(&e.path) == Some(name)
                            } else {
                                dir == group(&e.path)
                            }
                        }
                        _ => true,
                    }
            })
            .filter_map(|(i, e)| lookup::score(&e.folded, &q, other.as_deref()).map(|r| (r, i)))
            .collect();
        matches.sort_by_key(|&(priority, idx)| {
            let recent = if q.is_empty() {
                self.recent
                    .iter()
                    .position(|p| *p == self.entries[idx].path)
            } else {
                None
            };
            (priority, recent.unwrap_or(usize::MAX), idx)
        });
        self.results = matches.into_iter().map(|(_, i)| i).collect();
        self.selected = 0;
        self.failed = false;
        self.dirty = true;
    }
    fn per_page(&self) -> usize {
        if self.query.is_empty() {
            12
        } else {
            18
        }
    }
    fn page(&mut self, delta: i32) {
        let n = self.per_page();
        let pages = self.results.len().div_ceil(n).max(1);
        self.selected = (self.selected / n)
            .saturating_add_signed(delta as isize)
            .min(pages - 1)
            * n;
        self.dirty = true;
    }
    pub fn poll_picker(&mut self) {
        if let Some(rx) = &self.picker {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    self.picker = None;
                    self.add_favorites(vec![path]);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => self.picker = None,
            }
        }
    }
    pub fn tick(&mut self) -> bool {
        let timer = timer_minutes();
        if self.timer_label != timer {
            self.timer_label = timer;
            self.dirty = true;
        }
        if self.tool.tick() {
            self.answer = self.tool.eval(&self.query);
            self.dirty = true;
        }
        while let Ok(update) = self.updates.try_recv() {
            match update {
                Update::Index(entries) => {
                    self.entries = entries;
                    self.icons.clear();
                    self.loading = false;
                    self.filter();
                }
                Update::Icon(path, icon) => {
                    if !self.dirty
                        && !self.commands()
                        && !(self.query.is_empty() && matches!(self.view, View::Folders))
                    {
                        let n = self.per_page();
                        self.dirty = self
                            .results
                            .iter()
                            .skip(self.selected / n * n)
                            .take(n)
                            .any(|&i| self.entries[i].path == path);
                    }
                    self.icons.insert(path, icon);
                }
            }
        }
        std::mem::take(&mut self.dirty)
    }
    fn launch(&mut self, i: usize) -> bool {
        let Some(&j) = self.results.get(i) else {
            return false;
        };
        if self.commands() {
            return self.run_command(j);
        }
        if self.query.is_empty() && matches!(self.view, View::Folders) {
            self.view = View::Folder(self.folders[j].0.clone());
            self.filter();
            return false;
        }
        let path = &self.entries[j].path;
        self.failed = !open(path);
        if !self.failed {
            crate::feedback::play(crate::feedback::Cue::Tap);
            if self.history {
                self.recent.retain(|p| p != path);
                self.recent.insert(0, path.clone());
                self.recent.truncate(4);
            }
        }
        self.dirty = true;
        !self.failed
    }
    pub fn key(&mut self, vk: u32) -> bool {
        if self.creating.is_some() {
            self.edit_folder(vk);
            return false;
        }
        if self.confirm.is_some() {
            self.dirty = true;
            match vk {
                0x1b | 8 => self.confirm = None,
                9 => self.approve = !self.approve,
                0x25 => self.approve = false,
                0x27 => self.approve = true,
                0x0d => return self.resolve_power(self.approve),
                _ => {}
            }
            return false;
        }
        if self.favorites {
            self.dirty = true;
            match vk {
                0x1b | 8 => self.favorites = false,
                0x26 => self.favorite_index = self.favorite_index.saturating_sub(1),
                0x28 => self.favorite_index = (self.favorite_index + 1).min(self.dirs.len()),
                0x0d => return self.favorite_open(self.favorite_index),
                _ => {}
            }
            return false;
        }
        if vk == 0x0d && self.answer.is_some() {
            self.copy_answer();
            return false;
        }
        if let Some(i) = self.power {
            self.dirty = true;
            match vk {
                0x1b => self.power = None,
                0x26 => self.power = Some((i + 2) % 3),
                0x28 => self.power = Some((i + 1) % 3),
                0x0d => return self.invoke_power(i),
                _ => {}
            }
            return false;
        }
        let last = self.results.len().saturating_sub(1);
        self.failed = false;
        match vk {
            8 | 0x1b if self.query.is_empty() && !matches!(self.view, View::All) => {
                self.switch_folders()
            }
            0x1b => return true,
            0x0d => return self.launch(self.selected),
            8 => {
                self.query.pop();
                self.filter()
            }
            0x21 => self.page(-1),
            0x22 => self.page(1),
            0x24 => self.selected = 0,
            0x23 => self.selected = last,
            0x25 => self.selected = self.selected.saturating_sub(1),
            0x27 => self.selected = (self.selected + 1).min(last),
            0x26 => self.selected = self.selected.saturating_sub(2),
            0x28 => self.selected = (self.selected + 2).min(last),
            _ => return false,
        }
        self.dirty = true;
        false
    }
    pub fn character(&mut self, ch: char) {
        if let Some((_, s)) = &mut self.creating {
            if !ch.is_control() && s.chars().count() < 26 {
                s.push(ch);
                self.failed = false;
                self.dirty = true;
            }
            return;
        }
        if !self.favorites
            && self.confirm.is_none()
            && self.power.is_none()
            && !ch.is_control()
            && self.query.chars().count() < 96
        {
            self.focus = true;
            self.query.push(ch);
            self.filter();
        }
    }
    pub fn invalidate(&mut self) {
        self.backdrop = None;
    }
    pub fn hover_changed(&self, old: Option<(i32, i32)>, new: Option<(i32, i32)>) -> bool {
        let target = |pt: Option<(i32, i32)>| pt.and_then(|(x, y)| self.hit(x, y));
        target(old) != target(new)
    }
    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| within(*r, (x, y)))
            .map(|(h, _)| *h)
    }
    pub fn entry(&self, x: i32, y: i32) -> Option<&Path> {
        if self.commands() {
            return None;
        }
        if self.query.is_empty() && matches!(self.view, View::Folders) {
            return None;
        }
        if let Some(Hit::Item(i)) = self.hit(x, y) {
            return Some(&self.entries[*self.results.get(i)?].path);
        }
        None
    }
    pub fn drag_state(&mut self, active: bool) {
        if self.dragging != active {
            self.dirty = true;
            self.dragging = active;
        }
    }
    pub fn group_at(&self, x: i32, y: i32) -> Option<usize> {
        if let Some(Hit::Group(idx)) = self.hit(x, y) {
            Some(idx)
        } else {
            None
        }
    }
    pub fn after_drop(&mut self, group: usize, index: usize, apps: &[App]) {
        self.select_group(group);
        self.pins = apps
            .iter()
            .take(index)
            .filter(|a| group == 0 || dock_apps::groups::group(a) == group)
            .count()
            / self.columns;
        self.hits.clear();
    }
    pub fn animate(&mut self, mouse: Option<(i32, i32)>, enabled: bool) -> bool {
        let now = Instant::now();
        let k = 1. - (-24. * now.duration_since(self.frame).as_secs_f32().min(0.025)).exp();
        self.frame = now;
        let slot = mouse.and_then(|(x, y)| {
            self.pin(x, y)
                .map(|_| ((x - 30).max(0) as usize * self.columns / 648).min(self.columns - 1))
        });
        let mut changed = false;
        for (i, v) in self.magnification.iter_mut().enumerate() {
            let goal = if enabled && slot == Some(i) {
                if self.dragging {
                    -0.45
                } else {
                    1.
                }
            } else {
                0.
            };
            if *v != goal {
                *v = if !enabled || (*v - goal).abs() < 0.008 {
                    goal
                } else {
                    *v + (goal - *v) * k
                };
                changed = true;
            }
        }
        changed
    }
    pub fn select_group(&mut self, idx: usize) {
        self.group = idx;
        self.pins = 0;
        self.dirty = true;
    }
    pub fn pin(&self, x: i32, y: i32) -> Option<usize> {
        if let Some(Hit::Pin(i)) = self.hit(x, y) {
            Some(i)
        } else {
            None
        }
    }
    fn invoke_power(&mut self, i: usize) -> bool {
        if self.power.take().is_some() && i < 3 {
            self.confirm_power(i + 28);
        }
        false
    }
    pub fn confirm_power(&mut self, action: usize) {
        if !(28..=30).contains(&action) {
            return;
        }
        self.power = None;
        self.favorites = false;
        self.delay = 0;
        self.creating = None;
        self.confirm = Some(action);
        self.approve = false;
        self.pressed_confirm = false;
        self.hits.clear();
        self.dirty = true;
    }
    fn resolve_power(&mut self, approve: bool) -> bool {
        self.dirty = true;
        self.pressed_confirm = false;
        let Some(action) = self.confirm.take() else {
            return false;
        };
        let valid = approve && (28..=30).contains(&action);
        if valid && action == 30 && matches!(self.delay, 15 | 30 | 60) {
            DEADLINE.set(Some(Instant::now() + Duration::from_secs(self.delay * 60)));
            self.delay = 0;
            self.hits.clear();
            return true;
        }
        #[cfg(not(test))]
        if valid {
            crate::ui::power_confirmed(action);
        }
        valid
    }
    pub fn press(&mut self, x: i32, y: i32) {
        self.pressed_confirm =
            self.confirm.is_some() && self.hit(x, y) == Some(Hit::ConfirmPower(true));
    }
    pub fn release(&mut self) {
        self.pressed_confirm = false;
    }
    pub fn click(&mut self, x: i32, y: i32, apps: &[App]) -> bool {
        self.dirty = true;
        let hit = self.hit(x, y);
        self.failed = false;
        match hit {
            Some(Hit::FolderDialog(ok)) => self.edit_folder(if ok { 13 } else { 27 }),
            Some(Hit::ConfirmPower(yes)) => {
                if !yes || self.pressed_confirm {
                    return self.resolve_power(yes);
                }
            }
            Some(Hit::Folders) => self.switch_folders(),
            Some(Hit::Dismiss) => {
                self.power = None;
                self.confirm = None;
                self.pressed_confirm = false;
                self.favorites = false;
            }
            Some(Hit::Favorite(i)) => return self.favorite_open(i),
            Some(Hit::AddFolder) => return self.favorite_open(self.dirs.len()),
            Some(Hit::RemoveFavorite(i)) => {
                if i < self.dirs.len() {
                    self.dirs.remove(i);
                    self.favorite_index = self.favorite_index.min(self.dirs.len());
                    self.save_dirs();
                }
            }
            Some(Hit::Answer) => self.copy_answer(),
            Some(Hit::Power) => self.power = Some(0),
            Some(Hit::PowerAction(i)) => return self.invoke_power(i),
            Some(Hit::Delay(0)) => {
                cancel_timer();
                self.power = None;
                self.hits.clear();
            }
            Some(Hit::Delay(m)) => {
                if self.power.is_some() && matches!(m, 15 | 30 | 60) {
                    self.confirm_power(30);
                    self.delay = m;
                }
            }
            Some(Hit::Center) => {
                crate::ui::open_center();
                return true;
            }
            Some(Hit::Quick(0)) if self.commands() => {
                self.query.clear();
                self.filter()
            }
            Some(Hit::Quick(0)) if !self.query.trim().is_empty() => {
                crate::search::files(&self.query);
                return true;
            }
            Some(Hit::Quick(0)) => {
                self.load_dirs();
                self.favorites = true;
                self.favorite_index = 0;
            }
            Some(Hit::Search) => self.focus = true,
            Some(Hit::Close) => return true,
            Some(Hit::Clear) => {
                self.query.clear();
                self.filter()
            }
            Some(Hit::Group(i)) => self.select_group(i),
            Some(Hit::Pin(i)) => {
                if let Some(app) = apps.get(i) {
                    dock_apps::activate(app);
                    return true;
                }
            }
            Some(Hit::Pins(delta)) => {
                self.pins = self
                    .pins
                    .saturating_add_signed(delta as isize)
                    .min(apps.len().saturating_sub(1) / self.columns)
            }
            Some(Hit::Page(delta)) => self.page(delta),
            Some(Hit::Item(i)) => return self.launch(i),
            Some(Hit::Quick(i)) => {
                self.failed = !quick(i);
                return !self.failed;
            }
            None => {}
        }
        false
    }
    pub fn draw(&mut self, fonts: &Fonts, apps: &[App], cursor: Option<(i32, i32)>) -> Pixmap {
        let body = round(4., 4., W as f32 - 8., H as f32 - 8., 23.);
        if self
            .backdrop
            .as_ref()
            .is_some_and(|(acrylic, _)| *acrylic != self.acrylic)
        {
            self.backdrop = None;
        }
        let commands = self.commands();
        let mut b = self
            .backdrop
            .get_or_insert_with(|| {
                let mut b = Pixmap::new(W as u32, H as u32).unwrap();
                // Limit the effect of a bright backdrop to 10 levels per channel.
                let a = if self.acrylic { 245 } else { 253 };
                fill(
                    &mut b,
                    &body,
                    &gradient(
                        20.,
                        0.,
                        352.,
                        680.,
                        &[[46, 27, 65, a], [26, 18, 44, a], [17, 13, 31, a]],
                    ),
                    T,
                );
                line(&mut b, &body, &edge(W as f32, H as f32), 1.6, T);
                (self.acrylic, b)
            })
            .1
            .clone();
        self.hits.clear();
        let n = self.per_page();
        let mut hit = |kind, rect| {
            self.hits.push((kind, rect));
            cursor.is_some_and(|p| within(rect, p))
        };
        let hover = hit(Hit::Search, [28, 24, 648, 47]);
        let search = round(28., 24., 648., 47., 15.);
        fill(&mut b, &search, &solid([17, 12, 32, 235]), T);
        line(
            &mut b,
            &search,
            &solid(if self.focus || hover {
                LILAC
            } else {
                [106, 79, 141, 255]
            }),
            1.2,
            T,
        );
        line(
            &mut b,
            &PathBuilder::from_circle(48., 46., 7.).unwrap(),
            &solid(PINK),
            2.,
            T,
        );
        stroke(&mut b, &[(53., 51.), (58., 56.)], PINK);
        if self.query.is_empty() {
            label(
                &mut b,
                fonts,
                "Приложения, 15 км в м, 100 USD в RUB или /команда",
                (73, 47, 520),
                16.,
                MUTED,
            );
            let ink = if hit(Hit::Close, [626, 27, 45, 41]) {
                PINK
            } else {
                LILAC
            };
            text(&mut b, &fonts.semibold, "Esc", (647., 47.), 13., 0., ink);
            if self.focus {
                stroke(&mut b, &[(69., 39.), (69., 55.)], PINK)
            }
        } else {
            let mut visible = self.query.as_str();
            while width(fonts, visible, 16.) > 536. {
                visible = &visible[visible.chars().next().unwrap().len_utf8()..]
            }
            label(&mut b, fonts, visible, (73, 47, 552), 16., WHITE);
            let x = 76. + width(fonts, visible, 16.);
            stroke(&mut b, &[(x, 38.), (x, 56.)], PINK);
            let c = if hit(Hit::Clear, [628, 28, 44, 39]) {
                PINK
            } else {
                PALE
            };
            stroke(&mut b, &[(645., 42.), (655., 52.)], c);
            stroke(&mut b, &[(645., 52.), (655., 42.)], c);
        }
        let top = if self.query.is_empty() && !apps.is_empty() {
            label(&mut b, fonts, "Закрепления", (32, 96, 142), 15., WHITE);
            label(
                &mut b,
                fonts,
                "ПКМ: группа на панель",
                (32, 115, 145),
                11.,
                PALE,
            );

            let members: Vec<_> = apps
                .iter()
                .enumerate()
                .filter(|(_, a)| self.group == 0 || dock_apps::groups::group(a) == self.group)
                .collect();
            let cols = self.columns;
            self.pins = self.pins.min(members.len().saturating_sub(1) / cols);
            let pages = members.len().div_ceil(cols);
            for (i, name) in dock_apps::groups::NAMES.iter().enumerate() {
                let x = 30 + i as i32 * 130;
                let r = [x, 215, 124, 32];
                let over = hit(Hit::Group(i), r);
                let active = self.group == i;
                let path = round(x as f32, 215., 124., 32., 12.);
                fill(
                    &mut b,
                    &path,
                    &solid([
                        169,
                        123,
                        238,
                        if over {
                            95
                        } else if active {
                            58
                        } else {
                            22
                        },
                    ]),
                    T,
                );
                if self.dragging || active {
                    line(
                        &mut b,
                        &path,
                        &solid(if over && self.dragging {
                            PINK
                        } else if active {
                            LILAC
                        } else {
                            [170, 135, 222, 115]
                        }),
                        1.,
                        T,
                    );
                }
                if self.dock_group == i {
                    fill(
                        &mut b,
                        &round(x as f32 + 46., 243., 32., 2., 1.),
                        &gradient(x as f32 + 46., 243., 32., 0., &[LILAC, PINK]),
                        T,
                    );
                }
                let caption = if self.dragging && i == 0 {
                    "Без группы"
                } else {
                    name
                };
                text(
                    &mut b,
                    &fonts.semibold,
                    caption,
                    ((x + 62) as f32, 231.),
                    14.,
                    0.,
                    if active || over { WHITE } else { PALE },
                );
            }
            if members.is_empty() {
                text(
                    &mut b,
                    &fonts.semibold,
                    "Перетащите значок из «Все» на вкладку этой группы",
                    (352., 171.),
                    15.,
                    0.,
                    PALE,
                );
            }
            if pages > 1 {
                pager(&mut b, fonts, 106, self.pins, pages, |d, r| {
                    hit(Hit::Pins(d), r)
                })
            }
            for (slot, (j, a)) in members
                .into_iter()
                .skip(self.pins * cols)
                .take(cols)
                .enumerate()
            {
                let x0 = 30 + (slot * 648 / cols) as i32;
                let w = (648 / cols) as i32 - 4;
                let x = x0 + w / 2 - 52;
                let hot = hit(Hit::Pin(j), [x0, 128, w, 81]);
                tile(&mut b, [x0, 128, w, 81], hot, false);
                let styled = a
                    .icon
                    .as_ref()
                    .and_then(|i| crate::dock_draw::styled(i, self.icon_style));
                let pin = styled.as_ref().or(a.icon.as_ref());
                let zoom = self.magnification[slot];
                if let Some(img) = pin.filter(|_| zoom.abs() > 0.001) {
                    let size = 32. + zoom * 7.;
                    let transform = Transform::from_scale(
                        size / img.width() as f32,
                        size / img.height() as f32,
                    )
                    .post_translate((x + 52) as f32 - size / 2., 157. - size / 2. - zoom * 2.);
                    b.draw_pixmap(
                        0,
                        0,
                        img.as_ref(),
                        &PixmapPaint {
                            quality: tiny_skia::FilterQuality::Bicubic,
                            ..Default::default()
                        },
                        transform,
                        None,
                    );
                } else {
                    icon(&mut b, fonts, pin, &a.name, x + 52, 157);
                }
                let name = short(fonts, &a.name, (w - 8) as f32, 13.);
                text(
                    &mut b,
                    &fonts.semibold,
                    &name,
                    ((x + 52) as f32, 190.),
                    13.,
                    0.,
                    if hot { WHITE } else { PALE },
                );
            }
            292
        } else if self.query.is_empty() {
            157
        } else {
            124
        };
        if self.query.is_empty() {
            let rect = [184, 87, 166, 36];
            let hot = hit(Hit::Folders, rect);
            tile(&mut b, rect, hot, !matches!(self.view, View::All));
            let caption = match self.view {
                View::All => "Папки",
                View::Folders => "Все приложения",
                View::Folder(_) => "‹  К папкам",
            };
            text(
                &mut b,
                &fonts.semibold,
                caption,
                (267., 105.),
                14.,
                0.,
                if hot { WHITE } else { LILAC },
            );
            let rect = [361, 87, 159, 36];
            let hot = hit(Hit::Center, rect);
            tile(&mut b, rect, hot, false);
            text(
                &mut b,
                &fonts.semibold,
                "Настройки Neon",
                (440., 105.),
                14.,
                0.,
                if hot { WHITE } else { LILAC },
            );
        }
        let page = self.selected / n;
        let pages = self.results.len().div_ceil(n);
        let corrected;
        let heading = if commands {
            "Быстрые команды"
        } else if self.failed {
            "Не удалось открыть приложение"
        } else if self.query.is_empty() {
            match &self.view {
                View::All => "Приложения",
                View::Folders => "Папки приложений",
                View::Folder(s) => s.as_str(),
            }
        } else {
            if self.answer.is_some() {
                "Быстрый ответ"
            } else if let Some(other) = self
                .results
                .get(self.selected)
                .and_then(|i| self.entries.get(*i))
                .and_then(|e| {
                    let literal = self.query.trim().to_lowercase();
                    if rank(&e.folded, &literal).is_none() {
                        lookup::alternate(&literal)
                    } else {
                        None
                    }
                })
            {
                corrected = format!("Другая раскладка   ·   {other}");
                corrected.as_str()
            } else {
                "Результаты поиска"
            }
        };
        label(
            &mut b,
            fonts,
            heading,
            (32, top - 25, 480),
            16.,
            if self.failed { PINK } else { WHITE },
        );
        if pages > 1 {
            pager(&mut b, fonts, top - 25, page, pages, |d, r| {
                hit(Hit::Page(d), r)
            })
        }
        if let Some(a) = &self.answer {
            let r = [30, 131, 644, 116];
            let hot = hit(Hit::Answer, r);
            tile(&mut b, r, hot, true);
            if let Some(value) = &a.value {
                label(
                    &mut b,
                    fonts,
                    &format!("{value}  {}", a.suffix),
                    (54, 169, 449),
                    26.,
                    WHITE,
                );
                label(
                    &mut b,
                    fonts,
                    "Копировать  ↵",
                    (516, 169, 145),
                    15.,
                    if hot { PINK } else { LILAC },
                );
            }
            label(&mut b, fonts, &a.info, (54, 210, 595), 15., ICE);
        } else if self.results.is_empty() {
            text(
                &mut b,
                &fonts.semibold,
                if self.loading {
                    "Загрузка приложений…"
                } else {
                    "Ничего не найдено"
                },
                (352., (top + 110) as f32),
                17.,
                0.,
                MUTED,
            );
        }
        for (k, &idx) in self.results.iter().enumerate().skip(page * n).take(n) {
            let j = k % n;
            let x = 30 + (j % 2) as i32 * 326;
            let y = top + (j / 2) as i32 * 53;

            let rect = [x, y, 318, 48];
            let hot = hit(Hit::Item(k), rect);
            let selected = k == self.selected;
            if commands {
                let (command, note) = commands::item(idx);
                tile(&mut b, rect, hot, selected);
                label(
                    &mut b,
                    fonts,
                    command,
                    (x + 16, y + 15, 290),
                    15.,
                    if hot || selected { WHITE } else { LILAC },
                );
                label(&mut b, fonts, note, (x + 16, y + 34, 290), 12., PALE);
                continue;
            }
            if self.query.is_empty() && matches!(self.view, View::Folders) {
                let (name, count) = &self.folders[idx];
                tile(&mut b, rect, hot, selected);
                let (fx, fy) = (x as f32 + 13., y as f32 + 13.);
                fill(&mut b, &round(fx, fy, 14., 10., 3.), &solid(LILAC), T);
                fill(
                    &mut b,
                    &round(fx, fy + 4., 30., 19., 4.),
                    &gradient(fx, fy, 30., 19., &[ICE, LILAC, PINK]),
                    T,
                );
                label(
                    &mut b,
                    fonts,
                    name,
                    (x + 56, y + 24, 203),
                    15.,
                    if hot || selected { WHITE } else { PALE },
                );
                text(
                    &mut b,
                    &fonts.semibold,
                    &count.to_string(),
                    ((x + 287) as f32, (y + 24) as f32),
                    14.,
                    0.,
                    ICE,
                );
                continue;
            }
            let item = &self.entries[idx];
            let recent = self.query.is_empty() && self.recent.contains(&item.path);
            if hot || selected || recent {
                tile(&mut b, rect, hot, selected)
            }
            if recent {
                let cx = (x + 237) as f32;
                let cy = (y + 24) as f32;
                line(
                    &mut b,
                    &PathBuilder::from_circle(cx, cy, 6.).unwrap(),
                    &solid(ICE),
                    1.3,
                    T,
                );
                stroke(&mut b, &[(cx, cy - 3.), (cx, cy), (cx + 2., cy + 1.)], ICE);
                label(&mut b, fonts, "Недавно", (x + 248, y + 24, 65), 12., ICE);
            }
            icon(
                &mut b,
                fonts,
                self.icons
                    .get(&item.path)
                    .and_then(|p| crate::dock_draw::styled(p, self.icon_style))
                    .as_ref()
                    .or_else(|| self.icons.get(&item.path)),
                &item.name,
                x + 28,
                y + 24,
            );
            label(
                &mut b,
                fonts,
                &item.name,
                (x + 56, y + 24, if recent { 165 } else { 250 }),
                15.,
                if hot || selected { WHITE } else { PALE },
            );
        }
        fill(&mut b, &round(28., 610., 648., 1., 0.5), &edge(648., 1.), T);
        for (i, &name) in QUICK.iter().enumerate() {
            let name = if i == 0 && commands {
                "Назад"
            } else if i == 0 && !self.query.trim().is_empty() {
                "Поиск файлов"
            } else {
                name
            };
            let x = 30 + i as i32 * 149;
            let rect = [x, 624, 142, 44];
            let hot = hit(Hit::Quick(i), rect);
            tile(&mut b, rect, hot, false);
            text(
                &mut b,
                &fonts.semibold,
                name,
                ((x + 71) as f32, 646.),
                14.,
                0.,
                if hot {
                    WHITE
                } else {
                    [ICE, LILAC, PALE, PINK][i]
                },
            );
        }
        let r = [628, 624, 46, 44];
        let hot = hit(Hit::Power, r);
        tile(&mut b, r, hot || self.power.is_some(), false);
        power_icon(&mut b, 651., 646., if hot { WHITE } else { PINK });
        if timer_minutes().is_some() {
            circle(&mut b, 669., 629., 4., PINK, T);
        }
        if let Some(active) = self.power {
            hit(Hit::Dismiss, [0, 0, W, H]);
            fill(&mut b, &body, &solid([9, 5, 21, 130]), T);
            let pop = round(410., 316., 264., 298., 18.);
            fill(
                &mut b,
                &pop,
                &gradient(
                    420.,
                    451.,
                    254.,
                    163.,
                    &[[55, 34, 78, 255], [23, 14, 39, 255]],
                ),
                T,
            );
            line(&mut b, &pop, &edge(W as f32, H as f32), 1.3, T);
            if let Some(left) = timer_minutes() {
                label(
                    &mut b,
                    fonts,
                    &format!("Выключение через {left} мин"),
                    (432, 342, 229),
                    14.,
                    PALE,
                );
                let r = [428, 361, 226, 40];
                let hot = hit(Hit::Delay(0), r);
                tile(&mut b, r, hot, true);
                text(
                    &mut b,
                    &fonts.semibold,
                    "Отменить таймер",
                    (541., 381.),
                    14.,
                    0.,
                    PINK,
                )
            } else {
                label(
                    &mut b,
                    fonts,
                    "Таймер выключения",
                    (432, 342, 229),
                    15.,
                    PALE,
                );
                for (i, m) in [15, 30, 60].into_iter().enumerate() {
                    let x = 428 + i as i32 * 77;
                    let r = [x, 361, 72, 40];
                    let hot = hit(Hit::Delay(m), r);
                    tile(&mut b, r, hot, false);
                    text(
                        &mut b,
                        &fonts.semibold,
                        &format!("{m} мин"),
                        ((x + 36) as f32, 381.),
                        13.,
                        0.,
                        if hot { WHITE } else { LILAC },
                    );
                }
            }
            label(&mut b, fonts, "Питание", (434, 432, 192), 17., WHITE);
            fill(
                &mut b,
                &round(432., 450., 210., 1., 0.5),
                &edge(210., 1.),
                T,
            );
            for (i, name) in ["Заблокировать", "Перезагрузить", "Завершить работу"]
                .iter()
                .enumerate()
            {
                let y = 461 + i as i32 * 48;
                let r = [430, y, 234, 44];
                let over = hit(Hit::PowerAction(i), r);
                if over || i == active {
                    tile(&mut b, r, over, i == active)
                }
                let cy = (y + 22) as f32;
                match i {
                    0 => {
                        line(
                            &mut b,
                            &round(453., cy - 9., 10., 14., 5.),
                            &solid(ICE),
                            1.8,
                            T,
                        );
                        fill(&mut b, &round(450., cy - 2., 16., 11., 3.), &solid(ICE), T);
                    }
                    1 => {
                        line(
                            &mut b,
                            &PathBuilder::from_circle(458., cy, 8.).unwrap(),
                            &solid(LILAC),
                            1.8,
                            T,
                        );
                        stroke(
                            &mut b,
                            &[(460., cy - 5.), (466., cy - 4.), (466., cy - 10.)],
                            LILAC,
                        )
                    }
                    _ => power_icon(&mut b, 458., cy, PINK),
                }
                label(
                    &mut b,
                    fonts,
                    name,
                    (483, y + 22, 173),
                    15.,
                    if over { WHITE } else { PALE },
                );
            }
        }
        if let Some(action) = self.confirm {
            hit(Hit::Dismiss, [0, 0, W, H]);
            fill(&mut b, &body, &solid([8, 5, 18, 184]), T);
            let plate = round(100., 214., 504., 260., 24.);
            fill(
                &mut b,
                &plate,
                &gradient(
                    100.,
                    214.,
                    504.,
                    260.,
                    &[[53, 32, 77, 255], [21, 13, 35, 255]],
                ),
                T,
            );
            line(&mut b, &plate, &edge(504., 260.), 1.6, T);
            let delayed = format!("Выключить через {} мин?", self.delay);
            let (title, details, verb) = match action {
                30 if self.delay > 0 => (
                    delayed.as_str(),
                    "Отменить можно в «Пуске» → «Питание».",
                    "Запустить таймер",
                ),
                28 => (
                    "Заблокировать компьютер?",
                    "Приложения останутся открыты.",
                    "Заблокировать",
                ),
                29 => (
                    "Перезагрузить компьютер?",
                    "Сохраните изменения в открытых документах.",
                    "Перезагрузить",
                ),
                _ => (
                    "Завершить работу?",
                    "Сохраните изменения в открытых документах.",
                    "Выключить",
                ),
            };
            circle(&mut b, 352., 257., 25., [193, 115, 242, 40], T);
            power_icon(&mut b, 352., 257., if action == 28 { ICE } else { PINK });
            text(&mut b, &fonts.semibold, title, (352., 310.), 22., 0., WHITE);
            text(
                &mut b,
                &fonts.semibold,
                details,
                (352., 344.),
                15.,
                0.,
                PALE,
            );
            for (x, yes, s) in [(128, false, "Отмена"), (358, true, verb)] {
                let r = [x, 382, 218, 58];
                let over = hit(Hit::ConfirmPower(yes), r);
                let path = round(x as f32, 382., 218., 58., 15.);
                let mut color = if yes { PINK } else { LILAC };
                color[3] = if over { 96 } else { 34 };
                fill(&mut b, &path, &solid(color), T);
                if self.approve == yes || over {
                    line(&mut b, &path, &solid(if yes { PINK } else { ICE }), 1.4, T);
                }
                text(
                    &mut b,
                    &fonts.semibold,
                    s,
                    ((x + 109) as f32, 411.),
                    16.,
                    0.,
                    WHITE,
                );
            }
        }
        if self.favorites {
            hit(Hit::Dismiss, [0, 0, W, H]);
            fill(&mut b, &body, &solid([9, 5, 21, 153]), T);
            let top = 502 - self.dirs.len() as i32 * 49;
            let panel = round(30., top as f32, 475., (610 - top) as f32, 18.);
            fill(
                &mut b,
                &panel,
                &gradient(
                    30.,
                    top as f32,
                    475.,
                    380.,
                    &[[49, 29, 69, 255], [21, 13, 35, 255]],
                ),
                T,
            );
            line(&mut b, &panel, &edge(475., 380.), 1.3, T);
            label(
                &mut b,
                fonts,
                if self.failed {
                    "Папка недоступна"
                } else {
                    "Избранные папки"
                },
                (54, top + 29, 355),
                17.,
                WHITE,
            );
            for (i, p) in self.dirs.iter().enumerate() {
                let y = top + 54 + i as i32 * 49;
                let r = [45, y, 389, 44];
                let over = hit(Hit::Favorite(i), r);
                tile(&mut b, r, over, i == self.favorite_index);
                let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                label(&mut b, fonts, &name, (59, y + 13, 360), 14., WHITE);
                label(
                    &mut b,
                    fonts,
                    &p.to_string_lossy(),
                    (59, y + 32, 360),
                    12.,
                    PALE,
                );
                let over = hit(Hit::RemoveFavorite(i), [439, y, 48, 44]);
                text(
                    &mut b,
                    &fonts.semibold,
                    "×",
                    (463., (y + 22) as f32),
                    21.,
                    0.,
                    if over { PINK } else { LILAC },
                );
            }
            let r = [45, 557, 443, 40];
            let hot = self.dirs.len() < 8 && hit(Hit::AddFolder, r);
            tile(&mut b, r, hot, self.favorite_index == self.dirs.len());
            label(
                &mut b,
                fonts,
                if self.dirs.len() < 8 {
                    "+   Добавить папку"
                } else {
                    "8 из 8 папок  ·  × убирает из избранного"
                },
                (59, 577, 400),
                14.,
                ICE,
            );
        }
        if let Some((_, name)) = &self.creating {
            hit(Hit::FolderDialog(false), [0, 0, W, H]);
            fill(&mut b, &body, &solid([9, 5, 21, 170]), T);
            let plate = round(96., 220., 512., 240., 21.);
            fill(
                &mut b,
                &plate,
                &gradient(
                    96.,
                    220.,
                    512.,
                    240.,
                    &[[49, 29, 69, 255], [21, 13, 35, 255]],
                ),
                T,
            );
            line(&mut b, &plate, &edge(512., 240.), 1.4, T);
            label(
                &mut b,
                fonts,
                "Новая папка Neon",
                (124, 256, 445),
                20.,
                WHITE,
            );
            label(
                &mut b,
                fonts,
                if self.failed {
                    "Проверьте имя и лимит в 20 папок"
                } else {
                    "Появится в «Папках» вместе с выбранным приложением."
                },
                (124, 289, 465),
                14.,
                if self.failed { PINK } else { PALE },
            );
            tile(&mut b, [124, 313, 456, 45], false, true);
            hit(Hit::Search, [110, 223, 490, 153]);
            label(
                &mut b,
                fonts,
                if name.is_empty() {
                    "Введите название…"
                } else {
                    name
                },
                (142, 336, 426),
                16.,
                if name.is_empty() { MUTED } else { WHITE },
            );
            for (x, yes, s) in [(124, false, "Отмена"), (358, true, "Создать")] {
                let r = [x, 384, 222, 48];
                let over = hit(Hit::FolderDialog(yes), r);
                tile(&mut b, r, over, yes);
                text(
                    &mut b,
                    &fonts.semibold,
                    s,
                    ((x + 111) as f32, 408.),
                    15.,
                    0.,
                    WHITE,
                )
            }
        }
        b
    }
}
fn power_icon(b: &mut Pixmap, x: f32, y: f32, c: Ink) {
    let mut path = PathBuilder::new();
    path.move_to(x - 5., y - 7.);
    path.cubic_to(x - 13., y - 2., x - 8., y + 10., x, y + 10.);
    path.cubic_to(x + 8., y + 10., x + 13., y - 2., x + 5., y - 7.);
    line(b, &path.finish().unwrap(), &solid(c), 2., T);
    stroke(b, &[(x, y - 10.), (x, y + 1.)], c)
}
fn within([x, y, w, h]: [i32; 4], (a, b): (i32, i32)) -> bool {
    a >= x && a < x + w && b >= y && b < y + h
}
fn width(f: &Fonts, s: &str, size: f32) -> f32 {
    s.chars()
        .map(|ch| f.semibold.metrics(ch, size).advance_width)
        .sum()
}
fn short(f: &Fonts, s: &str, max: f32, size: f32) -> String {
    if width(f, s, size) <= max {
        return s.to_owned();
    }
    let mut left = max - width(f, "…", size);
    let mut out: String = s
        .chars()
        .take_while(|&ch| {
            left -= f.semibold.metrics(ch, size).advance_width;
            left >= 0.
        })
        .collect();
    out.push('…');
    out
}
pub(crate) fn label(
    b: &mut Pixmap,
    f: &Fonts,
    s: &str,
    (x, y, max): (i32, i32, i32),
    size: f32,
    c: Ink,
) {
    let display = s.replace(|ch: char| f.semibold.lookup_glyph_index(ch) == 0, " ");
    let s = short(f, &display, max as f32, size);
    text(
        b,
        &f.semibold,
        &s,
        (x as f32 + width(f, &s, size) * 0.5, y as f32),
        size,
        0.,
        c,
    )
}
fn icon(b: &mut Pixmap, f: &Fonts, img: Option<&Pixmap>, name: &str, x: i32, y: i32) {
    if let Some(img) = img {
        let t = Transform::from_scale(32. / img.width() as f32, 32. / img.height() as f32)
            .post_translate((x - 16) as f32, (y - 16) as f32);
        b.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint::default(), t, None)
    } else {
        fill(
            b,
            &round((x - 16) as f32, (y - 16) as f32, 32., 32., 8.),
            &solid([85, 58, 120, 255]),
            T,
        );
        text(
            b,
            &f.semibold,
            &name.chars().take(1).collect::<String>(),
            (x as f32, y as f32),
            14.,
            0.,
            PALE,
        )
    }
}
fn tile(b: &mut Pixmap, [x, y, w, h]: [i32; 4], hot: bool, selected: bool) {
    let rect = round(x as f32, y as f32, w as f32, h as f32, 11.);
    fill(
        b,
        &rect,
        &solid(if hot {
            [100, 70, 152, 188]
        } else if selected {
            [84, 60, 130, 165]
        } else {
            [116, 87, 152, 43]
        }),
        T,
    );
    if selected {
        fill(
            b,
            &round(x as f32 + 1., y as f32 + 14., 3., 20., 1.5),
            &solid(PINK),
            T,
        )
    }
}
fn stroke(b: &mut Pixmap, points: &[(f32, f32)], c: Ink) {
    let mut p = PathBuilder::new();
    p.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        p.line_to(x, y);
    }
    line(b, &p.finish().unwrap(), &solid(c), 1.8, T)
}
fn pager(
    b: &mut Pixmap,
    f: &Fonts,
    y: i32,
    page: usize,
    pages: usize,
    mut hit: impl FnMut(i32, [i32; 4]) -> bool,
) {
    text(
        b,
        &f.semibold,
        &format!("{} / {}", page + 1, pages),
        (611., y as f32),
        13.,
        0.,
        PALE,
    );
    for (x, d, enabled) in [(557, -1, page > 0), (665, 1, page + 1 < pages)] {
        let hot = enabled && hit(d, [x - 15, y - 15, 30, 30]);
        let (x, y) = (x as f32, y as f32);
        if hot {
            circle(b, x, y, 14., [107, 76, 151, 192], T)
        }
        let dx = d as f32 * 2.5;
        stroke(
            b,
            &[(x - dx, y - 5.), (x + dx, y), (x - dx, y + 5.)],
            if enabled { LILAC } else { [98, 82, 120, 255] },
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local Windows fonts"]
    fn preview_power() {
        let f = Fonts::load().unwrap();
        let mut menu = Launcher::new();
        menu.show(false);
        menu.entries.push(Entry {
            name: "Neon Tokyo".into(),
            folded: "neon tokyo".into(),
            path: "neon.lnk".into(),
        });
        menu.recent.push("neon.lnk".into());
        menu.filter();
        let apps: Vec<_> = (0..8).map(dock_apps::test_pin).collect();
        menu.after_drop(0, 7, &apps);
        assert_eq!(menu.pins, 1);
        menu.after_drop(0, 2, &apps);
        let recent = menu.draw(&f, &apps, None);
        assert_eq!(menu.group_at(194, 229), Some(1));
        assert_eq!(menu.pin(82, 162), Some(0));
        assert!(!menu.click(650, 646, &[]));
        let popup = menu.draw(&f, &apps, None);
        for i in 0..3 {
            assert!(menu.hit(490, 483 + 48 * i) == Some(Hit::PowerAction(i as usize)));
        }
        assert!(menu.entry(75, 168).is_none());
        assert!(!menu.key(27));
        assert!(menu.power.is_none());
        menu.confirm_power(29);
        let confirm = menu.draw(&f, &apps, None);
        assert_eq!(menu.pin(82, 162), None);
        assert_eq!(menu.group_at(194, 229), None);
        assert!(!menu.key(0x0d));
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            confirm
                .save_png(PathBuf::from(&dir).join("confirm.png"))
                .unwrap();
            recent
                .save_png(PathBuf::from(&dir).join("recent.png"))
                .unwrap();
            popup
                .save_png(PathBuf::from(&dir).join("power.png"))
                .unwrap();
        }
    }
    #[test]
    fn folder_navigation_and_global_search() {
        let mut menu = Launcher::new();
        menu.entries = [
            ("one", r"C:\Programs\Tools\one.lnk"),
            ("two", r"C:\Programs\Tools\two.lnk"),
            ("three", "ms-settings:"),
        ]
        .into_iter()
        .map(|(s, p)| Entry {
            name: s.into(),
            folded: s.into(),
            path: p.into(),
        })
        .collect();
        menu.switch_folders();
        assert_eq!(menu.folders.len(), 2);
        let i = menu
            .folders
            .iter()
            .position(|(name, n)| name == "Tools" && *n == 2)
            .unwrap();
        assert!(!menu.launch(i));
        assert_eq!(menu.results, vec![0, 1]);
        menu.character('h');
        assert_eq!(menu.results, vec![2]);
        assert!(!menu.key(8));
        assert_eq!(menu.results, vec![0, 1]);
        assert!(!menu.key(27));
        assert!(matches!(menu.view, View::Folders));
        assert!(!menu.key(8));
        assert!(matches!(menu.view, View::All));
    }
    #[test]
    fn hover_only_changes_on_crossing_targets() {
        let mut menu = Launcher::new();
        menu.hits = vec![
            (Hit::Search, [0, 0, 100, 100]),
            (Hit::Clear, [50, 0, 50, 100]),
        ];
        assert!(!menu.hover_changed(Some((4, 4)), Some((45, 80))));
        assert!(menu.hover_changed(Some((4, 4)), Some((55, 80))));
        assert!(menu.hover_changed(Some((55, 80)), None));
    }
    #[test]
    fn power_cancel_is_default_and_requires_matching_press() {
        let mut menu = Launcher::new();
        for action in 28..=30 {
            menu.confirm_power(action);
            assert!(!menu.key(13));
            assert!(menu.confirm.is_none());
            menu.confirm_power(action);
            assert!(!menu.key(27));
            assert!(menu.confirm.is_none());
            menu.confirm_power(action);
            menu.hits
                .push((Hit::ConfirmPower(true), [358, 382, 218, 58]));
            assert!(!menu.click(400, 409, &[]));
            menu.press(400, 409);
            menu.release();
            assert!(!menu.click(400, 409, &[]));
            menu.press(400, 409);
            assert!(menu.click(400, 409, &[]));
            assert!(menu.confirm.is_none());
        }
    }
    #[test]
    fn group_selection_follows_the_moved_icon() {
        let mut menu = Launcher::new();
        let apps: Vec<_> = (0..14).map(dock_apps::test_pin).collect();
        for n in 0..14 {
            menu.after_drop(0, n, &apps);
            assert_eq!(menu.pins, n / 6);
            assert!(menu.hits.is_empty());
            assert!(!menu.click(82, 160, &apps));
        }
    }
    #[test]
    fn columns_keep_every_pin_reachable_and_dialog_blocks_underlying_items() {
        let mut menu = Launcher::new();
        let fonts = Fonts::load().unwrap();
        let apps: Vec<_> = (0..17).map(dock_apps::test_pin).collect();
        for cols in 4..=8 {
            menu.columns = cols;
            menu.after_drop(0, cols + 1, &apps);
            let _ = menu.draw(&fonts, &apps, None);
            assert_eq!(menu.pins, 1);
            for i in 0..cols {
                let x = 30 + (i * 648 / cols + 324 / cols) as i32;
                assert_eq!(menu.pin(x, 156), Some(i + cols));
            }
        }
        menu.creating = Some(("sample.lnk".into(), "Игры".into()));
        let b = menu.draw(&fonts, &apps, None);
        assert!(menu.pin(82, 157).is_none());
        assert!(menu.group_at(194, 229).is_none());
        assert!(!menu.key(27));
        assert!(menu.creating.is_none());
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            b.save_png(PathBuf::from(dir).join("folder14.png")).unwrap();
        }
    }
    #[test]
    fn timer_requires_confirmation_and_cancels() {
        cancel_timer();
        let mut menu = Launcher::new();
        menu.confirm_power(30);
        menu.delay = 15;
        assert!(!menu.key(13));
        assert!(timer_minutes().is_none());
        menu.confirm_power(30);
        menu.delay = 15;
        assert!(menu.resolve_power(true));
        assert_eq!(timer_minutes(), Some(15));
        cancel_timer();
        assert!(!check_timer(Instant::now() + Duration::from_secs(1000)));
        let t = Instant::now();
        DEADLINE.set(Some(t));
        assert!(!check_timer(t + Duration::from_secs(20)));
        DEADLINE.set(Some(t));
        assert!(check_timer(t));
        assert!(!check_timer(t))
    }
    #[test]
    fn layout_search_keeps_literal_and_command_boundaries() {
        let mut menu = Launcher::new();
        menu.entries = ["Telegram", "еуду", "Яндекс Погода"]
            .into_iter()
            .map(|name| Entry {
                name: name.into(),
                folded: name.to_lowercase(),
                path: format!("{name}.lnk").into(),
            })
            .collect();
        menu.query = "ЕУДУ".into();
        menu.filter();
        assert_eq!(menu.results, [1, 0]);
        assert_eq!(menu.query, "ЕУДУ");
        menu.query = "Zyltrc Gjujlf".into();
        menu.filter();
        assert_eq!(menu.results, [2]);
        menu.query = "/buhs".into();
        menu.filter();
        assert!(menu.results.is_empty());
        assert!(!menu.key(13));
    }
    #[test]
    fn search_order() {
        assert_eq!(rank("telegram", "telegram"), Some(0));
        assert_eq!(rank("telegram desktop", "tele"), Some(1));
        assert_eq!(rank("яндекс погода", "пог"), Some(2));
        assert_eq!(rank("visual studio code", "code vis"), Some(3));
        assert_eq!(rank("telegram", "studio"), None);
    }
}
