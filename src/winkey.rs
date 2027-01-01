use std::{
    cell::Cell,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const LAUNCH: u32 = WM_APP + 14;
pub const SWITCH: u32 = WM_APP + 17;
#[derive(Clone, Copy, Default)]
pub struct Keys {
    pub start: bool,
    pub volume: bool,
    pub switcher: bool,
}
impl Keys {
    pub fn off() -> Self {
        Self::default()
    }
    fn enabled(self) -> bool {
        self.start || self.volume || self.switcher
    }
}
thread_local! {
 static KEYS:Cell<Keys>=const{Cell::new(Keys{start:false,volume:false,switcher:false})};
 static SWITCHING:Cell<SwitchGesture>=const{Cell::new(SwitchGesture{active:false,tab:false,escape:false})};
 static OWNER:Cell<HWND>=const{Cell::new(null_mut())};
 static STATE:Cell<Tap>=const{Cell::new(Tap{held:0,pending:false,missing:None})};
}
const STATUS: *const u16 = windows_sys::core::w!("NeonTokyo.WinBinding");

#[derive(Default, Copy, Clone)]
struct Tap {
    held: u8,
    pending: bool,
    missing: Option<(u8, Instant)>,
}
impl Tap {
    // Win+L can lose the release on the secure desktop. The hook runs before
    // Windows updates async state, so require a persistent discrepancy across
    // polls. Never time out a held chord or synthesize a tap on recovery.
    fn reconcile(&mut self, left: bool, right: bool, now: Instant) {
        let physical = u8::from(left) | (u8::from(right) << 1);
        let missing = self.held & !physical;
        if missing == 0 {
            self.missing = None;
        } else if let Some((bits, since)) = self.missing.filter(|(bits, _)| *bits == missing) {
            if now.duration_since(since) >= Duration::from_millis(100) {
                self.held &= !bits;
                self.pending = false;
                self.missing = None;
            }
        } else {
            self.missing = Some((missing, now));
        }
    }

    fn step(&mut self, key: u16, down: bool, modified: bool) -> bool {
        let bit = match key {
            VK_LWIN => 1,
            VK_RWIN => 2,
            _ => {
                self.pending = false;
                return false;
            }
        };
        self.missing = None;
        if down {
            if self.held == 0 {
                self.pending = !modified
            } else if self.held != bit || modified {
                self.pending = false
            }
            self.held |= bit;
            return false;
        }
        let launch = self.pending && self.held == bit && !modified;
        self.held &= !bit;
        self.pending = false;
        launch
    }
}
#[derive(Default, Copy, Clone)]
struct SwitchGesture {
    active: bool,
    tab: bool,
    escape: bool,
}
impl SwitchGesture {
    // The low-level callback runs before the async key state changes. Never
    // swallow Alt itself: Windows needs the release for foreground activation.
    fn step(
        &mut self,
        key: u16,
        down: bool,
        alt: bool,
        held: impl Fn(u16) -> bool,
        mut post: impl FnMut(usize) -> bool,
    ) -> bool {
        if !down {
            return match key {
                VK_TAB => std::mem::take(&mut self.tab),
                VK_ESCAPE => std::mem::take(&mut self.escape),
                VK_LMENU | VK_MENU if self.active => {
                    self.active = false;
                    post(3);
                    false
                }
                _ => false,
            };
        }
        if matches!(key, VK_MENU | VK_LMENU) && !self.active {
            self.tab = false;
            self.escape = false;
        }
        if key == VK_TAB {
            // Esc (or another key) cancelled the gesture while Tab was still
            // down. Auto-repeat must not reopen it or reach the active app.
            if alt && self.tab && !self.active {
                return true;
            }
            self.tab = false;
            if alt
                && ![VK_CONTROL, VK_LWIN, VK_RWIN, VK_RMENU]
                    .into_iter()
                    .any(&held)
                && post(if held(VK_SHIFT) { 2 } else { 1 })
            {
                self.active = true;
                self.tab = true;
                return true;
            }
        }
        if key == VK_ESCAPE && self.escape && alt {
            return true;
        }
        if key == VK_ESCAPE {
            self.escape = false;
        }
        if self.active
            && !(alt && matches!(key, VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU | VK_LMENU))
        {
            self.active = false;
            post(4);
            if key == VK_ESCAPE && alt {
                self.escape = true;
                return true;
            }
        }
        false
    }
    fn reconcile(&mut self, alt: bool) -> bool {
        if !alt && self.active {
            self.active = false;
            return true;
        }
        false
    }
}
unsafe extern "system" fn shortcut(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = &*(lp as *const KBDLLHOOKSTRUCT);
        let key = event.vkCode as u16;
        let down = event.flags & LLKHF_UP == 0;
        let keys = KEYS.get();
        let held = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
        if keys.volume && matches!(key, VK_VOLUME_MUTE | VK_VOLUME_UP | VK_VOLUME_DOWN) {
            let chord = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(held);
            if crate::osd::volume_key(key, down, chord) {
                return 1;
            }
        }
        if keys.switcher && event.flags & LLKHF_INJECTED == 0 {
            let mut gesture = SWITCHING.get();
            let owner = OWNER.get();
            let consume = gesture.step(key, down, event.flags & LLKHF_ALTDOWN != 0, held, |cmd| {
                !owner.is_null() && PostMessageW(owner, SWITCH, cmd, 0) != 0
            });
            SWITCHING.set(gesture);
            if consume {
                return 1;
            }
        }
        if keys.start && event.flags & LLKHF_INJECTED == 0 {
            let mut state = STATE.get();
            if matches!(key, VK_LWIN | VK_RWIN) || state.pending {
                let modified = matches!(key, VK_LWIN | VK_RWIN)
                    && [VK_CONTROL, VK_MENU, VK_SHIFT]
                        .iter()
                        .any(|k| GetAsyncKeyState(*k as i32) < 0);
                let launch = state.step(key, event.flags & LLKHF_UP == 0, modified);
                STATE.set(state);
                // Only replace an isolated release. By now Windows has processed
                // the physical down. Never insert a mask into a real Win chord.
                if launch {
                    let owner = OWNER.get();
                    if !owner.is_null() && IsWindow(owner) != 0 {
                        let inputs = release_sequence(key);
                        if SendInput(
                            inputs.len() as u32,
                            inputs.as_ptr(),
                            std::mem::size_of::<INPUT>() as i32,
                        ) == inputs.len() as u32
                        {
                            PostMessageW(owner, LAUNCH, 0, 0);
                            return 1;
                        }
                    }
                    // If injection is unavailable, pass the real release through.
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}
#[derive(Default)]
pub struct Binding {
    hook: HHOOK,
    retry: Option<std::time::Instant>,
}
impl Binding {
    pub fn sync(&mut self, keys: Keys, owner: HWND) {
        let enable = keys.enabled();
        // The worker can outlive the hook on a secondary fullscreen monitor.
        // Key-up events while suspended will not reach us.
        if !keys.volume {
            crate::osd::reset_volume_keys();
        }
        if KEYS.replace(keys).start != keys.start {
            STATE.set(Tap::default());
            if !self.hook.is_null() {
                unsafe {
                    if keys.start {
                        SetPropW(owner, STATUS, 1usize as HANDLE);
                    } else {
                        RemovePropW(OWNER.get(), STATUS);
                    }
                }
            }
        }
        let mut tap = STATE.get();
        if keys.start && tap.held != 0 {
            unsafe {
                tap.reconcile(
                    GetAsyncKeyState(VK_LWIN as i32) < 0,
                    GetAsyncKeyState(VK_RWIN as i32) < 0,
                    Instant::now(),
                );
            }
            STATE.set(tap);
        }
        if !keys.switcher {
            SWITCHING.set(SwitchGesture::default());
        } else {
            // A secure desktop switch or lost release must not steal a later plain Tab.
            let mut gesture = SWITCHING.get();
            if gesture.active && gesture.reconcile(unsafe { GetAsyncKeyState(VK_LMENU as i32) < 0 })
            {
                SWITCHING.set(gesture);
                if !owner.is_null() {
                    unsafe {
                        PostMessageW(owner, SWITCH, 4, 0);
                    }
                }
            }
        }
        if enable != self.hook.is_null() {
            if !enable {
                self.retry = None;
            }
            return;
        }
        if enable && self.retry.is_some_and(|t| std::time::Instant::now() < t) {
            return;
        }
        self.retry = None;
        unsafe {
            if !self.hook.is_null() {
                RemovePropW(OWNER.get(), STATUS);
                UnhookWindowsHookEx(self.hook);
                self.hook = null_mut();
            }
            STATE.set(Tap::default());
            OWNER.set(owner);
            if enable {
                self.hook = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(shortcut),
                    GetModuleHandleW(null_mut()),
                    0,
                );
                if self.hook.is_null() {
                    self.retry =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
                } else if keys.start {
                    SetPropW(owner, STATUS, 1usize as HANDLE);
                }
            }
        }
    }
}
impl Drop for Binding {
    fn drop(&mut self) {
        self.sync(Keys::off(), null_mut());
    }
}
#[cfg(test)]
mod switch_tests {
    use super::*;
    #[test]
    fn both_directions_and_early_alt_release() {
        let mut gesture = SwitchGesture::default();
        let mut sent = Vec::new();
        let mut post = |cmd| {
            sent.push(cmd);
            true
        };
        let none = |_| false;
        assert!(!gesture.step(VK_LMENU, true, false, none, &mut post));
        assert!(gesture.step(VK_TAB, true, true, none, &mut post));
        assert!(gesture.step(VK_TAB, false, true, none, &mut post));
        assert!(!gesture.step(VK_LSHIFT, true, true, none, &mut post));
        assert!(gesture.step(VK_TAB, true, true, |k| k == VK_SHIFT, &mut post));
        assert!(!gesture.step(VK_LSHIFT, false, true, none, &mut post));
        assert!(!gesture.step(VK_LMENU, false, false, none, &mut post));
        assert!(gesture.step(VK_TAB, false, false, none, &mut post));
        assert!(!gesture.step(VK_TAB, true, false, none, &mut post));
        assert!(!gesture.step(VK_TAB, false, false, none, &mut post));
        assert_eq!(sent, [1, 2, 3]);
    }
    #[test]
    fn escape_cancels_once_even_on_repeat() {
        let mut gesture = SwitchGesture::default();
        let mut sent = Vec::new();
        let mut step = |key, down| {
            gesture.step(
                key,
                down,
                true,
                |_| false,
                |cmd| {
                    sent.push(cmd);
                    true
                },
            )
        };
        assert!(step(VK_TAB, true));
        assert!(step(VK_ESCAPE, true));
        assert!(step(VK_ESCAPE, true));
        assert!(step(VK_TAB, false));
        assert!(step(VK_ESCAPE, false));
        assert!(!step(VK_LMENU, false));
        assert_eq!(sent, [1, 4]);
    }
    #[test]
    fn cancelled_tab_repeat_cannot_reopen_until_released() {
        let mut gesture = SwitchGesture::default();
        let mut sent = Vec::new();
        let mut step = |key, down| {
            gesture.step(
                key,
                down,
                true,
                |_| false,
                |cmd| {
                    sent.push(cmd);
                    true
                },
            )
        };
        assert!(step(VK_TAB, true));
        assert!(step(VK_ESCAPE, true));
        assert!(step(VK_TAB, true));
        assert!(step(VK_ESCAPE, false));
        assert!(step(VK_TAB, true));
        assert!(step(VK_TAB, false));
        assert!(step(VK_TAB, true));
        assert!(step(VK_TAB, false));
        assert!(!step(VK_LMENU, false));
        assert_eq!(sent, [1, 4, 1, 3]);
    }

    #[test]
    fn fresh_alt_chord_recovers_after_a_lost_tab_release() {
        let mut gesture = SwitchGesture::default();
        let none = |_| false;
        assert!(gesture.step(VK_TAB, true, true, none, |_| true));
        assert!(gesture.reconcile(false));
        assert!(!gesture.step(VK_LMENU, true, false, none, |_| unreachable!()));
        assert!(gesture.step(VK_TAB, true, true, none, |_| true));
        assert!(gesture.active);
    }

    #[test]
    fn lost_release_does_not_capture_plain_tab() {
        for poll in [true, false] {
            let mut gesture = SwitchGesture::default();
            assert!(gesture.step(VK_TAB, true, true, |_| false, |_| true));
            assert!(!gesture.reconcile(true));
            if poll {
                assert!(gesture.reconcile(false));
            }
            assert!(!gesture.step(
                VK_TAB,
                true,
                false,
                |_| false,
                |cmd| {
                    assert_eq!(cmd, 4);
                    true
                }
            ));
            assert!(!gesture.step(VK_TAB, false, false, |_| false, |_| unreachable!()));
            assert!(!gesture.active);
        }
    }
    #[test]
    fn modified_tab_and_failed_post_are_passed_through() {
        for modifier in [VK_CONTROL, VK_RMENU, VK_LWIN, VK_RWIN] {
            let mut gesture = SwitchGesture::default();
            assert!(!gesture.step(VK_TAB, true, true, |k| k == modifier, |_| unreachable!()));
            assert!(!gesture.step(VK_TAB, true, true, |_| false, |_| false));
            assert!(!gesture.step(VK_TAB, false, true, |_| false, |_| unreachable!()));
            assert!(gesture.step(VK_TAB, true, true, |_| false, |_| true));
            assert!(!gesture.step(
                modifier,
                true,
                true,
                |_| false,
                |cmd| {
                    assert_eq!(cmd, 4);
                    true
                }
            ));
            assert!(!gesture.active);
        }
    }
}
#[test]
fn single_tap_and_modifiers() {
    for win in [VK_LWIN, VK_RWIN] {
        let mut s = Tap::default();
        for _ in 0..3 {
            assert!(!s.step(win, true, false));
        }
        assert!(s.step(win, false, false));
        assert!(!s.step(win, false, false));
        assert!(!s.step(win, true, true));
        assert!(!s.step(win, true, false));
        assert!(!s.step(win, false, false));
    }
}
#[test]
fn lost_win_release_recovers_without_launching() {
    let t = Instant::now();
    for lost in [VK_LWIN, VK_RWIN] {
        for next in [VK_LWIN, VK_RWIN] {
            let mut s = Tap::default();
            assert!(!s.step(lost, true, false));
            assert!(!s.step(VK_L, true, false));
            s.reconcile(false, false, t);
            s.reconcile(false, false, t + Duration::from_millis(150));
            assert_eq!(s.held, 0);
            assert!(!s.pending);
            assert!(!s.step(next, true, false));
            assert!(s.step(next, false, false));
        }
    }
}
#[test]
fn delayed_async_state_does_not_cancel_a_real_tap() {
    let t = Instant::now();
    for key in [VK_LWIN, VK_RWIN] {
        let mut s = Tap::default();
        assert!(!s.step(key, true, false));
        s.reconcile(false, false, t);
        s.reconcile(false, false, t + Duration::from_millis(50));
        s.reconcile(
            key == VK_LWIN,
            key == VK_RWIN,
            t + Duration::from_millis(150),
        );
        s.reconcile(false, false, t + Duration::from_secs(2));
        assert!(s.step(key, false, false));
    }
}
#[test]
fn held_win_chord_has_no_timeout() {
    let t = Instant::now();
    for win in [VK_LWIN, VK_RWIN] {
        let mut s = Tap::default();
        assert!(!s.step(win, true, false));
        assert!(!s.step(VK_E, true, false));
        assert!(!s.step(VK_E, false, false));
        s.reconcile(false, false, t);
        for seconds in [1, 60, 120] {
            s.reconcile(
                win == VK_LWIN,
                win == VK_RWIN,
                t + Duration::from_secs(seconds),
            );
            assert!(!s.step(win, true, false));
        }
        assert!(!s.step(win, false, false));
    }
}
#[test]
fn losing_one_win_never_rearms_the_other_held_key() {
    let t = Instant::now();
    for held in [VK_LWIN, VK_RWIN] {
        let mut s = Tap::default();
        assert!(!s.step(VK_LWIN, true, false));
        assert!(!s.step(VK_RWIN, true, false));
        for elapsed in [0, 1, 60] {
            s.reconcile(
                held == VK_LWIN,
                held == VK_RWIN,
                t + Duration::from_secs(elapsed),
            );
        }
        assert!(!s.step(held, true, false));
        assert!(!s.step(held, false, false));
        assert_eq!(s.held, 0);
        assert!(!s.step(held, true, false));
        assert!(s.step(held, false, false));
    }
}
#[test]
fn chord_never_rearms_before_release() {
    for win in [VK_LWIN, VK_RWIN] {
        for key in 1..=254 {
            if key == win {
                continue;
            }
            for release_win_first in [true, false] {
                let mut s = Tap::default();
                assert!(!s.step(win, true, false));
                assert!(!s.step(key, true, false));
                if !release_win_first {
                    assert!(!s.step(key, false, false));
                }
                assert!(!s.step(win, true, false));
                assert!(!s.step(win, false, false));
                if release_win_first {
                    assert!(!s.step(key, false, false));
                }
                assert!(!s.step(win, true, false));
                assert!(s.step(win, false, false));
            }
        }
    }
}
#[test]
fn multi_key_chords() {
    for win in [VK_LWIN, VK_RWIN] {
        for keys in [
            [VK_SHIFT, VK_S],
            [VK_CONTROL, VK_D],
            [VK_MENU, VK_D],
            [VK_CONTROL, VK_RIGHT],
            [VK_SHIFT, VK_LEFT],
        ] {
            let mut s = Tap::default();
            for k in [win, keys[0], keys[1]] {
                assert!(!s.step(k, true, false));
            }
            for k in [keys[1], keys[0], win] {
                assert!(!s.step(k, false, false));
            }
        }
    }
}
#[test]
#[ignore = "requires running Neon with custom dock and Win shortcut enabled"]
fn installed_binding() {
    if std::env::var_os("NEON_CHECK_WIN").is_none() {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let (h, dock, foreground, bound) = unsafe {
            let h = FindWindowW(
                crate::layer::CLASS,
                windows_sys::core::w!("Neon Tokyo Rust · Часы"),
            );
            let dock = FindWindowW(crate::layer::CLASS, windows_sys::core::w!("Neon · Док"));
            (
                h,
                dock,
                GetForegroundWindow(),
                !h.is_null() && !GetPropW(h, STATUS).is_null(),
            )
        };
        let fullscreen = crate::shell::fullscreen_state(foreground);
        let visible = crate::layer::visible(dock);
        // The fullscreen transition may take one game-mode tick. Derive
        // expectations from the foreground, not the state under test.
        if !h.is_null()
            && !dock.is_null()
            && visible != fullscreen.primary
            && bound != fullscreen.focused
        {
            println!("fullscreen={fullscreen:?} dock={visible} win={bound}");
            return;
        }
        assert!(
            Instant::now() < deadline,
            "clock={h:?} dock={dock:?} fullscreen={fullscreen:?} visible={visible} win={bound}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn release_sequence(win: u16) -> [INPUT; 3] {
    // A neutral modifier tap suppresses Windows Start. Release Ctrl before
    // replacing the physical Win up so partial delivery cannot leave Win held.
    [
        (VK_LCONTROL, 0),
        (VK_LCONTROL, KEYEVENTF_KEYUP),
        (win, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY),
    ]
    .map(|(key, flags)| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..unsafe { std::mem::zeroed() }
            },
        },
    })
}
#[test]
fn matching_win_release_after_mask() {
    for win in [VK_LWIN, VK_RWIN] {
        let seq = release_sequence(win);
        let events =
            seq.map(|input| unsafe { (input.Anonymous.ki.wVk, input.Anonymous.ki.dwFlags) });
        assert_eq!(
            events,
            [
                (VK_LCONTROL, 0),
                (VK_LCONTROL, KEYEVENTF_KEYUP),
                (win, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)
            ]
        );
    }
}

#[cfg(test)]
pub fn test_media_callback(key: u16, down: bool) -> bool {
    let old = KEYS.replace(Keys {
        volume: true,
        ..Keys::default()
    });
    let e = KBDLLHOOKSTRUCT {
        vkCode: key as u32,
        scanCode: 0,
        flags: if down { 0 } else { LLKHF_UP },
        time: 0,
        dwExtraInfo: 0,
    };
    let result = unsafe { shortcut(HC_ACTION as i32, 0, (&e as *const KBDLLHOOKSTRUCT) as isize) };
    KEYS.set(old);
    result == 1
}
