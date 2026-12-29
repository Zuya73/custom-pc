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
    target: Option<(usize, bool, bool, u32, u32)>,
    border: Option<Tint>,
    title: Option<Tint>,
    windows: Vec<Position>,
    fade: Option<(std::time::Instant, u32, u32)>,
}
impl Workspace {
    pub fn sync(&mut self, cfg: &Settings, paused: bool) {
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
            let start = if crate::ui::animations_enabled() {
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
