//! Win32 callback and UI-thread mailbox. Never borrow application state here.
use crate::{config::PanelMode, layer::cursor};
use std::{
    cell::RefCell,
    mem,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

pub(crate) const START_MOVED: u32 = WM_APP + 11;
pub(crate) const SWITCH_PANEL: u32 = WM_APP + 12;
pub(crate) const OPEN_CENTER: u32 = WM_APP + 13;
pub(crate) fn set_dock_group(group: usize) {
    if group <= 4 {
        EVENTS.with(|q| q.borrow_mut().push(Event::DockGroup(group as u8)));
    }
}
pub fn open_center() {
    EVENTS.with(|q| q.borrow_mut().push(Event::Center));
}
pub(crate) const TRAY: u32 = WM_APP + 10;
pub(crate) enum Event {
    Shelf(bool),
    DockGroup(u8),
    Switch(usize),
    Files(HWND, POINT, Vec<std::path::PathBuf>),
    Click(HWND, POINT),
    Key(HWND, u32, Option<POINT>),
    Char(HWND, char),
    Mode(PanelMode),
    Launcher,
    Center,
    Clean,
    Down(HWND, POINT),
    RightDown(HWND, POINT),
    Up,
    Move(POINT),
    Menu(HWND, POINT),
    Show,
    Taskbar,
    Resume,
    Display,
    Devices,
}
thread_local! { static EVENTS:RefCell<Vec<Event>>=const{RefCell::new(Vec::new())};
 static BROADCAST_OWNER:std::cell::Cell<HWND>=const{std::cell::Cell::new(null_mut())};
 static WHEEL:RefCell<Wheel>=RefCell::new(Wheel::default());
 static RESTART:u32=unsafe{RegisterWindowMessageW(w!("TaskbarCreated"))};
}
// A precision wheel can send several small deltas for one detent. A new
// window, a pause or a reversal must not inherit a partial previous scroll.
#[derive(Default)]
struct Wheel {
    last: Option<(HWND, Instant)>,
    remainder: i32,
}
impl Wheel {
    fn steps(&mut self, h: HWND, delta: i16, now: Instant) -> i32 {
        let delta = i32::from(delta);
        if delta == 0 {
            return 0;
        }
        let continuing = self.last.replace((h, now)).is_some_and(|(prev, at)| {
            prev == h && now.saturating_duration_since(at) < Duration::from_millis(500)
        });
        if !continuing || delta.signum() != self.remainder.signum() {
            self.remainder = 0;
        }
        let total = self.remainder + delta;
        self.remainder = total % WHEEL_DELTA as i32;
        total / WHEEL_DELTA as i32
    }
}
#[test]
fn wheel_accumulates_only_within_the_same_gesture() {
    let mut wheel = Wheel::default();
    let (a, b) = (1usize as HWND, 2usize as HWND);
    let now = Instant::now();
    for delta in [30, 30, 0, 30] {
        assert_eq!(wheel.steps(a, delta, now), 0);
    }
    assert_eq!(wheel.steps(a, 30, now), 1);
    assert_eq!(wheel.steps(a, -250, now), -2);
    assert_eq!(wheel.steps(a, -110, now), -1);
    assert_eq!(wheel.steps(a, 100, now), 0);
    assert_eq!(wheel.steps(b, 100, now), 0);
    assert_eq!(wheel.steps(b, -120, now), -1);
    assert_eq!(wheel.steps(b, 90, now), 0);
    assert_eq!(wheel.steps(b, 90, now + Duration::from_secs(1)), 0);
}
// The tray owns the broadcast registration independently of hotkey reconfiguration.
pub(crate) struct BroadcastOwner(HWND);
impl BroadcastOwner {
    pub(crate) fn bind(hwnd: HWND) -> Self {
        BROADCAST_OWNER.set(hwnd);
        Self(hwnd)
    }
}
impl Drop for BroadcastOwner {
    fn drop(&mut self) {
        if BROADCAST_OWNER.get() == self.0 {
            BROADCAST_OWNER.set(null_mut());
        }
    }
}
pub(crate) fn drain() -> Vec<Event> {
    EVENTS.with(|q| mem::take(&mut *q.borrow_mut()))
}

#[test]
fn broadcasts_follow_the_tray_lifetime() {
    let a = 1usize as HWND;
    let b = 2usize as HWND;
    let first = BroadcastOwner::bind(a);
    assert_eq!(BROADCAST_OWNER.get(), a);
    let second = BroadcastOwner::bind(b);
    drop(first);
    assert_eq!(BROADCAST_OWNER.get(), b);
    drop(second);
    assert!(BROADCAST_OWNER.get().is_null());
}
fn broadcast(owner: bool, msg: u32, wp: WPARAM, restart: u32) -> Option<Event> {
    if !owner {
        return None;
    }
    match msg {
        WM_DISPLAYCHANGE => Some(Event::Display),
        WM_SETTINGCHANGE if wp == SPI_SETWORKAREA as usize => Some(Event::Display),
        WM_POWERBROADCAST if wp == PBT_APMRESUMEAUTOMATIC as usize => Some(Event::Resume),
        WM_DEVICECHANGE if matches!(wp, 0x8000 | 0x8004 | 7) => Some(Event::Devices),
        _ if restart != 0 && msg == restart => Some(Event::Taskbar),
        _ => None,
    }
}
#[test]
fn shell_broadcasts_have_one_recipient_per_process() {
    let restart = 0xc123;
    for (msg, wp) in [
        (WM_DISPLAYCHANGE, 0),
        (WM_SETTINGCHANGE, SPI_SETWORKAREA as usize),
        (WM_DEVICECHANGE, 7),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize),
        (restart, 0),
    ] {
        let deliveries = (0..32)
            .filter(|&i| broadcast(i == 3, msg, wp, restart).is_some())
            .count();
        assert_eq!(deliveries, 1);
    }
    assert!(matches!(
        broadcast(true, restart, 0, restart),
        Some(Event::Taskbar)
    ));
    assert!(matches!(
        broadcast(
            true,
            WM_POWERBROADCAST,
            PBT_APMRESUMEAUTOMATIC as usize,
            restart
        ),
        Some(Event::Resume)
    ));
    assert!(broadcast(true, WM_POWERBROADCAST, 0, restart).is_none());
    assert!(broadcast(true, WM_SETTINGCHANGE, 0, restart).is_none());
    assert!(broadcast(true, 0, 0, 0).is_none());
}
// The two halves of lParam are signed, including during mouse capture.
// WM_MOUSEWHEEL is already in screen space, button and motion messages are not.
fn unpack_point(lp: LPARAM) -> POINT {
    POINT {
        x: i32::from(lp as i16),
        y: i32::from((lp >> 16) as i16),
    }
}

