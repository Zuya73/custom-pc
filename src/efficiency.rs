//! Conservative visibility checks for non-activating desktop layers. No window
//! hooks and no capture of document pixels. A partial overlap is never a pause.
use crate::{
    config::{Rect, Settings},
    layer::{self, Layer},
};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

fn contains(outer: Rect, r: Rect) -> bool {
    outer.x <= r.x && outer.y <= r.y && outer.bottom() >= r.bottom() && outer.right() >= r.right()
}
pub(crate) fn covered(h: HWND) -> bool {
    if !layer::visible(h) {
        return false;
    }
    let Some(r) = layer::bounds(h) else {
        return false;
    };
    covered_area(r, h)
}
fn covered_area(r: Rect, h: HWND) -> bool {
    if r.w < 20 || r.h < 20 {
        return false;
    }
    unsafe {
        let at = |x, y| GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
        let top = at(r.x + r.w / 2, r.y + r.h / 2);
        if top == h
            || !layer::visible(top)
            || crate::palette::desktop_host(top)
            || GetWindowLongW(top, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED | WS_EX_TRANSPARENT) != 0
            || !layer::bounds(top).is_some_and(|outer| contains(outer, r))
        {
            return false;
        }
        [r.x + 9, r.right() - 10].into_iter().all(|x| {
            [r.y + 9, r.bottom() - 10]
                .into_iter()
                .all(|y| at(x, y) == top)
        })
    }
}
thread_local! {
    static BRIGHT:Cell<[bool;19]>=const{Cell::new([false;19])};
    static FORCE:Cell<bool>=const{Cell::new(false)};
}
pub(crate) fn minimum(i: usize) -> u8 {
    if BRIGHT.get()[i] {
        238
    } else {
        0
    }
}
pub(crate) fn boost() -> bool {
    FORCE.get()
}
pub(crate) fn with_contrast<T>(i: usize, render: impl FnOnce() -> T) -> T {
    let old = FORCE.replace(BRIGHT.get()[i]);
    let result = render();
    FORCE.set(old);
    result
}
fn bright_area(r: Rect, was: bool) -> bool {
    let mut total = 0u32;
    let mut count = 0;
    unsafe {
        // Only sample visible wallpaper near the outside edges, never icons,
        // other windows or the translucent widget itself.
        let dc = GetDC(std::ptr::null_mut());
        if dc.is_null() {
            return was;
        }
        for (x, y) in [
            (r.x - 9, r.y + r.h / 2),
            (r.right() + 9, r.y + r.h / 2),
            (r.x + r.w / 2, r.y - 10),
            (r.x + r.w / 2, r.bottom() + 10),
        ] {
            let h = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
            if !crate::palette::desktop_host(h) {
                continue;
            }
            let pixel = GetPixel(dc, x, y);
            if pixel == u32::MAX {
                continue;
            }
            let [red, g, b, _] = pixel.to_le_bytes();
            total += (54 * red as u32 + 183 * g as u32 + 19 * b as u32) / 256;
            count += 1;
        }
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    total
        .checked_div(count)
        .map_or(was, |level| level > if was { 92 } else { 125 })
}

// The spectrum lives at desktop level, so we can sample its bounds even
// while its own HWND is hidden. Recheck on focus and placement changes.
#[derive(Default)]
pub(crate) struct Occlusion {
    last: Option<(Rect, HWND, Instant, bool)>,
}
impl Occlusion {
    pub fn hidden(&mut self, r: Rect) -> bool {
        let front = unsafe { GetForegroundWindow() };
        self.check(r, front, Instant::now(), || {
            covered_area(r, std::ptr::null_mut())
        })
    }
    fn check(&mut self, r: Rect, front: HWND, now: Instant, probe: impl FnOnce() -> bool) -> bool {
        if let Some((area, window, at, hidden)) = self.last {
            if area == r && front == window && now < at {
                return hidden;
            }
        }
        let hidden = probe();
        self.last = Some((
            r,
            front,
            now + Duration::from_millis(if hidden { 90 } else { 180 }),
            hidden,
        ));
        hidden
    }
}
#[test]
fn spectrum_resumes_after_focus_geometry_or_timeout() {
    let r = Rect::new(-1920, 970, 1920, 54);
    let mut c = Occlusion::default();
    let now = Instant::now();
    let first = std::ptr::null_mut();
    let next = std::ptr::dangling_mut();
    assert!(c.check(r, first, now, || true));
    assert!(c.check(r, first, now, || panic!("duplicate probe")));
    assert!(!c.check(r, next, now, || false));
    assert!(c.check(r, first, now, || true));
    assert!(!c.check(r, first, now + Duration::from_millis(100), || false));
    assert!(c.check(
        Rect { y: 60, ..r },
        first,
        now + Duration::from_millis(101),
        || true
    ));
}

#[derive(Default)]
pub(crate) struct Schedule {
    pub covered: [bool; 4],
    probe: Option<Instant>,
    brightness: Option<Instant>,
    next: [Option<Instant>; 4],
    dirty: [bool; 4],
}
impl Schedule {
    pub fn invalidate(&mut self) {
        self.probe = None;
        self.covered.fill(false);
        self.brightness = None;
        self.next.fill(None);
        self.dirty.fill(false);
    }
    pub fn check(&mut self, cfg: &Settings, widgets: &[Layer; 4]) -> bool {
        let now = Instant::now();
        if self.probe.is_some_and(|p| p > now) {
            return false;
        }
        self.probe = Some(now + Duration::from_millis(220));
        for (i, w) in widgets.iter().enumerate() {
            let hidden = cfg.pause_covered && !cfg.hidden[i] && covered(w.hwnd);
            if !hidden && self.covered[i] {
                self.dirty[i] = true;
                self.next[i] = None;
            }
            self.covered[i] = hidden;
        }
        if self.brightness.is_some_and(|p| p > now) {
            return false;
        }
        self.brightness = Some(now + Duration::from_secs(3));
        let old = BRIGHT.get();
        let bright = if cfg.adaptive_contrast {
            std::array::from_fn(|i| {
                if i < 4 {
                    !cfg.hidden[i] && bright_area(cfg.panels[i], old[i])
                } else {
                    cfg.extra[i - 4] && cfg.extra_pos[i - 4].is_some_and(|r| bright_area(r, old[i]))
                }
            })
        } else {
            [false; 19]
        };
        BRIGHT.set(bright);
        old != bright
    }
    pub fn mark(&mut self, i: usize) {
        self.dirty[i] = true
    }
    pub fn ready(&mut self, cfg: &Settings, i: usize) -> bool {
        if !self.dirty[i] || self.covered[i] {
            return false;
        }
        let now = Instant::now();
        if self.next[i].is_some_and(|n| n > now) {
            return false;
        }
        self.dirty[i] = false;
        self.next[i] = Some(now + Duration::from_secs(cfg.widget_interval[i] as u64));
        true
    }
}
#[test]
fn burst_coalescing_and_uncover() {
    let mut cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
    cfg.widget_interval[2] = 15;
    let mut timer = Schedule::default();
    timer.mark(2);
    timer.covered[2] = true;
    assert!(!timer.ready(&cfg, 2));
    timer.covered[2] = false;
    assert!(timer.ready(&cfg, 2));
    timer.mark(2);
    assert!(!timer.ready(&cfg, 2));
    timer.mark(3);
    assert!(timer.ready(&cfg, 3));
    timer.covered[2] = true;
    timer.invalidate();
    timer.mark(2);
    assert!(timer.ready(&cfg, 2));
    assert!(!contains(
        Rect::new(8, 0, 100, 100),
        Rect::new(1, 0, 90, 90)
    ));
    assert!(contains(
        Rect::new(-200, 0, 300, 100),
        Rect::new(-99, 0, 90, 90)
    ));
}
