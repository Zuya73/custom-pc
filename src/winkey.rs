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
 static PENDING:Cell<Option<bool>>=const{Cell::new(None)};
}

fn tap(
    previous: Option<bool>,
    side: Option<bool>,
    down: bool,
    modified: bool,
) -> (Option<bool>, bool) {
    match (side, down) {
        _ if modified => (None, false),
        (None, _) => (None, false),
        (Some(side), true) => (Some(side), false),
        (Some(side), false) => (None, previous == Some(side)),
    }
}
unsafe extern "system" fn shortcut(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = &*(lp as *const KBDLLHOOKSTRUCT);
        if event.flags & LLKHF_INJECTED == 0 {
            let side = match event.vkCode as u16 {
                VK_LWIN => Some(false),
                VK_RWIN => Some(true),
                _ => None,
            };
            if side.is_some() || PENDING.get().is_some() {
                let modified = side.is_some()
                    && [VK_CONTROL, VK_MENU, VK_SHIFT]
                        .iter()
                        .any(|k| GetAsyncKeyState(*k as i32) < 0);
                let down = event.flags & LLKHF_UP == 0;
                let (mut pending, launch) = tap(PENDING.get(), side, down, modified);
                if pending.is_some() && PENDING.get().is_none() {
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
                        pending = None;
                    }
                }
                PENDING.set(pending);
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
    requested: bool,
}
impl Binding {
    pub fn sync(&mut self, enable: bool, owner: HWND) {
        if enable == self.requested {
            return;
        }
        self.requested = enable;
        unsafe {
            if !self.hook.is_null() {
                UnhookWindowsHookEx(self.hook);
                self.hook = null_mut();
            }
            PENDING.set(None);
            OWNER.set(owner);
            if enable {
                self.hook = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(shortcut),
                    GetModuleHandleW(null_mut()),
                    0,
                );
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
fn standalone_and_chords() {
    for side in [false, true] {
        let (p, _) = tap(None, Some(side), true, false);
        assert!(tap(p, Some(side), false, false).1);
        let (p, _) = tap(p, None, true, false);
        assert!(!tap(p, Some(side), false, false).1);
        assert_eq!(tap(None, Some(side), true, true), (None, false));
    }
}
