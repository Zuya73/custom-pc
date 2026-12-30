//! Installations are committed by the setup process. A worker thread or the
//! mere existence of a new process is not evidence that the UI is responsive.
use super::{ready_event, CloseHandle, OpenEventW, SetEvent, EVENT_MODIFY_STATE};
use std::time::{Duration, Instant};

pub(crate) fn installed() -> Result<(), &'static str> {
    let path = crate::config::folder().join("neon-tokyo.exe");
    if std::env::current_exe()
        .is_ok_and(|exe| exe.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    {
        Ok(())
    } else {
        Err("Для этой копии скачайте установщик с GitHub.")
    }
}

pub(crate) struct Startup {
    pid: u32,
    start: Instant,
    last: Instant,
    ticks: u32,
}

impl Startup {
    pub(crate) fn pending() -> Option<Self> {
        let mut args = std::env::args_os().skip(1);
        if args.next()? != "--update-ready" {
            return None;
        }
        let pid = args.next()?.to_str()?.parse().ok()?;
        if pid == 0 || args.next().is_some() {
            return None;
        }
        Some(Self::new(pid, Instant::now()))
    }

    fn new(pid: u32, now: Instant) -> Self {
        Self {
            pid,
            start: now,
            last: now,
            ticks: 0,
        }
    }

    fn responsive(&mut self, now: Instant) -> bool {
        // If a stalled main loop resumes, demand another stable interval.
        if now.duration_since(self.last) > Duration::from_secs(1) {
            self.start = now;
            self.ticks = 0;
        }
        self.last = now;
        self.ticks = self.ticks.saturating_add(1);
        self.ticks >= 5 && now.duration_since(self.start) >= Duration::from_secs(3)
    }

    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        if !self.responsive(now) {
            return false;
        }
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, ready_event(self.pid).as_ptr());
            if !event.is_null() {
                SetEvent(event);
                CloseHandle(event);
            }
        }
        // The installer creates this event before starting Neon. Do not keep
        // trying after the parent has exited and its PID can be reused.
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn early_start_or_stalled_pump_does_not_confirm_update() {
        let start = Instant::now();
        let mut check = Startup::new(1, start);
        for i in 1..30 {
            assert!(!check.responsive(start + Duration::from_millis(i * 100)));
        }
        assert!(!check.responsive(start + Duration::from_secs(6)));
        for i in 1..30 {
            assert!(!check.responsive(start + Duration::from_millis(6000 + i * 100)));
        }
        assert!(check.responsive(start + Duration::from_secs(9)));
    }
    #[test]
    fn installer_event_only_signalled_after_ui_is_responsive() {
        use windows_sys::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::{CreateEventW, WaitForSingleObject},
        };
        let id = std::process::id();
        let start = Instant::now();
        let mut check = Startup::new(id, start);
        unsafe {
            let event = CreateEventW(std::ptr::null(), 1, 0, ready_event(id).as_ptr());
            assert!(!event.is_null());
            for i in 1..6 {
                assert!(!check.tick(start + Duration::from_millis(i * 500)));
            }
            assert_eq!(WaitForSingleObject(event, 0), WAIT_TIMEOUT);
            assert!(check.tick(start + Duration::from_secs(3)));
            assert_eq!(WaitForSingleObject(event, 0), WAIT_OBJECT_0);
            CloseHandle(event);
        }
    }
}
