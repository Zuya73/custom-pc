use crate::config::Rect;
use std::{
    mem,
    ptr::{null, null_mut},
};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
pub const CLASS: *const u16 = windows_sys::core::w!("NeonTokyoRustLayer");
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn find(class: &str) -> HWND {
    unsafe { FindWindowW(wide(class).as_ptr(), null()) }
}
pub fn child(parent: HWND, class: &str) -> HWND {
    unsafe { FindWindowExW(parent, null_mut(), wide(class).as_ptr(), null()) }
}
pub fn bounds(hwnd: HWND) -> Option<Rect> {
    unsafe {
        let mut r = mem::zeroed();
        if hwnd.is_null() || GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
        Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}
pub fn visible(h: HWND) -> bool {
    unsafe {
        if h.is_null() || IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
            return false;
        }
        let mut cloak = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4);
        cloak == 0
    }
}
pub fn area() -> Rect {
    unsafe {
        let mut r: RECT = mem::zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0) == 0 {
            return screen();
        }
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}
pub fn screen() -> Rect {
    unsafe {
        Rect::new(
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        )
    }
}
pub fn cursor() -> POINT {
    unsafe {
        let mut p = mem::zeroed();
        GetCursorPos(&mut p);
        p
    }
}

pub fn register(proc: WNDPROC) -> bool {
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: proc,
            lpszClassName: CLASS,
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..mem::zeroed()
        };
        RegisterClassW(&wc) != 0
    }
}

