use super::*;
thread_local! {static DEADLINE:std::cell::Cell<Option<Instant>>=const{std::cell::Cell::new(None)};}
#[cfg(test)]
pub(super) fn set_deadline(t: Instant) {
    DEADLINE.set(Some(t));
}
pub(crate) fn cancel_timer() {
    DEADLINE.set(None);
}
pub(super) fn timer_minutes() -> Option<u64> {
    DEADLINE.get().map(|t| {
        t.saturating_duration_since(Instant::now())
            .as_secs()
            .div_ceil(60)
            .max(1)
    })
}
pub(crate) fn check_timer(now: Instant) -> bool {
    if let Some(t) = DEADLINE.get().filter(|t| *t <= now) {
        cancel_timer();
        // A suspended PC must not shut down unexpectedly when it wakes hours later.
        if now.duration_since(t) < Duration::from_secs(8) {
            #[cfg(not(test))]
            crate::power::power_confirmed(30);
            return true;
        }
    }
    false
}
impl Launcher {
    pub(super) fn invoke_power(&mut self, i: usize) -> bool {
        if self.power.take().is_some() && i < 3 {
            self.confirm_power(i + 28);
        }
        false
    }
    pub fn confirm_power(&mut self, action: usize) {
        if !(28..=30).contains(&action) {
            return;
        }
        self.power = None;
        self.favorites = false;
        self.delay = 0;
        self.creating = None;
        self.confirm = Some(action);
        self.approve = false;
        self.pressed_confirm = false;
        self.hits.clear();
        self.dirty = true;
    }
    pub(super) fn resolve_power(&mut self, approve: bool) -> bool {
        self.dirty = true;
        self.pressed_confirm = false;
        let Some(action) = self.confirm.take() else {
            return false;
        };
        let valid = approve && (28..=30).contains(&action);
        if valid && action == 30 && matches!(self.delay, 15 | 30 | 60) {
            DEADLINE.set(Some(Instant::now() + Duration::from_secs(self.delay * 60)));
            self.delay = 0;
            self.hits.clear();
            return true;
        }
        #[cfg(not(test))]
        if valid {
            crate::power::power_confirmed(action);
        }
        valid
    }
}
