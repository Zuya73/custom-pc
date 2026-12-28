//! Optional single-modifier shortcut. Keep Windows shortcuts intact: never
//! block physical input. The only remembered state is a pending Win tap.
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const LAUNCH: u32 = WM_APP + 14;
thread_local! {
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
        if event.flags & LLKHF_INJECTED == 0 {
            let key = event.vkCode as u16;
            let mut state = STATE.get();
            if matches!(key, VK_LWIN | VK_RWIN) || state.pending {
                let modified = matches!(key, VK_LWIN | VK_RWIN)
                    && [VK_CONTROL, VK_MENU, VK_SHIFT]
                        .iter()
                        .any(|k| GetAsyncKeyState(*k as i32) < 0);
                let idle = state.held == 0;
                let launch = state.step(key, event.flags & LLKHF_UP == 0, modified);
                if idle && state.pending {
                    // Unassigned VK 0xE8 marks the Win press as a chord for the native shell.
                    let mask = [0, KEYEVENTF_KEYUP].map(|flags| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: 0xe8,
                                dwFlags: flags,
                                ..std::mem::zeroed()
                            },
                        },
                    });
                    if SendInput(2, mask.as_ptr(), std::mem::size_of::<INPUT>() as i32) != 2 {
                        state.pending = false;
                    }
                }
                STATE.set(state);
                if launch {
                    PostMessageW(OWNER.get(), LAUNCH, 0, 0);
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
    pub fn sync(&mut self, enable: bool, owner: HWND) {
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
                } else {
                    SetPropW(owner, STATUS, 1usize as HANDLE);
                }
            }
        }
    }
}
impl Drop for Binding {
    fn drop(&mut self) {
        self.sync(false, null_mut());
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
