use std::{cell::Cell, ptr::null_mut};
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
 static SWITCHING:Cell<bool>=const{Cell::new(false)};
 static OWNER:Cell<HWND>=const{Cell::new(null_mut())};
 static STATE:Cell<Tap>=const{Cell::new(Tap{held:0,pending:false})};
}
const STATUS: *const u16 = windows_sys::core::w!("NeonTokyo.WinBinding");

#[derive(Default, Copy, Clone)]
struct Tap {
    held: u8,
    pending: bool,
}
impl Tap {
    fn step(&mut self, key: u16, down: bool, modified: bool) -> bool {
        let bit = match key {
            VK_LWIN => 1,
            VK_RWIN => 2,
            _ => {
                self.pending = false;
                return false;
            }
        };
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
            let owner = OWNER.get();
            let active = SWITCHING.get();
            if key == VK_TAB
                && (active
                    || (down
                        && event.flags & LLKHF_ALTDOWN != 0
                        && ![VK_CONTROL, VK_LWIN, VK_RWIN, VK_RMENU]
                            .into_iter()
                            .any(held)))
            {
                if !down {
                    return 1;
                }
                if PostMessageW(owner, SWITCH, if held(VK_SHIFT) { 2 } else { 1 }, 0) != 0 {
                    SWITCHING.set(true);
                    return 1;
                }
            } else if active {
                if !down && matches!(key, VK_MENU | VK_LMENU | VK_RMENU) {
                    SWITCHING.set(false);
                    PostMessageW(owner, SWITCH, 3, 0);
                } else if down
                    && !matches!(
                        key,
                        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU | VK_LMENU | VK_RMENU
                    )
                {
                    SWITCHING.set(false);
                    PostMessageW(owner, SWITCH, 4, 0);
                    if key == VK_ESCAPE {
                        return 1;
                    }
                }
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
        if !keys.switcher {
            SWITCHING.set(false);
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
#[ignore = "check registered shortcut in a running Neon process"]
fn installed_binding() {
    if std::env::var_os("NEON_CHECK_WIN").is_none() {
        return;
    }
    unsafe {
        let h = FindWindowW(
            crate::layer::CLASS,
            windows_sys::core::w!("Neon Tokyo Rust · Часы"),
        );
        assert!(!h.is_null());
        assert!(!GetPropW(h, STATUS).is_null());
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
