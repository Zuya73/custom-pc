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

mod layout;
pub(super) type Screen = (i32, i32, u32, u32);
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

    pub(super) fn screens(&self) -> Option<Vec<Screen>> {
        layout::monitors(self.hwnd, self.extent)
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
                && GetWindowLongW(self.hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0
                && size(self.hwnd) == Some(self.extent)
                && size(self.desktop.parent) == Some(self.extent)
                && self.desktop.behind_icons(self.hwnd)
        }
    }

    pub(super) fn visible(&self) -> bool {
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 {
                return false;
            }
            let mut viewport: RECT = mem::zeroed();
            if GetWindowRect(self.hwnd, &mut viewport) == 0 {
                return true;
            }
            let mut scan = Coverage {
                shell: self.desktop.parent,
                icons: GetAncestor(self.desktop.def_view, GA_ROOT),
                all_covered: false,
            };
            // rcWork and WindowFromPoint use screen coordinates, including
            // negative coordinates on monitors to the left of the primary.
            EnumDisplayMonitors(
                null_mut(),
                &viewport,
                Some(check_monitor),
                std::ptr::addr_of_mut!(scan) as LPARAM,
            ) == 0
                || !scan.all_covered
        }
    }
    pub(super) fn present_bgra<'a>(
        &mut self,
        frames: impl IntoIterator<Item = (&'a [Screen], &'a Pixmap)>,
    ) -> bool {
        unsafe {
            if GetWindowThreadProcessId(self.hwnd, null_mut()) != GetCurrentThreadId() {
                return false;
            }
            let dc = GetDC(self.hwnd);
            if dc.is_null() {
                return false;
            }
            // Publish the first frame only once every screen is ready.
            let mut painted = false;
            let ok = frames.into_iter().all(|(screens, frame)| {
                screens.iter().all(|&screen| {
                    let lines = blit(dc, frame, screen);
                    painted = true;
                    lines != 0 && lines != GDI_ERROR
                })
            });
            ReleaseDC(self.hwnd, dc);
            if !ok || !painted {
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

struct Coverage {
    shell: HWND,
    icons: HWND,
    all_covered: bool,
}

fn contains(outer: RECT, inner: RECT) -> bool {
    outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

// A secondary monitor may be covered by an application without keyboard focus.
// Stop as soon as any work area is visible or a monitor can't be queried.
unsafe extern "system" fn check_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let scan = &mut *(data as *mut Coverage);
    scan.all_covered = false;
    let mut info: MONITORINFO = mem::zeroed();
    info.cbSize = mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return 0;
    }
    let area = info.rcWork;
    let x = area.left + (area.right - area.left) / 2;
    let y = area.top + (area.bottom - area.top) / 2;
    for pt in [
        POINT { x, y },
        POINT {
            x: area.left + 16,
            y,
        },
        POINT {
            x: area.right - 16,
            y,
        },
    ] {
        let top = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        if top.is_null()
            || top == scan.shell
            || top == scan.icons
            || IsWindowVisible(top) == 0
            || IsIconic(top) != 0
            || GetWindowLongW(top, GWL_EXSTYLE) as u32 & (WS_EX_TRANSPARENT | WS_EX_LAYERED) != 0
        {
            continue;
        }
        let mut cover: RECT = mem::zeroed();
        if GetWindowRect(top, &mut cover) != 0 && contains(cover, area) {
            scan.all_covered = true;
            return 1;
        }
    }
    0
}

// Feed opaque, top-down BGRX directly to GDI. RGBA bitfields would force
// a slow kernel conversion of every pixel even when there is no scaling.
unsafe fn blit(dc: HDC, frame: &Pixmap, (x, y, width, height): Screen) -> i32 {
    let (w, h) = (frame.width() as i32, frame.height() as i32);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..mem::zeroed()
        },
        ..mem::zeroed()
    };
    if width == w as u32 && height == h as u32 {
        return SetDIBitsToDevice(
            dc,
            x,
            y,
            width,
            height,
            0,
            0,
            0,
            height,
            frame.data().as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        );
    }
    SetStretchBltMode(dc, COLORONCOLOR);
    StretchDIBits(
        dc,
        x,
        y,
        width as i32,
        height as i32,
        0,
        0,
        w,
        h,
        frame.data().as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    )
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
    fn coverage_respects_negative_origins_and_taskbar() {
        let left = RECT {
            left: -1920,
            top: 180,
            right: 0,
            bottom: 1212,
        };
        let right = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1392,
        };
        let maximized = RECT {
            left: -1928,
            top: 172,
            right: 8,
            bottom: 1220,
        };
        assert!(contains(maximized, left));
        assert!(!contains(maximized, right));
        assert!(!contains(
            RECT {
                right: -1,
                ..maximized
            },
            left
        ));
        let across = RECT {
            left: -1920,
            ..right
        };
        assert!(contains(across, left) && contains(across, right));
    }

    #[test]
    fn native_and_stretched_bgrx_keep_orientation_and_channels() {
        let mut frame = Pixmap::new(4, 4).unwrap();
        frame.fill(tiny_skia::Color::from_rgba8(37, 15, 25, 255));
        frame.data_mut()[..4].copy_from_slice(&[172, 91, 13, 255]);
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let bmp = CreateBitmap(8, 8, 1, 32, null());
            assert!(!bmp.is_null());
            let prev = SelectObject(dc, bmp);
            assert!(!prev.is_null());
            for size in [4, 8] {
                assert!(blit(dc, &frame, (0, 0, size, size)) > 0);
                assert_eq!(GetPixel(dc, 0, 0), 13 | (91 << 8) | (172 << 16));
                assert_eq!(
                    GetPixel(dc, 0, size as i32 - 1),
                    25 | (15 << 8) | (37 << 16)
                );
            }
            // The TV starts partway across the virtual desktop. Both native and
            // scaled blits must leave the neighbouring display untouched.
            frame.fill(tiny_skia::Color::from_rgba8(8, 24, 76, 255));
            for size in [4, 3] {
                assert!(blit(dc, &frame, (4, 2, size, size)) > 0);
                assert_eq!(GetPixel(dc, 4, 2), 76 | (24 << 8) | (8 << 16));
                for (x, y) in [(3, 2), (4, 1), (4, 6)] {
                    assert_eq!(GetPixel(dc, x, y), 25 | (15 << 8) | (37 << 16));
                }
            }
            SelectObject(dc, prev);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }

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
    // A window can be fully opaque and correctly placed, yet never reach the
    // compositor. Sample only exposed desktop points, never application windows.
    #[test]
    #[ignore = "read-only check requiring exposed desktop space and active Neon wallpaper"]
    fn composed_wallpaper() {
        unsafe {
            let root = FindWindowW(w!("Progman"), null());
            let desktop = Desktop::locate(root, pid(GetShellWindow())).unwrap();
            let list = FindWindowExW(desktop.def_view, null_mut(), w!("SysListView32"), null());
            let host = FindWindowExW(desktop.parent, null_mut(), CLASS, null());
            assert!(!list.is_null() && !host.is_null() && desktop.behind_icons(host));
            let (w, h) = size(host).unwrap();
            let mut origin = POINT { x: 0, y: 0 };
            assert_ne!(ClientToScreen(host, &mut origin), 0);
            let surface = GetDC(host);
            let screen = GetDC(null_mut());
            assert!(!surface.is_null() && !screen.is_null());
            let (mut samples, mut matches, mut nonblack) = (0, 0, 0);
            for y in (17..h as i32).step_by(101) {
                for x in (23..w as i32).step_by(131) {
                    let pt = POINT {
                        x: origin.x + x,
                        y: origin.y + y,
                    };
                    if WindowFromPoint(pt) != list {
                        continue;
                    }
                    let src = GetPixel(surface, x, y);
                    let dst = GetPixel(screen, pt.x, pt.y);
                    if src == CLR_INVALID || dst == CLR_INVALID || WindowFromPoint(pt) != list {
                        continue;
                    }
                    samples += 1;
                    if src != 0 {
                        nonblack += 1;
                    }
                    if [0, 8, 16]
                        .iter()
                        .all(|i| ((src >> i) as u8).abs_diff((dst >> i) as u8) <= 12)
                    {
                        matches += 1;
                    }
                }
            }
            ReleaseDC(null_mut(), screen);
            ReleaseDC(host, surface);
            println!("composed wallpaper {matches}/{samples} exposed points match");
            assert!(samples >= 12, "uncover part of the desktop before testing");
            assert!(
                nonblack > 0 && matches * 2 > samples,
                "wallpaper missing behind icons"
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
        image.fill(tiny_skia::Color::from_rgba8(37, 15, 25, 255));
        assert!(host.pump());
        let screens = [(0, 0, host.extent.0, host.extent.1)];
        assert!(host.present_bgra([(screens.as_slice(), &image)]));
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
            assert_eq!(pixel, 25 | (15 << 8) | (37 << 16), "BGRA to COLORREF");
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
    #[test]
    #[ignore = "CPU timing with an offscreen GDI surface"]
    fn offscreen() {
        use super::super::{catalog, effects::Effects, Style};
        use crate::pacing::{period, Clock};
        use std::time::Instant;
        let paced = std::env::var_os("NEON_WALLPAPER_PACING").is_some();
        let photo = catalog::decode(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/wallpapers/Mazda RX-7.jpg")
                .as_path(),
            5120,
        )
        .unwrap();
        for (w, h, extent) in [
            (2560, 1440, (2560, 1440)),
            (3840, 1234, (4480, 1440)),
            (4480, 1440, (4480, 1440)),
        ] {
            let style = Style::default();
            let mut effects = Effects::desktop(&photo, w, h, style.brightness).unwrap();
            let mut render = Vec::new();
            let mut full = Vec::new();
            let mut gaps = Vec::new();
            let mut clock = Clock::new();
            let mut previous = Instant::now();
            unsafe {
                let dc = CreateCompatibleDC(null_mut());
                assert!(!dc.is_null());
                let bmp = CreateBitmap(extent.0 as i32, extent.1 as i32, 1, 32, null());
                assert!(!bmp.is_null());
                let prev = SelectObject(dc, bmp);
                assert!(!prev.is_null());
                for n in 0..128 {
                    if paced {
                        while !clock.due() {
                            clock.wait();
                        }
                    }
                    let start = Instant::now();
                    let frame = effects.frame(&style, n as f32 * 0.03);
                    let rt = start.elapsed();
                    assert!(blit(dc, frame, (0, 0, extent.0, extent.1)) > 0);
                    GdiFlush();
                    if n >= 8 {
                        gaps.push(start - previous);
                        render.push(rt);
                        full.push(start.elapsed());
                    }
                    previous = start;
                    if paced {
                        clock.advance(start, period(30), None);
                    }
                }
                SelectObject(dc, prev);
                DeleteObject(bmp);
                DeleteDC(dc);
            }
            render.sort_unstable();
            full.sort_unstable();
            println!(
                "{w}x{h} to {extent:?}: effects median {:?} p95 {:?}, with GDI median {:?} p95 {:?}",
                render[60], render[114], full[60], full[114]
            );
            if paced {
                gaps.sort_unstable();
                println!(
                    "interval mean {:?} p95 {:?}",
                    gaps.iter().sum::<Duration>() / 120,
                    gaps[114]
                );
            }
        }
    }
}