fn pointer_event(h: HWND, msg: u32, p: POINT) -> Event {
    match msg {
        WM_LBUTTONDOWN => Event::Down(h, p),
        WM_RBUTTONDOWN => Event::RightDown(h, p),
        WM_RBUTTONUP => Event::Menu(h, p),
        WM_LBUTTONUP => {
            EVENTS.with_borrow_mut(|q| {
                q.push(Event::Click(h, p));
                q.push(Event::Move(p));
            });
            Event::Up
        }
        _ => Event::Move(p),
    }
}

#[test]
fn delayed_buttons_keep_their_own_positions_and_release_order() {
    let h = 1usize as HWND;
    let pack = |x: i16, y: i16| ((y as u16 as isize) << 16) | x as u16 as isize;
    let down = unpack_point(pack(-1900, -20));
    let up = unpack_point(pack(-1810, 100));
    let right = unpack_point(pack(340, -125));
    for (msg, p) in [
        (WM_LBUTTONDOWN, down),
        (WM_LBUTTONUP, up),
        (WM_RBUTTONUP, right),
    ] {
        let e = pointer_event(h, msg, p);
        EVENTS.with_borrow_mut(|q| q.push(e));
    }
    assert!(matches!(
        drain().as_slice(),
        [
            Event::Down(_, POINT { x: -1900, y: -20 }),
            Event::Click(_, POINT { x: -1810, y: 100 }),
            Event::Move(POINT { x: -1810, y: 100 }),
            Event::Up,
            Event::Menu(_, POINT { x: 340, y: -125 }),
        ]
    ));
}

