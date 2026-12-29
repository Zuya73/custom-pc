//! Session-only window placement snapshots and reversible DWM color hints.
//! Never paint a separate topmost frame or modify another window's style bits.
use crate::{config::Settings, draw, layer};
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::WindowsAndMessaging::*,
};

pub fn recovery() {
    use windows_sys::{core::w, Win32::System::Recovery::*};
    // Let Windows offer to restart Neon after a crash. This doesn't change
    // login behavior or start another background process.
    unsafe {
        RegisterApplicationRestart(w!("--recovered"), RESTART_NO_PATCH | RESTART_NO_REBOOT);
    }
}
fn owner(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut pid);
    }
    pid
}
fn normal(h: HWND) -> bool {
    unsafe {
        if h.is_null()
            || !layer::visible(h)
            || owner(h) == std::process::id()
            || h == GetShellWindow()
        {
            return false;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        (ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0)
            && (style & WS_CAPTION) == WS_CAPTION
            && (GetWindow(h, GW_OWNER).is_null() || ex & WS_EX_APPWINDOW != 0)
    }
}
fn class_is(h: HWND, class: &str) -> bool {
    let mut buf = [0; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 64) };
    buf[..n as usize].iter().copied().eq(class.encode_utf16())
}
fn color(ink: draw::Ink) -> u32 {
    let [r, g, b, _] = crate::palette::map(ink);
    u32::from_le_bytes([r, g, b, 0])
}
fn get(h: HWND, attr: i32) -> Option<u32> {
    let mut v = 0u32;
    (unsafe { DwmGetWindowAttribute(h, attr as u32, (&mut v as *mut u32).cast(), 4) } >= 0)
        .then_some(v)
}
fn set(h: HWND, attr: i32, v: u32) -> bool {
    unsafe { DwmSetWindowAttribute(h, attr as u32, (&v as *const u32).cast(), 4) >= 0 }
}
struct Tint {
    h: HWND,
    pid: u32,
    attr: i32,
    old: u32,
    applied: u32,
}
fn blend(from: u32, to: u32, k: f32) -> u32 {
    let a = from.to_le_bytes();
    let b = to.to_le_bytes();
    u32::from_le_bytes(std::array::from_fn(|i| {
        (a[i] as f32 * (1. - k) + b[i] as f32 * k).round() as u8
    }))
}
impl Tint {
    fn update(&mut self, next: u32) -> bool {
        if next == self.applied {
            return true;
        }
        if owner(self.h) != self.pid
            || get(self.h, self.attr) != Some(self.applied)
            || !set(self.h, self.attr, next)
        {
            return false;
        }
        self.applied = next;
        true
    }
}
impl Drop for Tint {
    fn drop(&mut self) {
        if owner(self.h) == self.pid && get(self.h, self.attr) == Some(self.applied) {
            set(self.h, self.attr, self.old);
        }
    }
}
fn apply(h: HWND, attr: i32, value: u32) -> Option<Tint> {
    let pid = owner(h);
    let old = get(h, attr)?;
    if pid == 0 || old == value || !set(h, attr, value) {
        return None;
    }
    Some(Tint {
        h,
        pid,
        attr,
        old,
        applied: value,
    })
}
#[derive(Default)]
pub struct Workspace {
    zone: Zones,
    target: Option<(usize, bool, bool, u32, u32)>,
    border: Option<Tint>,
    title: Option<Tint>,
    windows: Vec<Position>,
    fade: Option<(std::time::Instant, u32, u32)>,
}
impl Workspace {
    pub fn sync(&mut self, cfg: &Settings, paused: bool) {
        self.zone.tick(if paused { 0 } else { cfg.window_zones });
        let front = if !paused && (cfg.focus_border || cfg.explorer_style) {
            unsafe { GetForegroundWindow() }
        } else {
            null_mut()
        };
        let edge = color(draw::LILAC);
        let caption = color([40, 22, 57, 255]);
        let key = (
            front as usize,
            cfg.focus_border,
            cfg.explorer_style,
            edge,
            caption,
        );
        if self.target == Some(key) {
            return;
        }
        let same = self.target.is_some_and(|(h, b, t, ..)| {
            h == front as usize && b == cfg.focus_border && t == cfg.explorer_style
        });
        self.target = Some(key);
        if same {
            self.fade = None;
            if let Some(border) = &mut self.border {
                border.update(edge);
            }
            if let Some(title) = &mut self.title {
                title.update(caption);
            }
            return;
        }
        self.fade = None;
        self.border = None;
        self.title = None;
        if !normal(front) {
            return;
        }
        if cfg.focus_border {
            let start = if crate::motion::animations_enabled() {
                blend(0x30231c, edge, 0.28)
            } else {
                edge
            };
            self.border = apply(front, DWMWA_BORDER_COLOR, start);
            if start != edge && self.border.is_some() {
                self.fade = Some((std::time::Instant::now(), start, edge));
            }
        }
        if cfg.explorer_style && class_is(front, "CabinetWClass") {
            self.title = apply(front, DWMWA_CAPTION_COLOR, caption);
        }
    }
    pub fn animate(&mut self) -> bool {
        let Some((at, from, to)) = self.fade else {
            return false;
        };
        let t = (at.elapsed().as_secs_f32() / 0.14).min(1.);
        if let Some(border) = &mut self.border {
            if border.update(blend(from, to, 1. - (1. - t).powi(3))) && t < 1. {
                return true;
            }
        }
        self.fade = None;
        false
    }
    pub fn save(&mut self) -> String {
        let mut rows: Vec<Position> = Vec::new();
        unsafe {
            EnumWindows(Some(collect), (&mut rows as *mut Vec<Position>) as LPARAM);
        }
        if rows.is_empty() {
            return "Нет подходящих открытых окон".into();
        }
        self.windows = rows;
        format!("Сохранено окон · {}", self.windows.len())
    }
    pub fn restore(&self) -> String {
        if self.windows.is_empty() {
            return "Сначала сохраните расположение окон".into();
        }
        let count = self.windows.iter().filter(|w| w.restore()).count();
        format!("Восстановлено окон · {count} из {}", self.windows.len())
    }
}
struct Position {
    h: HWND,
    pid: u32,
    thread: u32,
    placement: WINDOWPLACEMENT,
}
unsafe extern "system" fn collect(h: HWND, ptr: LPARAM) -> BOOL {
    if normal(h) && GetWindowTextLengthW(h) > 0 {
        let mut p: WINDOWPLACEMENT = zeroed();
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(h, &mut pid);
        if pid != 0 && thread != 0 && GetWindowPlacement(h, &mut p) != 0 {
            let rows = &mut *(ptr as *mut Vec<Position>);
            rows.push(Position {
                h,
                pid,
                thread,
                placement: p,
            });
        }
    }
    1
}
impl Position {
    fn restore(&self) -> bool {
        unsafe {
            let mut pid = 0;
            if GetWindowThreadProcessId(self.h, &mut pid) != self.thread
                || pid != self.pid
                || IsWindowVisible(self.h) == 0
            {
                return false;
            }
            let mut p = self.placement;
            if MonitorFromRect(&p.rcNormalPosition, MONITOR_DEFAULTTONULL).is_null() {
                return false;
            }
            p.flags |= WPF_ASYNCWINDOWPLACEMENT;
            if p.showCmd == SW_SHOWNORMAL as u32 {
                p.showCmd = SW_SHOWNOACTIVATE as u32;
            }
            SetWindowPlacement(self.h, &p) != 0
        }
    }
}
#[test]
fn no_invalid_targets() {
    let w = Workspace::default();
    assert!(w.restore().contains("Сначала"));
    assert!(!normal(null_mut()));
    assert!(apply(null_mut(), DWMWA_BORDER_COLOR, 0xffffff).is_none());
}
#[test]
#[ignore = "temporary off-screen window; no user window is modified"]
fn reversible_border() {
    use windows_sys::core::w;
    unsafe {
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Neon test"),
            WS_OVERLAPPEDWINDOW,
            -8000,
            -8000,
            200,
            140,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!h.is_null());
        let old = get(h, DWMWA_BORDER_COLOR);
        if old.is_some() {
            let tint = apply(h, DWMWA_BORDER_COLOR, 0x5522f0).expect("DWM border");
            assert_eq!(get(h, DWMWA_BORDER_COLOR), Some(0x5522f0));
            drop(tint);
            assert_eq!(get(h, DWMWA_BORDER_COLOR), old);
        }
        DestroyWindow(h);
    }
}