// A top-down 32-bit DIB uses BGRA; tiny-skia already premultiplies the alpha.
fn dib(p: &Pixmap) -> (HBITMAP, *mut u8) {
    unsafe {
        let mut info: BITMAPINFO = mem::zeroed();
        info.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = p.width() as i32;
        info.bmiHeader.biHeight = -(p.height() as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut data = null_mut();
        let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if !bitmap.is_null() {
            copy_pixels(data.cast(), p);
        }
        (bitmap, data.cast())
    }
}
unsafe fn copy_pixels(data: *mut u8, p: &Pixmap) {
    let out = std::slice::from_raw_parts_mut(data, p.data().len());
    for (dst, src) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(p.data().as_chunks::<4>().0)
    {
        dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
    }
}
// Reuse a selected, top-down DIB until the layer changes size.
// Each surface lives on the thread which created its DC.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    data: *mut u8,
    size: (u32, u32),
}
impl Surface {
    fn new(p: &Pixmap) -> Option<Self> {
        unsafe {
            let (bitmap, data) = dib(p);
            if bitmap.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                DeleteObject(bitmap);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                DeleteDC(dc);
                DeleteObject(bitmap);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                old,
                data,
                size: (p.width(), p.height()),
            })
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
pub fn icon(pic: &Pixmap) -> HICON {
    unsafe {
        let (color, _) = dib(pic);
        let mask = CreateBitmap(pic.width() as i32, pic.height() as i32, 1, 1, null());
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            hbmColor: color,
            hbmMask: mask,
            ..mem::zeroed()
        });
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}
// Build the outline once per size. Animate just the affected BGRA pixels
// without compositing another transparent topmost window or repainting text.
struct EdgeMask {
    bounds: (u32, u32, u32, bool, bool, u8),
    pixels: Vec<(usize, u8, u8, [u8; 4])>,
}
impl EdgeMask {
    fn new((w, h, radius, top, bottom, stroke): (u32, u32, u32, bool, bool, u8)) -> Self {
        use crate::draw::*;
        let mut b = Pixmap::new(w, h).unwrap();
        let p = round(5., 5., 402., 144., 17.);
        line(
            &mut b,
            &p,
            &solid(WHITE),
            stroke as f32 * 0.1,
            tiny_skia::Transform::from_scale(w as f32 / 412., h as f32 / 154.),
        );
        let mut pixels = Vec::new();
        for (i, c) in b.pixels().iter().enumerate() {
            let x = (i as u32 % w) as f32 / w as f32;
            let y = (i as u32 / w) as f32 / h as f32;
            let side = (top && y < 0.24) || (bottom && y > 0.76);
            let alpha = if side {
                ((1.2 - ((x.min(1. - x) * 412.) - 4.5).abs()).clamp(0., 1.) * 255.) as u8
            } else {
                c.alpha()
            };
            if alpha > 0 {
                pixels.push((i, alpha, ((0.76 * x + 0.24 * y) * 255.) as u8, [0; 4]));
            }
        }
        Self {
            bounds: (w, h, radius, top, bottom, stroke),
            pixels,
        }
    }
}
pub struct Layer {
    rim: Option<EdgeMask>,
    new_base: bool,
    pub hwnd: HWND,
    shown: bool,
    last: Rect,
    z: HWND,
    surface: Option<Surface>,
    appear: Option<std::time::Instant>,
    alpha: u8,
}
impl Layer {
    pub fn new(title: &str, interactive: bool) -> Self {
        unsafe {
            let flags = WS_EX_LAYERED
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | if interactive { 0 } else { WS_EX_TRANSPARENT };
            let hwnd = CreateWindowExW(
                flags,
                CLASS,
                wide(title).as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(
                !hwnd.is_null(),
                "CreateWindowExW failed: {}",
                GetLastError()
            );
            Self {
                hwnd,
                rim: None,
                new_base: true,
                shown: false,
                last: Rect::default(),
                z: null_mut(),
                surface: None,
                appear: None,
                alpha: 0,
            }
        }
    }
    pub fn hide(&mut self) {
        self.appear = None;
        if self.shown {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shown = false
        }
    }
    pub(crate) fn opacity(&self) -> u8 {
        self.alpha
    }
    pub fn upload(&mut self, r: Rect, p: &Pixmap, alpha: u8) -> bool {
        let size = (p.width(), p.height());
        if size != (r.w as u32, r.h as u32) {
            return false;
        }
        match &self.surface {
            Some(surface) if surface.size == size => unsafe {
                GdiFlush();
                copy_pixels(surface.data, p)
            },
            _ => self.surface = Surface::new(p),
        }
        self.new_base = true;
        self.present(r, alpha)
    }
    pub(crate) fn flow(&mut self, phase: f32, seam: (bool, bool)) {
        if !self.shown {
            return;
        }
        let Some(surface) = &self.surface else {
            return;
        };
        let (w, h) = surface.size;
        let key = (
            w,
            h,
            crate::palette::radius(17.).to_bits(),
            seam.0,
            seam.1,
            crate::palette::stroke(),
        );
        if self.rim.as_ref().is_none_or(|r| r.bounds != key) {
            self.rim = Some(EdgeMask::new(key));
            self.new_base = true;
        }
        let rim = self.rim.as_mut().unwrap();
        let stops = [
            crate::draw::ICE,
            crate::draw::LILAC,
            crate::draw::PINK,
            crate::draw::ICE,
        ]
        .map(crate::palette::map);
        let ramp: [[u8; 3]; 256] = std::array::from_fn(|i| {
            let u = (phase + i as f32 / 256.).fract();
            if let Some([r, g, b, _]) = crate::palette::gradient_at(1. - (u * 2. - 1.).abs()) {
                return [b, g, r];
            }
            let pos = u * 3.;
            let j = pos as usize;
            std::array::from_fn(|k| {
                (stops[j][2 - k] as f32 * (1. - pos.fract())
                    + stops[j + 1][2 - k] as f32 * pos.fract()) as u8
            })
        });
        // Only this thread writes the selected DIB. Flush deferred GDI reads first.
        let bytes = unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(surface.data, w as usize * h as usize * 4)
        };
        for (i, opacity, index, base) in &mut rim.pixels {
            let px = &mut bytes[*i * 4..*i * 4 + 4];
            if self.new_base {
                base.copy_from_slice(px);
            }
            let color = ramp[*index as usize];
            let weight = u32::from(*opacity);
            for k in 0..3 {
                px[k] = ((u32::from(base[k]) * (255 - weight)
                    + u32::from(color[k]) * weight * u32::from(base[3]) / 255)
                    / 255) as u8;
            }
        }
        self.new_base = false;
        self.present(self.last, self.alpha);
    }
    pub(crate) fn present(&mut self, r: Rect, alpha: u8) -> bool {
        let Some(surface) = &self.surface else {
            return false;
        };
        let dc = surface.dc;
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &POINT { x: r.x, y: r.y },
                &SIZE { cx: r.w, cy: r.h },
                dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );

            if ok != 0 {
                self.alpha = alpha;
                self.last = r
            }
            ok != 0
        }
    }
    pub fn place(&mut self, r: Rect, z: HWND) {
        unsafe {
            if IsIconic(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = false;
            }
            // Recheck the real location after Explorer recenters Start. Never use SWP_NOMOVE here.
            if !self.shown
                || z != self.z
                || self.last != r
                || bounds(self.hwnd) != Some(r)
                || IsWindowVisible(self.hwnd) == 0
            {
                self.shown = SetWindowPos(
                    self.hwnd,
                    z,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                ) != 0;
                self.last = r;
                self.z = z;
            }
        }
    }
    // Insert between a shell window and the next higher window. In particular,
    // a third-party context menu must stay above the frame when focus changes.
    #[cfg(test)]
    pub fn above(&mut self, target: HWND, r: Rect, render: impl FnOnce() -> Pixmap) {
        self.above_with_alpha(target, r, 255, render)
    }
    pub fn above_taskbar(&mut self, host: HWND, r: Rect) {
        // upload() has already filled the backing DIB. Never replace it with a
        // transparent placeholder during initial placement or a size change.
        if self
            .surface
            .as_ref()
            .is_none_or(|s| s.size != (r.w as u32, r.h as u32))
        {
            return;
        }
        unsafe {
            let z = GetWindow(host, GW_HWNDPREV);
            if z == self.hwnd && self.shown && visible(self.hwnd) && bounds(self.hwnd) == Some(r) {
                return;
            }
            let z = if z == self.hwnd {
                GetWindow(self.hwnd, GW_HWNDPREV)
            } else {
                z
            };
            self.z = HWND_BOTTOM;
            self.place(r, if z.is_null() { HWND_TOPMOST } else { z });
        }
    }
    pub fn above_with_alpha(
        &mut self,
        target: HWND,
        r: Rect,
        alpha: u8,
        render: impl FnOnce() -> Pixmap,
    ) {
        unsafe {
            let mut z = GetWindow(target, GW_HWNDPREV);
            if z == self.hwnd {
                z = GetWindow(self.hwnd, GW_HWNDPREV);
            } else {
                self.z = HWND_BOTTOM;
            }
            self.overlay_alpha(r, if z.is_null() { HWND_TOPMOST } else { z }, alpha, render);
        }
    }
    pub fn reveal_above(&mut self, target: HWND, r: Rect, render: impl FnOnce() -> Pixmap) {
        if !self.shown && crate::ui::animations_enabled() {
            self.appear = Some(std::time::Instant::now());
        }
        self.above_with_alpha(
            target,
            r,
            if self.appear.is_some() {
                self.alpha.min(if self.shown { 255 } else { 24 })
            } else {
                255
            },
            render,
        );
    }
    pub fn start_fade(&mut self) {
        self.appear = Some(std::time::Instant::now());
    }
    pub fn fade(&mut self) -> bool {
        let Some(start) = self.appear else {
            return false;
        };
        let progress = crate::motion::fraction(start.elapsed().as_secs_f32() / 0.14);
        let a = (24. + 231. * progress).round() as u8;
        if self.alpha != a && !self.present(self.last, a) {
            self.hide();
            return false;
        }
        if a == 255 {
            self.appear = None;
        }
        self.appear.is_some()
    }
    #[cfg(test)]
    pub fn overlay(&mut self, r: Rect, z: HWND, render: impl FnOnce() -> Pixmap) {
        self.overlay_alpha(r, z, 255, render)
    }
    pub fn overlay_alpha(&mut self, r: Rect, z: HWND, alpha: u8, render: impl FnOnce() -> Pixmap) {
        let ok = if self.last.w != r.w || self.last.h != r.h || self.surface.is_none() {
            self.upload(r, &render(), alpha)
        } else {
            self.alpha == alpha || self.present(r, alpha)
        };
        if !ok {
            self.hide();
            return;
        }
        self.place(r, z);
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

pub fn work_for(r: Rect) -> Rect {
    monitor_rect(r, false)
}
pub fn monitor_rect(r: Rect, full: bool) -> Rect {
    unsafe {
        let rect = RECT {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        };
        let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return area();
        }
        let w = if full { info.rcMonitor } else { info.rcWork };
        Rect::new(w.left, w.top, w.right - w.left, w.bottom - w.top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires running Neon Tokyo on the Windows desktop"]
    fn running_shell_layers() {
        let _guard = DESKTOP_TEST.lock().unwrap();
        let app = |s: &str| unsafe { FindWindowW(CLASS, wide(s).as_ptr()) };
        let logo = app("Neon · Пуск");
        let bar = find("Shell_TrayWnd");
        let start = child(bar, "Start");
        let s = bounds(start).unwrap();
        let dock = app("Neon · Док");
        let rect = bounds(logo).unwrap();
        println!(
            "logo {rect:?}, taskbar start {s:?}, visible={}, above={}",
            visible(logo),
            higher_than(logo, bar)
        );
        for label in ["Часы", "Нагрузка", "Погода", "Яндекс Музыка"] {
            let widget = app(&format!("Neon Tokyo Rust · {label}"));
            println!("{label} {:?} visible={}", bounds(widget), visible(widget));
            assert!(visible(widget));
        }
        let cfg = crate::config::Settings::load(area());
        match cfg.panel_mode {
            crate::config::PanelMode::Custom => {
                println!(
                    "dock {:?} visible={} above={}",
                    bounds(dock),
                    visible(dock),
                    higher_than(dock, bar)
                );
                let foreground = unsafe { GetForegroundWindow() };
                let b = bounds(bar).unwrap();
                let primary_full = crate::shell::fullscreen_on(foreground, monitor_rect(b, true));
                assert!(!visible(logo));
                if primary_full {
                    assert!(
                        !visible(dock),
                        "primary dock overlaps a fullscreen application"
                    );
                } else {
                    assert!(visible(dock) && higher_than(dock, bar));
                    assert_eq!(bounds(dock), Some(b));
                    for x in [80, b.w / 2, b.w - 100] {
                        unsafe {
                            assert_eq!(
                                WindowFromPoint(POINT {
                                    x: b.x + x,
                                    y: b.y + 24
                                }),
                                dock
                            );
                        }
                    }
                }
                let other = find("Shell_SecondaryTrayWnd");
                let monitor = bounds(other).map(|r| monitor_rect(r, true));
                println!("secondary host {other:?} bounds {:?} visible {} monitor {:?} fullscreen {} custom {:?}",bounds(other),visible(other),monitor,monitor.is_some_and(|m|crate::shell::fullscreen_on(foreground,m)),bounds(app("Neon · Дополнительный док")));
                if visible(other)
                    && bounds(other).is_some_and(|r| {
                        matches!(r.h, 48 | 60 | 72 | 84 | 96) && r.w * 48 >= 800 * r.h
                    })
                {
                    // A secondary bar may never have been positioned if Neon
                    // started while a game already occupied that monitor.
                    let full = crate::shell::fullscreen_on(foreground, monitor.unwrap());
                    let mut h = null_mut();
                    let mut found = false;
                    loop {
                        h = unsafe {
                            FindWindowExW(
                                null_mut(),
                                h,
                                CLASS,
                                wide("Neon · Дополнительный док").as_ptr(),
                            )
                        };
                        if h.is_null() {
                            break;
                        }
                        if visible(h)
                            && bounds(h).is_some_and(|r| monitor_rect(r, true) == monitor.unwrap())
                        {
                            assert!(!full, "secondary dock overlaps a fullscreen application");
                            assert_eq!(bounds(h), bounds(other));
                            assert!(higher_than(h, other));
                            assert!(!found, "duplicate secondary dock");
                            found = true;
                        }
                    }
                    assert_eq!(found, !full, "incorrect secondary dock visibility");
                }
            }
            crate::config::PanelMode::Stock => {
                assert!(
                    visible(bar)
                        && !visible(dock)
                        && !visible(logo)
                        && !visible(app("Neon · Панель"))
                        && !visible(app("Neon · Приложения"))
                );
            }
            _ if cfg.logo => {
                assert!(visible(logo) && higher_than(logo, bar));
                assert_eq!((rect.x, rect.y), (s.x + 12, s.y + 13));
            }
            _ => assert!(!visible(logo)),
        }
    }
    static DESKTOP_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn higher_than(upper: HWND, lower: HWND) -> bool {
        let mut h = lower;
        for _ in 0..1024 {
            h = unsafe { GetWindow(h, GW_HWNDPREV) };
            if h.is_null() {
                break;
            }
            if h == upper {
                return true;
            }
        }
        false
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn logo_follows_raised_taskbar_even_without_moving() {
        let _guard = DESKTOP_TEST.lock().unwrap();
        let _ = register(Some(DefWindowProcW));
        let r = Rect::new(-14000, -14000, 23, 23);
        let mut bar = Layer::new("Test taskbar", true);
        let mut logo = Layer::new("Test logo", false);
        bar.overlay(r, HWND_TOPMOST, crate::draw::logo);
        logo.above(bar.hwnd, r, crate::draw::logo);
        for dx in [0, 0, 22, -22, 0] {
            let moved = Rect { x: r.x + dx, ..r };
            unsafe {
                assert_ne!(
                    SetWindowPos(
                        bar.hwnd,
                        HWND_TOPMOST,
                        moved.x,
                        r.y,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE
                    ),
                    0
                );
            }
            assert!(higher_than(bar.hwnd, logo.hwnd));
            logo.above(bar.hwnd, moved, crate::draw::logo);
            assert!(higher_than(logo.hwnd, bar.hwnd));
            assert_eq!(bounds(logo.hwnd), Some(moved));
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn reuse_and_resize_backing_surface() {
        let _guard = DESKTOP_TEST.lock().unwrap();
        let _ = register(Some(DefWindowProcW));
        let mut layer = Layer::new("Test surface", false);
        let r = Rect::new(-12000, -12000, 23, 23);
        let p = crate::draw::logo();
        assert!(layer.upload(r, &p, 255));
        let first = layer.surface.as_ref().unwrap().dc;
        for a in 1..=64 {
            assert!(layer.upload(r, &p, a));
            assert_eq!(layer.surface.as_ref().unwrap().dc, first);
        }
        assert!(layer.upload(
            Rect { w: 46, h: 46, ..r },
            &Pixmap::new(46, 46).unwrap(),
            255
        ));
        assert_eq!(layer.surface.as_ref().unwrap().size, (46, 46));
    }
    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn menu_stays_above_tray_frame() {
        let _guard = DESKTOP_TEST.lock().unwrap();
        let _ = register(Some(DefWindowProcW));
        let r = Rect::new(-12000, -12000, 23, 23);
        let mut host = Layer::new("Test overflow host", true);
        let mut frame = Layer::new("Test frame", false);
        let mut menu = Layer::new("Test popup", true);
        host.overlay(r, HWND_TOPMOST, crate::draw::logo);
        frame.above(host.hwnd, r, crate::draw::logo);
        menu.overlay(r, HWND_TOPMOST, crate::draw::logo);
        // Simulate the former focus handler raising the frame above the menu.
        unsafe {
            SetWindowPos(
                frame.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        frame.above(host.hwnd, r, crate::draw::logo);
        assert!(higher_than(menu.hwnd, frame.hwnd));
        assert!(higher_than(frame.hwnd, host.hwnd));
    }
}

#[cfg(test)]
mod rim_tests {
    use super::*;
    #[test]
    fn animated_edges_skip_center_and_column_seams() {
        for (w, h) in [(268, 100), (412, 154), (618, 231)] {
            let outer = EdgeMask::new((w, h, 17f32.to_bits(), false, false, 14));
            let joined = EdgeMask::new((w, h, 17f32.to_bits(), true, true, 14));
            assert!(!joined.pixels.is_empty() && joined.pixels.len() < outer.pixels.len());
            assert!(outer.pixels.len() < (w * h / 8) as usize);
            for (index, _, _, _) in joined.pixels {
                let x = index as u32 % w;
                assert!(x < w / 10 || x > w * 9 / 10);
                assert!(index < (w * h) as usize);
            }
        }
    }
}
