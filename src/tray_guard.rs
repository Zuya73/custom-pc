//! Explorer raises the whole taskbar while creating XAML flyouts. Preserve the existing
//! surface and repair z-order directly on shell events, before the next animation tick.
use crate::layer::{bounds, find, visible};
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

thread_local! {
 static WATCH:Cell<(HWND,HWND)>=const{Cell::new((null_mut(),null_mut()))};
}
pub fn repair(dock: HWND, shell: HWND) {
    unsafe {
        if dock.is_null() || shell.is_null() || !visible(dock) || !visible(shell) {
            return;
        }
        let z = GetWindow(shell, GW_HWNDPREV);
        if z == dock || bounds(dock) != bounds(shell) {
            return;
        }
        // Do not cover unrelated popups or native context menus.
        let mut h = GetWindow(dock, GW_HWNDPREV);
        let mut above = false;
        for _ in 0..256 {
            if h.is_null() {
                break;
            }
            if h == shell {
                above = true;
                break;
            }
            h = GetWindow(h, GW_HWNDPREV);
        }
        if !above {
            return;
        }
        SetWindowPos(
            dock,
            if z.is_null() { HWND_TOPMOST } else { z },
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
        );
    }
}
unsafe extern "system" fn shell_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object != 0 {
        return;
    }
    let (dock, shell) = WATCH.get();
    repair(dock, shell);
}
const EVENTS: [u32; 6] = [
    EVENT_SYSTEM_FOREGROUND,
    EVENT_OBJECT_REORDER,
    EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_FOCUS,
    EVENT_OBJECT_SHOW,
    EVENT_OBJECT_HIDE,
];
#[derive(Default)]
pub struct Guard {
    hooks: Vec<(u32, HWINEVENTHOOK)>,
    attempted: Option<std::time::Instant>,
    pid: u32,
}
impl Guard {
    pub fn sync(&mut self, dock: HWND) {
        let shell = if !dock.is_null() {
            find("Shell_TrayWnd")
        } else {
            null_mut()
        };
        let mut pid = 0;
        unsafe {
            if !shell.is_null() {
                GetWindowThreadProcessId(shell, &mut pid);
            }
        }
        if pid == self.pid && (pid == 0 || WATCH.get() == (dock, shell)) {
            // Keep healthy subscriptions. Explorer can reject individual event hooks
            // while its taskbar is starting, so retry only the missing ones.
            if pid == 0
                || self.hooks.len() == EVENTS.len()
                || self.attempted.is_some_and(|t| t.elapsed().as_secs() < 2)
            {
                return;
            }
        } else {
            self.clear();
        }
        if pid == 0 {
            return;
        }
        self.pid = pid;
        WATCH.set((dock, shell));
        self.attempted = Some(std::time::Instant::now());
        for event in EVENTS {
            if self.hooks.iter().any(|&(n, _)| n == event) {
                continue;
            }
            let hook = unsafe {
                SetWinEventHook(
                    event,
                    event,
                    null_mut(),
                    Some(shell_event),
                    pid,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if !hook.is_null() {
                self.hooks.push((event, hook))
            }
        }
    }
    fn clear(&mut self) {
        WATCH.set((null_mut(), null_mut()));
        self.attempted = None;
        for (_, hook) in self.hooks.drain(..) {
            unsafe {
                UnhookWinEvent(hook);
            }
        }
        self.pid = 0;
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clear()
    }
}