#[test]
#[ignore = "exercise placement only on an invisible test surface"]
fn session_restore() {
    use windows_sys::core::w;
    unsafe {
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("STATIC"),
            w!("Neon snapshot"),
            WS_POPUP,
            24,
            24,
            200,
            140,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!h.is_null());
        SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA);
        ShowWindow(h, SW_SHOWNOACTIVATE);
        let mut placement: WINDOWPLACEMENT = zeroed();
        placement.length = size_of::<WINDOWPLACEMENT>() as u32;
        assert_ne!(GetWindowPlacement(h, &mut placement), 0);
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(h, &mut pid);
        let mut saved = Position {
            h,
            pid,
            thread,
            placement,
        };
        assert_ne!(
            SetWindowPos(
                h,
                null_mut(),
                64,
                80,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER
            ),
            0
        );
        saved.pid = 0;
        assert!(!saved.restore());
        saved.pid = pid;
        assert!(saved.restore());
        let mut rect = zeroed::<RECT>();
        GetWindowRect(h, &mut rect);
        DestroyWindow(h);
        assert_eq!((rect.left, rect.top), (24, 24));
        assert!(!saved.restore());
    }
}

use crate::config::Rect;
fn target_zone(mode: u8, a: Rect, p: POINT) -> Option<Rect> {
    if a.w < 640 || a.h < 360 || p.x < a.x || p.x >= a.right() || p.y < a.y || p.y >= a.bottom() {
        return None;
    }
    let (cols, rows) = match mode {
        1 => (2, 1),
        2 => (3, 1),
        3 => (2, 2),
        _ => return None,
    };
    let cell = |v: i32, origin: i32, size: i32, n: i32| {
        let i = ((v - origin + 1) * n - 1) / size;
        let lo = origin + i * size / n;
        let hi = origin + (i + 1) * size / n;
        (lo + 5, hi - lo - 10)
    };
    let (x, w) = cell(p.x, a.x, a.w, cols);
    let (y, h) = cell(p.y, a.y, a.h, rows);
    Some(Rect::new(x, y, w, h))
}
#[derive(Default)]
struct Zones {
    moving: Option<(HWND, u32, Rect)>,
    target: Option<Rect>,
    outline: Option<layer::Layer>,
}
impl Zones {
    fn clear(&mut self) {
        if self.target.take().is_some() {
            self.outline = None;
        }
    }
    fn tick(&mut self, mode: u8) {
        if mode == 0 {
            self.moving = None;
            self.clear();
            return;
        }
        unsafe {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
            let shift = GetAsyncKeyState(VK_SHIFT as i32) < 0;
            let down = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
            if self.moving.is_none() && !down {
                return;
            }
            let h = GetForegroundWindow();
            let mut info: GUITHREADINFO = zeroed();
            info.cbSize = size_of::<GUITHREADINFO>() as u32;
            if h.is_null()
                || GetGUIThreadInfo(0, &mut info) == 0
                || GetAsyncKeyState(VK_ESCAPE as i32) < 0
            {
                self.clear();
                self.moving = None;
                return;
            }
            if info.flags & GUI_INMOVESIZE == 0 {
                if let (Some((id, pid, orig)), Some(r)) = (self.moving.take(), self.target) {
                    if !down
                        && shift
                        && id == h
                        && owner(h) == pid
                        && normal(h)
                        && IsZoomed(h) == 0
                        && layer::bounds(h).is_some_and(|b| b.w == orig.w && b.h == orig.h)
                    {
                        SetWindowPos(
                            h,
                            null_mut(),
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
                        );
                    }
                }
                self.clear();
                return;
            }
            if info.hwndMoveSize != h
                || !normal(h)
                || GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME == 0
            {
                self.clear();
                self.moving = None;
                return;
            }
            let Some(r) = layer::bounds(h) else {
                self.clear();
                return;
            };
            if !self.moving.is_some_and(|(id, _, _)| id == h) {
                self.clear();
                self.moving = Some((h, owner(h), r));
                return;
            }
            let (_, _, start) = self.moving.unwrap();
            if !shift || start == r || start.w != r.w || start.h != r.h {
                self.clear();
                return;
            }
            let p = layer::cursor();
            let a = layer::work_for(Rect::new(p.x, p.y, 1, 1));
            let Some(next) = target_zone(mode, a, p) else {
                self.clear();
                return;
            };
            if self.target == Some(next) {
                return;
            }
            if next.w as i64 * next.h as i64 > 12_000_000 {
                self.clear();
                return;
            }
            let Some(mut pic) = tiny_skia::Pixmap::new(next.w as u32, next.h as u32) else {
                self.clear();
                return;
            };
            let t = tiny_skia::Transform::identity();
            let shape = draw::round(2., 2., next.w as f32 - 4., next.h as f32 - 4., 16.);
            draw::fill(&mut pic, &shape, &draw::solid([125, 94, 225, 38]), t);
            draw::line(
                &mut pic,
                &shape,
                &draw::edge(next.w as f32, next.h as f32),
                2.,
                t,
            );
            let wnd = self
                .outline
                .get_or_insert_with(|| layer::Layer::new("Neon · Зона", false));
            if wnd.upload(next, &pic, 255) {
                wnd.place(next, HWND_TOPMOST);
                self.target = Some(next)
            } else {
                self.clear()
            }
        }
    }
}
#[test]
fn odd_and_negative_zone_edges() {
    let a = Rect::new(-1921, -100, 1921, 1081);
    for mode in 1..=3 {
        for point in [(-1921, -100), (-1, 980), (-985, 700)] {
            let r = target_zone(
                mode,
                a,
                POINT {
                    x: point.0,
                    y: point.1,
                },
            )
            .unwrap();
            assert!(r.x >= a.x && r.right() <= a.right() && r.bottom() <= a.bottom());
        }
    }
    assert!(target_zone(1, a, POINT { x: 0, y: 10 }).is_none());
    assert!(target_zone(0, a, POINT { x: -1, y: 10 }).is_none());
}
