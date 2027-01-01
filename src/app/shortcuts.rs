//! Shortcuts for UI surfaces that are unavailable during fullscreen.
use super::*;

#[derive(Default)]
pub(super) struct Shortcuts {
    registered: [bool; 3],
    retry: [Option<Instant>; 3],
}

impl Shortcuts {
    fn sync(
        &mut self,
        now: Instant,
        enabled: [bool; 3],
        mut set: impl FnMut(i32, u16, bool) -> bool,
    ) {
        for (i, (id, vk)) in [(42, VK_SPACE), (44, VK_V), (45, VK_B)]
            .into_iter()
            .enumerate()
        {
            if !enabled[i] {
                self.retry[i] = None;
            }
            if self.registered[i] == enabled[i] || self.retry[i].is_some_and(|at| now < at) {
                continue;
            }
            if set(id, vk, enabled[i]) {
                self.registered[i] = enabled[i];
                self.retry[i] = None;
            } else {
                self.retry[i] = Some(now + Duration::from_secs(3));
            }
        }
    }
}

impl App {
    pub(super) fn sync_shortcuts(&mut self, dock_visible: bool) {
        let owner = self.widgets[0].hwnd;
        let enabled = [dock_visible, self.cfg.clipboard_history, self.cfg.shortcuts]
            .map(|enabled| enabled && !self.fullscreen_focus);
        self.shortcuts
            .sync(Instant::now(), enabled, |id, vk, enable| unsafe {
                if enable {
                    RegisterHotKey(owner, id, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, vk.into()) != 0
                } else {
                    UnregisterHotKey(owner, id);
                    true
                }
            });
    }
}

#[test]
fn releases_visible_surfaces_and_retries_only_the_busy_shortcut() {
    let mut keys = Shortcuts::default();
    let now = Instant::now();
    keys.sync(now, [true; 3], |id, _, _| id != 42);
    assert_eq!(keys.registered, [false, true, true]);
    keys.sync(now, [true; 3], |_, _, _| unreachable!());
    keys.sync(now + Duration::from_secs(3), [true; 3], |id, vk, on| {
        assert_eq!((id, vk, on), (42, VK_SPACE, true));
        true
    });
    let mut released = Vec::new();
    keys.sync(now + Duration::from_secs(4), [false; 3], |id, _, on| {
        assert!(!on);
        released.push(id);
        true
    });
    assert_eq!(released, [42, 44, 45]);
    keys.sync(
        now + Duration::from_secs(5),
        [true, false, true],
        |_, _, on| on,
    );
    assert_eq!(keys.registered, [true, false, true]);
}
