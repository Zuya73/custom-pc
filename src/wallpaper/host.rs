//! Thread-owned desktop surface. We never reparent, hide, or restyle Explorer's windows.
use std::{
    mem,
    ptr::{null, null_mut},
    time::Duration,
};
use tiny_skia::Pixmap;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
};

const CLASS: *const u16 = w!("NeonTokyoWallpaperHost");

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, message, wp, lp),
    }
}

fn pid(h: HWND) -> u32 {
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut id);
    }
    id
}

fn size(h: HWND) -> Option<(u32, u32)> {
    unsafe {
        let mut r = mem::zeroed();
        if GetClientRect(h, &mut r) == 0 || r.right <= 0 || r.bottom <= 0 {
            return None;
        }
        Some((r.right as u32, r.bottom as u32))
    }
}

fn icons(parent: HWND) -> HWND {
    unsafe { FindWindowExW(parent, null_mut(), w!("SHELLDLL_DefView"), null()) }
}

// The order must hold between siblings, not just between two similar screen rectangles.
fn precedes(above: HWND, below: HWND) -> bool {
    let mut current = above;
    for _ in 0..256 {
        current = unsafe { GetWindow(current, GW_HWNDNEXT) };
        if current.is_null() {
            return false;
        }
        if current == below {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy)]
struct Desktop {
    shell: u32,
    parent: HWND,
    def_view: HWND,
    worker: HWND,
}

impl Desktop {
    fn locate(progman: HWND, shell: u32) -> Option<Self> {
        unsafe {
            // Raised desktop: a layered DefView and the wallpaper WorkerW are both
            // direct children of Progman. Our layered child goes BETWEEN them.
            let mut def_view = icons(progman);
            if pid(def_view) == shell {
                let worker = FindWindowExW(progman, def_view, w!("WorkerW"), null());
                if pid(worker) == shell && size(worker).is_some() {
                    return Some(Self {
                        shell,
                        parent: progman,
                        def_view,
                        worker,
                    });
                }
            }
            // Classic desktop: the next shell-owned top-level WorkerW below
            // the one containing DefView is the wallpaper surface.
            let mut sibling = null_mut();
            for _ in 0..64 {
                sibling = FindWindowExW(null_mut(), sibling, w!("WorkerW"), null());
                if sibling.is_null() {
                    break;
                }
                if pid(sibling) != shell {
                    continue;
                }
                let view = icons(sibling);
                if pid(view) == shell {
                    def_view = view;
                } else if pid(def_view) == shell
                    && precedes(GetAncestor(def_view, GA_PARENT), sibling)
                    && IsWindowVisible(sibling) != 0
                    && size(sibling).is_some()
                {
                    return Some(Self {
                        shell,
                        parent: sibling,
                        def_view,
                        worker: sibling,
                    });
                }
            }
            None
        }
    }

    fn discover() -> Result<Self, String> {
        unsafe {
            let progman = FindWindowW(w!("Progman"), null());
            let shell = pid(GetShellWindow());
            if shell == 0 || pid(progman) != shell {
                return Err("Рабочий стол Windows ещё не готов".into());
            }
            if let Some(desktop) = Self::locate(progman, shell) {
                return Ok(desktop);
            }
            // Explorer may defer creation of its background until first use.
            // Only request it once, with a bounded wait. Never send a teardown message.
            SendMessageTimeoutW(
                progman,
                0x052c,
                0xd,
                1,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                500,
                null_mut(),
            );
            for _ in 0..10 {
                if let Some(desktop) = Self::locate(progman, shell) {
                    return Ok(desktop);
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err("Windows не предоставила слой обоев под значками".into())
        }
    }

    fn behind_icons(&self, hwnd: HWND) -> bool {
        unsafe {
            if pid(self.worker) != self.shell
                || pid(self.def_view) != self.shell
                || GetAncestor(hwnd, GA_PARENT) != self.parent
            {
                return false;
            }
            let container = GetAncestor(self.def_view, GA_PARENT);
            if self.parent == self.worker {
                precedes(container, self.worker)
            } else {
                container == self.parent
                    && precedes(self.def_view, hwnd)
                    && precedes(hwnd, self.worker)
            }
        }
    }
}

pub(super) struct Host {
    hwnd: HWND,
    desktop: Desktop,
    extent: (u32, u32),
    painted: bool,
}

impl Host {
    pub(super) fn create() -> Result<Self, String> {
        let desktop = Desktop::discover()?;
        let extent = size(desktop.parent).ok_or("Недоступен размер рабочего стола")?;
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                lpszClassName: CLASS,
                hInstance: instance,
                ..mem::zeroed()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(format!(
                    "Регистрация окна обоев: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let flags = WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY | WS_EX_LAYERED;
            let mut hwnd = CreateWindowExW(
                flags,
                CLASS,
                w!("Neon Tokyo · Фон"),
                WS_CHILD | WS_DISABLED,
                0,
                0,
                extent.0 as i32,
                extent.1 as i32,
                desktop.parent,
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                // Older application compatibility modes refuse WS_EX_LAYERED
                // directly on a new child. Initialize our own invisible surface
                // first, then attach it. No top-level window is ever shown.
                hwnd = CreateWindowExW(
                    flags,
                    CLASS,
                    w!("Neon Tokyo · Фон"),
                    WS_POPUP | WS_DISABLED,
                    0,
                    0,
                    extent.0 as i32,
                    extent.1 as i32,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                );
                if hwnd.is_null() {
                    return Err(format!(
                        "Создание окна обоев: {}",
                        std::io::Error::last_os_error()
                    ));
                }
                if SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA) == 0
                    || SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_CHILD | WS_DISABLED) as isize) == 0
                    || SetParent(hwnd, desktop.parent).is_null()
                {
                    let error = std::io::Error::last_os_error();
                    DestroyWindow(hwnd);
                    return Err(format!("Присоединение окна обоев: {error}"));
                }
            }
            let host = Self {
                hwnd,
                desktop,
                extent,
                painted: false,
            };
            let after = if desktop.parent == desktop.worker {
                HWND_TOP
            } else {
                desktop.def_view
            };
            // Transparent until the first complete frame, including on failure.
            if SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA) == 0
                || SetWindowPos(
                    hwnd,
                    after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
                ) == 0
            {
                return Err(format!(
                    "Размещение обоев: {}",
                    std::io::Error::last_os_error()
                ));
            }
            if !desktop.behind_icons(hwnd) {
                return Err("Не удалось расположить обои под значками".into());
            }
            Ok(host)
        }
    }

    pub(super) fn size(&self) -> (u32, u32) {
        self.extent
    }

    pub(super) fn pump(&self) -> bool {
        unsafe {
            let mut msg: MSG = mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return false;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            GetWindowThreadProcessId(self.hwnd, null_mut()) == GetCurrentThreadId()
                && size(self.desktop.parent) == Some(self.extent)
                && self.desktop.behind_icons(self.hwnd)
        }
    }

    pub(super) fn visible(&self) -> bool {
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 {
                return false;
            }
            let front = GetForegroundWindow();
            if front.is_null()
                || front == self.desktop.parent
                || front == GetAncestor(self.desktop.def_view, GA_ROOT)
                || IsWindowVisible(front) == 0
                || IsIconic(front) != 0
            {
                return true;
            }
            let mut cover: RECT = mem::zeroed();
            let mut desktop: RECT = mem::zeroed();
            // Maximized windows leave the taskbar strip uncovered. On a
            // multi-display desktop keep rendering if another display is visible.
            if GetWindowRect(front, &mut cover) == 0 || GetWindowRect(self.hwnd, &mut desktop) == 0
            {
                return true;
            }
            let mut monitor: MONITORINFO = mem::zeroed();
            monitor.cbSize = mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(
                MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) != 0
            {
                let full = monitor.rcMonitor;
                if desktop.left >= full.left
                    && desktop.top >= full.top
                    && desktop.right <= full.right
                    && desktop.bottom <= full.bottom
                {
                    if IsZoomed(front) != 0 {
                        return false;
                    }
                    desktop = monitor.rcWork;
                }
            }
            cover.left > desktop.left
                || cover.top > desktop.top
                || cover.right < desktop.right
                || cover.bottom < desktop.bottom
        }
    }

    pub(super) fn present(&mut self, frame: &Pixmap) -> bool {
        let (width, height) = self.extent;
        let (w, h) = (frame.width() as i32, frame.height() as i32);
        unsafe {
            if GetWindowThreadProcessId(self.hwnd, null_mut()) != GetCurrentThreadId() {
                return false;
            }
            // Explicit masks let GDI read tiny-skia's top-down opaque RGBA without
            // allocating a second frame or swizzling every pixel on the CPU.
            let info = BITMAPV4HEADER {
                bV4Size: mem::size_of::<BITMAPV4HEADER>() as u32,
                bV4Width: w,
                bV4Height: -h,
                bV4Planes: 1,
                bV4BitCount: 32,
                bV4V4Compression: BI_BITFIELDS,
                bV4RedMask: 0x000000ff,
                bV4GreenMask: 0x0000ff00,
                bV4BlueMask: 0x00ff0000,
                ..mem::zeroed()
            };
            let dc = GetDC(self.hwnd);
            if dc.is_null() {
                return false;
            }
            SetStretchBltMode(dc, COLORONCOLOR);
            let lines = StretchDIBits(
                dc,
                0,
                0,
                width as i32,
                height as i32,
                0,
                0,
                w,
                h,
                frame.data().as_ptr().cast(),
                std::ptr::addr_of!(info).cast(),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(self.hwnd, dc);
            if lines == 0 || lines == GDI_ERROR {
                return false;
            }
            if !self.painted {
                if !self.desktop.behind_icons(self.hwnd)
                    || SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA) == 0
                {
                    return false;
                }
                self.painted = true;
            }
            true
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            if GetWindowThreadProcessId(self.hwnd, null_mut()) == GetCurrentThreadId() {
                DestroyWindow(self.hwnd);
            }
            // Let the shell repaint its own unchanged wallpaper. No settings mutation.
            if pid(self.desktop.worker) == self.desktop.shell {
                InvalidateRect(self.desktop.worker, null(), 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    #[test]
    #[ignore = "read-only check of an installed Neon wallpaper"]
    fn installed_wallpaper() {
        if std::env::var_os("NEON_CHECK_WALLPAPER").is_none() {
            return;
        }
        unsafe {
            let root = FindWindowW(w!("Progman"), null());
            let desktop = Desktop::locate(root, pid(GetShellWindow())).unwrap();
            let hwnd = FindWindowExW(desktop.parent, null_mut(), CLASS, null());
            assert!(!hwnd.is_null() && desktop.behind_icons(hwnd));
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(size(hwnd), size(desktop.parent));
            assert!(FindWindowExW(desktop.parent, hwnd, CLASS, null()).is_null());
            let mut opacity = 0;
            assert_ne!(
                GetLayeredWindowAttributes(hwnd, null_mut(), &mut opacity, null_mut()),
                0
            );
            assert_eq!(opacity, 255);
            println!(
                "Neon wallpaper pid={} size={:?} opacity={}",
                pid(hwnd),
                size(hwnd),
                opacity
            );
        }
    }
    #[test]
    #[ignore = "interactive Windows desktop: briefly shows a test wallpaper behind icons"]
    fn real_desktop_stack() {
        let mut host = Host::create().unwrap();
        let desktop = host.desktop;
        let hwnd = host.hwnd;
        let mut image = Pixmap::new(1280, 720).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(25, 15, 37, 255));
        assert!(host.pump());
        assert!(host.present(&image));
        assert!(host.pump());
        assert!(desktop.behind_icons(hwnd));
        assert_eq!(size(hwnd), Some(host.size()));
        unsafe {
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_ne!(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CHILD, 0);
            let dc = GetDC(hwnd);
            assert!(!dc.is_null());
            let pixel = GetPixel(dc, 20, 20);
            ReleaseDC(hwnd, dc);
            assert_eq!(pixel, 25 | (15 << 8) | (37 << 16), "RGBA to COLORREF");
            let styles = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            assert_eq!(
                styles & (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_LAYERED),
                WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_LAYERED
            );
            assert_eq!(IsWindowEnabled(hwnd), 0);
            let list = FindWindowExW(desktop.def_view, null_mut(), w!("SysListView32"), null());
            assert_eq!(pid(list), desktop.shell);
            assert_eq!(GetAncestor(list, GA_PARENT), desktop.def_view);
            println!(
                "raised={} size={:?} visible={}",
                desktop.parent != desktop.worker,
                host.size(),
                host.visible()
            );
            drop(host);
            assert_eq!(IsWindow(hwnd), 0);
            assert_eq!(GetAncestor(list, GA_PARENT), desktop.def_view);
            assert_eq!(pid(desktop.worker), desktop.shell);
        }
    }
}