pub(crate) unsafe extern "system" fn window_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if matches!(msg, WM_DRAWITEM | WM_MEASUREITEM)
        && wp == 0
        && crate::context_menu::handle(msg, lp)
    {
        return 1;
    }
    // Explorer, device, power and display broadcasts arrive once per top-level
    // window. Only the permanent tray owner should rebuild shared UI state.
    let owner = h == BROADCAST_OWNER.get();
    let event = match msg {
        WM_SETCURSOR if lp as u16 == HTCLIENT as u16 && crate::palette::set_cursor(h) => return 1,
        crate::winkey::SWITCH => Event::Switch(wp),
        WM_DROPFILES => {
            use std::os::windows::ffi::OsStringExt;
            let hd = wp as HDROP;
            let mut pt = POINT { x: 0, y: 0 };
            let mut files = vec![];
            let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
            if n <= 32
                && DragQueryPoint(hd, &mut pt) != 0
                && windows_sys::Win32::Graphics::Gdi::ClientToScreen(h, &mut pt) != 0
            {
                for i in 0..n {
                    let len = DragQueryFileW(hd, i, null_mut(), 0);
                    if len > 32767 {
                        files.clear();
                        break;
                    }
                    let mut buf = vec![0; len as usize + 1];
                    if DragQueryFileW(hd, i, buf.as_mut_ptr(), len + 1) != len {
                        files.clear();
                        break;
                    }
                    files.push(std::ffi::OsString::from_wide(&buf[..len as usize]).into());
                }
            }
            DragFinish(hd);
            Event::Files(h, pt, files)
        }
        WM_SETTINGCHANGE if owner && wp != SPI_SETWORKAREA as usize => {
            crate::motion::invalidate();
            return DefWindowProcW(h, msg, wp, lp);
        }
        WM_MOUSEACTIVATE if GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOACTIVATE as isize == 0 => {
            return MA_ACTIVATE as isize
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_KEYDOWN => Event::Key(h, wp as u32, None),
        WM_CHAR => Event::Char(h, char::from_u32(wp as u32).unwrap_or_default()),
        WM_MOUSEWHEEL => {
            let steps = WHEEL.with_borrow_mut(|w| w.steps(h, (wp >> 16) as i16, Instant::now()));
            let key = if steps > 0 { 0x21 } else { 0x22 };
            EVENTS.with_borrow_mut(|q| {
                for _ in 0..steps.unsigned_abs() {
                    q.push(Event::Key(h, key, Some(unpack_point(lp))));
                }
            });
            return 0;
        }
        OPEN_CENTER => Event::Center,
        crate::winkey::LAUNCH => Event::Launcher,
        WM_HOTKEY if wp == 44 || wp == 45 => Event::Shelf(wp == 44),
        WM_HOTKEY if wp == 46 => Event::Clean,
        WM_HOTKEY if wp == 43 => Event::Center,
        WM_HOTKEY if wp == 41 => Event::Mode(PanelMode::Stock),
        WM_HOTKEY if wp == 42 => Event::Launcher,
        SWITCH_PANEL => Event::Mode(if wp == 1 {
            PanelMode::Custom
        } else {
            PanelMode::Stock
        }),
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MOUSEMOVE => {
            let mut p = unpack_point(lp);
            if windows_sys::Win32::Graphics::Gdi::ClientToScreen(h, &mut p) != 0 {
                pointer_event(h, msg, p)
            } else if msg == WM_LBUTTONUP {
                Event::Up
            } else {
                return 0;
            }
        }
        WM_CAPTURECHANGED => Event::Up,
        WM_CLOSE if GetWindowLongPtrW(h, GWLP_USERDATA) == 1 => Event::Key(h, 27, None),
        WM_CLOSE | WM_ENDSESSION if msg == WM_CLOSE || wp != 0 => {
            PostQuitMessage(0);
            return 0;
        }
        TRAY if lp as u32 == WM_LBUTTONUP => Event::Show,
        // NOTIFYICON_VERSION 0 callbacks carry the event ID, not coordinates.
        TRAY if lp as u32 == WM_RBUTTONUP => Event::Menu(null_mut(), cursor()),
        _ => match broadcast(owner, msg, wp, RESTART.with(|id| *id)) {
            Some(event) => event,
            None => return DefWindowProcW(h, msg, wp, lp),
        },
    };
    EVENTS.with(|q| q.borrow_mut().push(event));
    isize::from(msg == WM_POWERBROADCAST)
}
