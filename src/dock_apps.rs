//! Enumerate windows and resolve taskbar links off the compositor thread.
use crate::layer::{cursor, wide};
use std::{
    collections::HashMap,
    mem,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};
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
        Shell::{SHGetFileInfoW, ShellExecuteW, SHFILEINFOW, SHGFI_SYSICONINDEX},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, PartialEq)]
pub struct App {
    pub name: String,
    pub icon: Option<Pixmap>,
    pub active: bool,
    pub running: bool,
    link: Option<PathBuf>,
    window: usize,
    pid: u32,
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn render_icon(icon: HICON) -> Option<Pixmap> {
    if icon.is_null() {
        return None;
    }
    unsafe {
        let mut info: BITMAPINFO = mem::zeroed();
        let h = &mut info.bmiHeader;
        h.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
        h.biWidth = 32;
        h.biHeight = -32;
        h.biPlanes = 1;
        h.biBitCount = 32;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            DeleteObject(bmp);
            return None;
        }
        let old = SelectObject(dc, bmp);
        // Composite over black and white to recover alpha even for masked legacy icons.
        let draw = |bg: u8| {
            let mut px = [0u8; 32 * 32 * 4];
            std::ptr::write_bytes(bits.cast::<u8>(), bg, px.len());
            if DrawIconEx(dc, 0, 0, icon, 32, 32, 0, null_mut(), DI_NORMAL) == 0 {
                return None;
            }
            GdiFlush();
            std::ptr::copy_nonoverlapping(bits.cast::<u8>(), px.as_mut_ptr(), px.len());
            Some(px)
        };
        let black = draw(0);
        let white = draw(255);
        SelectObject(dc, old);
        DeleteDC(dc);
        DeleteObject(bmp);
        let mut out = Pixmap::new(32, 32)?;
        for ((dst, b), w) in out
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(black?.as_chunks::<4>().0.iter())
            .zip(white?.as_chunks::<4>().0.iter())
        {
            let a = (255 - w[0].saturating_sub(b[0]))
                .max(b[0])
                .max(b[1])
                .max(b[2]);
            dst.copy_from_slice(&[b[2], b[1], b[0], a]);
        }
        Some(out)
    }
}
pub fn file_icon(path: &Path) -> Option<Pixmap> {
    unsafe {
        let mut info: SHFILEINFOW = mem::zeroed();
        let list = SHGetFileInfoW(
            wide_path(path).as_ptr(),
            0,
            &mut info,
            mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if list == 0 {
            return None;
        }
        let icon = ImageList_GetIcon(list as isize, info.iIcon, ILD_TRANSPARENT);
        let image = render_icon(icon);
        DestroyIcon(icon);
        image
    }
}
fn window_icon(hwnd: HWND) -> Option<Pixmap> {
    unsafe {
        let mut icon = 0;
        SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            ICON_BIG as usize,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            35,
            &mut icon,
        );
        if icon == 0 {
            icon = GetClassLongPtrW(hwnd, GCLP_HICON)
        }
        if icon == 0 {
            icon = GetClassLongPtrW(hwnd, GCLP_HICONSM)
        }
        // WM_GETICON and class icons are borrowed.
        render_icon(icon as HICON)
    }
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
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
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

type Pin = (PathBuf, Option<PathBuf>, Option<Pixmap>);
struct Cache {
    pinned: Vec<Pin>,
    refresh: Instant,
    order: Vec<Id>,
    windows: HashMap<Id, (Option<PathBuf>, Option<Pixmap>)>,
}
impl Cache {
    fn pins(&mut self) {
        if Instant::now() < self.refresh {
            return;
        }
        self.refresh = Instant::now() + Duration::from_secs(8);
        let Some(dir) = std::env::var_os("APPDATA") else {
            return;
        };
        let path = PathBuf::from(dir)
            .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        let mut links: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("lnk")))
            .collect();
        links.sort();
        self.pinned.retain(|(p, _, _)| links.contains(p));
        for p in links {
            if !self.pinned.iter().any(|(path, _, _)| path == &p) {
                let target = shortcut(&p);
                let icon = file_icon(&p);
                self.pinned.push((p, target, icon));
            }
        }
    }
    fn scan(&mut self, limit: usize) -> Vec<App> {
        self.pins();
        let mut ids: Vec<Id> = Vec::new();
        unsafe {
            EnumWindows(Some(collect), (&mut ids as *mut Vec<Id>) as LPARAM);
        }
        self.windows.retain(|k, _| ids.contains(k));
        self.order.retain(|k| ids.contains(k));
        for id in ids {
            if let std::collections::hash_map::Entry::Vacant(slot) = self.windows.entry(id) {
                let path = executable(id.1);
                let icon =
                    window_icon(id.0 as HWND).or_else(|| path.as_deref().and_then(file_icon));
                slot.insert((path, icon));
                self.order.push(id);
            }
        }
        let front = unsafe { GetForegroundWindow() };
        let root = unsafe { GetAncestor(front, GA_ROOTOWNER) };
        let mut apps = Vec::new();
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
                window,
                pid,
                link: Some(link.clone()),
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
                window: id.0,
                pid: id.1,
                link: None,
            });
        }
        if apps.len() > limit {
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
        apps
    }
}
pub struct Apps {
    request: SyncSender<usize>,
    ready: Receiver<Vec<App>>,
    list: Vec<App>,
}
impl Apps {
    pub fn new() -> Self {
        let (request, rx) = mpsc::sync_channel(1);
        let (tx, ready) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            let mut cache = Cache {
                pinned: Vec::new(),
                refresh: Instant::now(),
                order: Vec::new(),
                windows: HashMap::new(),
            };
            while let Ok(limit) = rx.recv() {
                if tx.send(cache.scan(limit)).is_err() {
                    break;
                }
            }
            if com {
                unsafe { CoUninitialize() }
            }
        });
        Self {
            request,
            ready,
            list: Vec::new(),
        }
    }
    pub fn tick(&mut self, limit: usize) -> bool {
        let _ = self.request.try_send(limit);
        if let Ok(mut next) = self.ready.try_recv() {
            next.truncate(limit);
            if next != self.list {
                self.list = next;
                return true;
            }
        }
        false
    }
    pub fn list(&self) -> &[App] {
        &self.list
    }
}
fn valid(app: &App) -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(app.window as HWND, &mut pid);
    }
    pid != 0 && pid == app.pid
}
fn open(app: &App) {
    if let Some(path) = &app.link {
        unsafe {
            ShellExecuteW(
                null_mut(),
                wide("open").as_ptr(),
                wide_path(path).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }
}
fn focus(app: &App) {
    let h = app.window as HWND;
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindowAsync(h, SW_RESTORE);
        }
        let popup = GetLastActivePopup(h);
        SetForegroundWindow(if !popup.is_null() && IsWindowVisible(popup) != 0 {
            popup
        } else {
            h
        });
    }
}
pub fn activate(app: &App) {
    if !valid(app) {
        open(app);
        return;
    }
    let h = app.window as HWND;
    unsafe {
        if GetForegroundWindow() == h && IsIconic(h) == 0 {
            ShowWindowAsync(h, SW_MINIMIZE);
        } else {
            focus(app)
        }
    }
}
pub fn context(app: &App, owner: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let running = valid(app);
        if running {
            AppendMenuW(menu, MF_STRING, 1, wide("Перейти к окну").as_ptr());
            AppendMenuW(menu, MF_STRING, 2, wide("Закрыть окно").as_ptr());
        }
        if app.link.is_some() {
            AppendMenuW(
                menu,
                MF_STRING,
                3,
                wide(if running {
                    "Открыть ещё раз"
                } else {
                    "Открыть"
                })
                .as_ptr(),
            );
        }
        let p = cursor();
        SetForegroundWindow(owner);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            owner,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(owner, WM_NULL, 0, 0);
        match cmd {
            1 if valid(app) => focus(app),
            2 if valid(app) => {
                PostMessageW(app.window as HWND, WM_CLOSE, 0, 0);
            }
            3 => open(app),
            _ => {}
        }
    }
}
