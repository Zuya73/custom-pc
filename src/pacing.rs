//! Private timer. Waits are interruptible by Windows messages and never
//! modify system-wide timer resolution.
use std::{
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};
pub fn period(fps: u32) -> Duration {
    Duration::from_secs_f64(1. / fps.clamp(30, 165) as f64)
}
// Correct ordinary timer jitter, but never squeeze two frames together
// to catch up with an old deadline after a long message or a stall.
fn next_frame(previous: Instant, start: Instant, now: Instant, frame: Duration) -> Instant {
    (previous + frame)
        .max(start + frame - frame / 8)
        .max(now + Duration::from_micros(250))
}
#[test]
fn no_catchup_burst() {
    let t = Instant::now();
    for fps in [30, 60, 120, 165] {
        let p = period(fps);
        let slight = t + p / 16;
        assert_eq!(next_frame(t, slight, slight, p), t + p);
        for delay in [p - p / 16, p * 6] {
            let start = t + delay;
            let deadline = next_frame(t, start, start + p / 4, p);
            assert!(deadline >= start + p - p / 8 && deadline <= start + p);
            assert!(next_frame(t, start, start + p * 2, p) > start + p * 2);
        }
    }
}
pub struct Clock {
    timer: HANDLE,
    deadline: Instant,
    earliest: Instant,
    animating: bool,
}
impl Clock {
    pub fn new() -> Self {
        let timer = unsafe {
            CreateWaitableTimerExW(
                null(),
                null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };
        let now = Instant::now();
        Self {
            timer,
            deadline: now,
            earliest: now,
            animating: false,
        }
    }
    pub fn input(&mut self) {
        if !self.animating {
            self.deadline = self.deadline.min(self.earliest);
        }
    }
    pub fn due(&self) -> bool {
        Instant::now() >= self.deadline
    }
    pub fn advance(&mut self, start: Instant, frame: Duration, idle: Option<Duration>) {
        let now = Instant::now();
        self.earliest = start + frame;
        self.deadline = if let Some(delay) = idle {
            now + delay
        } else if self.animating {
            next_frame(self.deadline, start, now, frame)
        } else {
            self.earliest.max(now + Duration::from_micros(250))
        };
        self.animating = idle.is_none();
    }
    pub fn wait(&self) {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        let ms = remaining.as_millis() as u32 + 1;
        unsafe {
            if !self.timer.is_null() && remaining < Duration::from_millis(40) {
                let due = -((remaining.as_nanos() / 100).max(1) as i64);
                if SetWaitableTimer(self.timer, &due, 0, None, null(), 0) != 0
                    && MsgWaitForMultipleObjectsEx(
                        1,
                        &self.timer,
                        ms + 5,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    ) != WAIT_FAILED
                {
                    return;
                }
            }
            MsgWaitForMultipleObjectsEx(0, null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        if !self.timer.is_null() {
            unsafe {
                CloseHandle(self.timer);
            }
        }
    }
}
#[test]
fn frame_intervals() {
    assert_eq!(period(60).as_nanos(), 16666667);
    assert_eq!(period(165).as_nanos(), 6060606);
    let mut c = Clock::new();
    c.advance(Instant::now(), period(165), Some(Duration::from_millis(45)));
    let idle = c.deadline;
    c.input();
    assert!(c.deadline < idle);
}
#[test]
#[ignore = "measure legacy and high-resolution deadlines on the current Windows host"]
fn frame_timing() {
    const COUNT: usize = 60;
    let mut times = vec![];
    let mut prev = Instant::now();
    unsafe {
        let id = SetTimer(std::ptr::null_mut(), 0, 1000 / 60, None);
        assert_ne!(id, 0);
        for _ in 0..COUNT {
            let mut msg: MSG = std::mem::zeroed();
            assert!(GetMessageW(&mut msg, std::ptr::null_mut(), WM_TIMER, WM_TIMER) > 0);
            let now = Instant::now();
            times.push((now - prev).as_secs_f64() * 1000.);
            prev = now;
        }
        KillTimer(std::ptr::null_mut(), id);
    }
    let stats = |name: &str, times: &mut Vec<f64>| {
        times.sort_by(f64::total_cmp);
        println!(
            "{name}: {:.2} ms avg, {:.2} ms p95",
            times.iter().sum::<f64>() / COUNT as f64,
            times[COUNT * 95 / 100]
        );
    };
    stats("WM_TIMER 60", &mut times);
    for fps in [60, 165] {
        times.clear();
        let mut c = Clock::new();
        prev = Instant::now();
        for _ in 0..COUNT {
            c.advance(prev, period(fps), None);
            while !c.due() {
                c.wait();
                unsafe {
                    let mut msg: MSG = std::mem::zeroed();
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&msg);
                    }
                }
            }
            let now = Instant::now();
            times.push((now - prev).as_secs_f64() * 1000.);
            prev = now;
        }
        stats(&format!("timer {fps}"), &mut times);
    }
}

// Refresh the primary display rate only on startup and WM_DISPLAYCHANGE.
// Respect a lower frame budget even on high-refresh screens.
pub fn desktop_hz() -> u32 {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) != 0
            && (24..=1000).contains(&mode.dmDisplayFrequency)
        {
            mode.dmDisplayFrequency
        } else {
            165
        }
    }
}
pub fn frame_period(limit: u32, hz: u32, sync: bool) -> Duration {
    if sync {
        Duration::from_secs_f64(1. / limit.clamp(30, 165).min(hz.clamp(24, 1000)) as f64)
    } else {
        period(limit)
    }
}
#[test]
fn refresh_rate_budget() {
    assert_eq!(frame_period(165, 60, true), period(60));
    assert_eq!(frame_period(90, 144, true), period(90));
    assert_eq!(frame_period(165, 60, false), period(165));
    println!("Display {} Hz", desktop_hz());
}
