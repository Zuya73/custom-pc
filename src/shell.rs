use crate::{
    audio::{Levels, BANDS},
    config::{Rect, Settings},
    draw,
    layer::*,
};
use std::{ptr::null_mut, time::Instant};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Threading::*,
    UI::{Accessibility::*, HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

fn spans_workspace(app: Rect, bar: Rect) -> bool {
    app.x <= bar.x + 2 && app.right() >= bar.right() - 2 && app.y <= 2 && app.bottom() >= bar.y - 2
}

fn maximized_at_bar(active: HWND, bar: Rect) -> bool {
    // Keep the full-width taskbar when a menu takes focus above the app.
    unsafe {
        let maximized = |h: HWND| {
            !h.is_null()
                && IsZoomed(h) != 0
                && visible(h)
                && bounds(h).is_some_and(|r| spans_workspace(r, bar))
        };
        maximized(active)
            || [2, 1, 3].into_iter().any(|i| {
                let point = POINT {
                    x: bar.x + i * bar.w / 4,
                    y: bar.y - 8,
                };
                maximized(GetAncestor(WindowFromPoint(point), GA_ROOT))
            })
    }
}

fn layout(bar: Rect, start: Option<Rect>, tray: Option<Rect>, compact: bool) -> Vec<Rect> {
    let h = bar.h - 7;
    if let (true, Some(start), Some(tray)) = (compact, start, tray) {
        let left = start.x - bar.x - 19;
        let right = bar.w - left;
        let notify = tray.x - bar.x - 15;
        if left > 50 && right - left > 200 && notify > right + 18 && tray.right() == bar.right() {
            return vec![
                Rect::new(left, 4, right - left, h),
                Rect::new(notify, 4, bar.w - 8 - notify, h),
            ];
        }
    }
    vec![Rect::new(9, 4, bar.w - 17, h)]
}

struct Region(HRGN);
impl Region {
    unsafe fn shape(boxes: &[Rect]) -> Self {
        let result = Self(CreateRectRgn(0, 0, 0, 0));
        for r in boxes {
            let piece = Self(CreateRoundRectRgn(
                r.x,
                r.y,
                r.right() + 1,
                r.bottom() + 1,
                30,
                30,
            ));
            CombineRgn(result.0, result.0, piece.0, RGN_OR);
        }
        result
    }
    unsafe fn apply(self, h: HWND) -> bool {
        if SetWindowRgn(h, self.0, 1) == 0 {
            return false;
        }
        // Windows owns the HRGN on success.
        std::mem::forget(self);
        true
    }
}
impl Drop for Region {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
struct Shape {
    hwnd: HWND,
    boxes: Vec<Rect>,
    original: Option<Region>,
}
impl Shape {
    fn update(&mut self, h: HWND, bar: Rect, want: &[Rect]) -> bool {
        unsafe {
            if self.hwnd != h {
                self.restore();
            }
            let current = Region::shape(&[]);
            let kind = GetWindowRgn(h, current.0);
            let proposed = Region::shape(want);
            if kind == COMPLEXREGION && EqualRgn(current.0, proposed.0) != 0 {
                return self.hwnd == h;
            }
            let ours = self.hwnd == h && EqualRgn(current.0, Region::shape(&self.boxes).0) != 0;
            let full = Region(CreateRectRgn(0, 0, bar.w, bar.h));
            // Do not replace a region controlled by another taskbar utility.
            if !ours && kind != 0 && EqualRgn(current.0, full.0) == 0 {
                return false;
            }
            if !proposed.apply(h) {
                return false;
            }
            if !ours {
                self.original = (kind != 0).then_some(current)
            }
            self.hwnd = h;
            self.boxes = want.to_vec();
            true
        }
    }
    fn restore(&mut self) {
        unsafe {
            if !self.hwnd.is_null() && self.hwnd == find("Shell_TrayWnd") {
                let current = Region::shape(&[]);
                if GetWindowRgn(self.hwnd, current.0) == COMPLEXREGION
                    && EqualRgn(current.0, Region::shape(&self.boxes).0) != 0
                {
                    if let Some(original) = self.original.take() {
                        original.apply(self.hwnd);
                    } else {
                        SetWindowRgn(self.hwnd, null_mut(), 1);
                    }
                }
            }
            self.original = None;
            self.hwnd = null_mut();
            self.boxes.clear();
        }
    }
}
impl Drop for Shape {
    fn drop(&mut self) {
        self.restore()
    }
}
fn pid(h: HWND) -> u32 {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(h, &mut id);
        id
    }
}
fn is_start(h: HWND) -> bool {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid(h));
        if p.is_null() {
            return false;
        }
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, name.as_mut_ptr(), &mut len);
        CloseHandle(p);
        if ok == 0 {
            return false;
        }
        let path = String::from_utf16_lossy(&name[..len as usize]).to_lowercase();
        path.ends_with("\\startmenuexperiencehost.exe") || path.ends_with("\\searchhost.exe")
    }
}
pub fn desktop(h: HWND) -> bool {
    h == find("Progman")
        || (!h.is_null()
            && !child(h, "SHELLDLL_DefView").is_null()
            && unsafe {
                let mut name = [0u16; 32];
                let n = GetClassNameW(h, name.as_mut_ptr(), 32);
                String::from_utf16_lossy(&name[..n as usize]) == "WorkerW"
            })
}
pub(crate) fn fullscreen(h: HWND) -> bool {
    fullscreen_on(h, screen())
}

// Only the primary dock pauses with the primary screen. Keyboard shortcuts
// are session-wide and must follow the foreground application on any screen.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct Fullscreen {
    pub primary: bool,
    pub focused: bool,
}

fn covers(window: Rect, monitor: Rect) -> bool {
    window.x <= monitor.x
        && window.y <= monitor.y
        && window.right() >= monitor.right()
        && window.bottom() >= monitor.bottom()
}

fn fullscreen_layout(window: Rect, primary: Rect, focused: Rect) -> Fullscreen {
    let primary = covers(window, primary);
    Fullscreen {
        primary,
        focused: primary || covers(window, focused),
    }
}

pub(crate) fn fullscreen_state(h: HWND) -> Fullscreen {
    if h.is_null() || desktop(h) {
        return Fullscreen::default();
    }
    let Some(r) = bounds(h) else {
        return Fullscreen::default();
    };
    let state = fullscreen_layout(r, screen(), monitor_rect(r, true));
    if state.focused && is_start(h) {
        Fullscreen::default()
    } else {
        state
    }
}

#[test]
fn secondary_fullscreen_releases_keys_but_preserves_the_primary_dock() {
    let primary = Rect::new(0, 0, 2560, 1440);
    for secondary in [
        Rect::new(2560, 0, 1920, 1080),
        Rect::new(-1920, -180, 1920, 1080),
    ] {
        assert_eq!(
            fullscreen_layout(secondary, primary, secondary),
            Fullscreen {
                primary: false,
                focused: true
            }
        );
        let maximized = Rect::new(secondary.x, secondary.y, secondary.w, secondary.h - 48);
        assert_eq!(
            fullscreen_layout(maximized, primary, secondary),
            Fullscreen::default()
        );
    }
    assert_eq!(
        fullscreen_layout(primary, primary, primary),
        Fullscreen {
            primary: true,
            focused: true
        }
    );
}

pub fn fullscreen_on(h: HWND, screen: Rect) -> bool {
    !h.is_null() && !desktop(h) && bounds(h).is_some_and(|r| covers(r, screen)) && !is_start(h)
}
fn button(start: Rect) -> Rect {
    Rect::new(start.x + 12, start.y + 13, 23, 23)
}
// Explorer moves its hidden Start anchor in one step even when XAML slides
// the visible button. Keep the system button alone during that transition.
#[derive(Default)]
struct Anchor {
    rect: Option<Rect>,
    changed: Option<Instant>,
}
impl Anchor {
    fn ready(&mut self, r: Option<Rect>, now: Instant, motion: bool) -> bool {
        if self.rect != r {
            self.rect = r;
            self.changed = Some(now);
        }
        r.is_some()
            && (!motion
                || self
                    .changed
                    .is_some_and(|t| now.duration_since(t).as_millis() >= 200))
    }
}
thread_local! {
    static WATCH:std::cell::Cell<(HWND,HWND)>=const{std::cell::Cell::new((null_mut(),null_mut()))};
}
unsafe extern "system" fn moved(
    _: HWINEVENTHOOK,
    _: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    let (anchor, owner) = WATCH.get();
    if !anchor.is_null() && h == anchor && obj == 0 && child == 0 {
        PostMessageW(owner, crate::events::START_MOVED, 0, 0);
    }
}
struct Watch {
    hook: HWINEVENTHOOK,
    thread: u32,
}
impl Watch {
    fn bind(&mut self, start: HWND, owner: HWND) {
        WATCH.set((start, owner));
        let thread = if start.is_null() {
            0
        } else {
            unsafe { GetWindowThreadProcessId(start, null_mut()) }
        };
        if thread == self.thread {
            return;
        }
        self.clear();
        self.thread = thread;
        if thread != 0 {
            unsafe {
                self.hook = SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    null_mut(),
                    Some(moved),
                    0,
                    thread,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
            }
        }
    }
    fn clear(&mut self) {
        if !self.hook.is_null() {
            unsafe {
                UnhookWinEvent(self.hook);
            }
            self.hook = null_mut();
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        WATCH.set((null_mut(), null_mut()));
        self.clear();
    }
}
pub struct Shell {
    watch: Watch,
    anchor: Anchor,
    fast_until: Instant,
    shape: Shape,
    frame: Layer,
    logo: Layer,
    tray: Layer,
    start: Layer,
    bars: Layer,
    gpu: crate::gpu::Spectrum,
    spectrum: Option<tiny_skia::Pixmap>,
    last_active: HWND,
    menu: HWND,
    since: Instant,
    overflow_since: Option<Instant>,
    drawn: Vec<Rect>,
    span: Option<Rect>,
    spectrum_coverage: crate::efficiency::Occlusion,
    levels: Levels,
    previous: Instant,
}
impl Shell {
    pub fn new() -> Self {
        Self {
            watch: Watch {
                hook: null_mut(),
                thread: 0,
            },
            anchor: Anchor::default(),
            fast_until: Instant::now(),
            shape: Shape {
                hwnd: null_mut(),
                boxes: vec![],
                original: None,
            },
            frame: Layer::new("Neon · Панель", false),
            logo: Layer::new("Neon · Пуск", false),
            tray: Layer::new("Neon · Трей", false),
            start: Layer::new("Neon · Меню", false),
            bars: Layer::new("Neon · Спектр", false),
            gpu: Default::default(),
            spectrum: None,
            last_active: null_mut(),
            menu: null_mut(),
            since: Instant::now(),
            overflow_since: None,
            drawn: vec![],
            span: None,
            spectrum_coverage: Default::default(),
            levels: [0.; BANDS],
            previous: Instant::now(),
        }
    }
    fn menu_light(&mut self, active: HWND, enabled: bool) {
        if self.last_active != active {
            self.last_active = active;
            if !active.is_null() && is_start(active) {
                self.menu = active;
                self.since = Instant::now()
            }
        }
        if let Some(r) = bounds(self.menu).filter(|r| {
            enabled
                && visible(self.menu)
                && r.w >= 500
                && r.w <= 1600
                && r.h >= 320
                && (r.bottom() - area().bottom()).abs() <= 6
        }) {
            if self.since.elapsed().as_millis() >= 110 {
                self.start.reveal_above(self.menu, r, || {
                    draw::frame(r.w, r.h, &[Rect::new(11, 11, r.w - 22, r.h - 22)], 10.)
                });
            }
        } else {
            self.start.hide();
            if !visible(self.menu) {
                self.menu = null_mut()
            }
        }
    }
    pub fn clean(&mut self, span: Option<Rect>) {
        self.shape.restore();
        self.watch.bind(null_mut(), self.logo.hwnd);
        self.anchor = Anchor::default();
        self.overflow_since = None;
        self.logo.hide();
        self.frame.hide();
        self.tray.hide();
        self.start.hide();
        self.menu = null_mut();
        self.last_active = null_mut();
        self.span = span;
    }
    pub fn tracking(&self) -> bool {
        Instant::now() < self.fast_until
    }
    pub fn tick(&mut self, cfg: &Settings) {
        unsafe {
            let active = GetForegroundWindow();
            let bar = find("Shell_TrayWnd");
            self.span = None;
            if active != self.last_active {
                self.fast_until = Instant::now() + std::time::Duration::from_millis(450);
            }
            self.menu_light(active, cfg.start);
            let Some(r) = bounds(bar).filter(|r| {
                visible(bar)
                    && r.x == 0
                    && r.w == screen().w
                    && r.bottom() == screen().h
                    && r.h == 48
                    && GetDpiForWindow(bar) == 96
            }) else {
                self.shape.restore();
                // Do not retain the old Start anchor while Explorer is rebuilding its windows.
                self.watch.bind(null_mut(), self.logo.hwnd);
                self.anchor = Anchor::default();
                self.overflow_since = None;
                self.frame.hide();
                self.logo.hide();
                self.tray.hide();
                return;
            };
            if active != self.menu && fullscreen(active) {
                self.overflow_since = None;
                self.frame.hide();
                self.logo.hide();
                self.tray.hide();
                self.start.hide();
                return;
            }
            let handle = child(bar, "Start");
            self.watch.bind(handle, self.logo.hwnd);
            let start = bounds(handle);
            if start != self.anchor.rect {
                self.fast_until = Instant::now() + std::time::Duration::from_millis(350);
            }
            let ready = self.anchor.ready(
                start,
                Instant::now(),
                self.tracking() && crate::motion::animations_enabled(),
            );
            if !ready {
                self.logo.hide();
            }
            let notify = bounds(child(bar, "TrayNotifyWnd"));
            let boxes = layout(r, start, notify, cfg.islands);
            let span = if cfg.dock {
                boxes[0]
            } else {
                layout(r, start, notify, true)[0]
            };
            self.span = Some(Rect::new(span.x, r.y - 55, span.w, 54));
            if cfg.dock && !maximized_at_bar(active, r) && self.shape.update(bar, r, &boxes) {
                if self.drawn != boxes {
                    let outlines: Vec<_> = boxes
                        .iter()
                        .map(|b| Rect::new(b.x - 1, b.y - 1, b.w + 2, b.h + 2))
                        .collect();
                    if self
                        .frame
                        .upload(r, &draw::frame(r.w, r.h, &outlines, 16.), 244)
                    {
                        self.drawn = boxes;
                    }
                }
                self.frame.place(r, HWND_BOTTOM);
            } else {
                self.shape.restore();
                self.frame.hide();
            }
            if let Some(s) = start.filter(|s| {
                cfg.logo
                    && ready
                    && (40..=50).contains(&s.w)
                    && s.y == r.y
                    && s.x >= r.x
                    && s.right() <= r.right()
            }) {
                // Explorer raises the taskbar when Start opens or focus changes.
                // Its rectangle may stay unchanged even when the logo is now behind it.
                self.logo.reveal_above(bar, button(s), draw::logo)
            } else {
                self.logo.hide()
            }
            let tray = find("TopLevelWindowForOverflowXamlIsland");
            if let Some(b) = bounds(tray).filter(|b| {
                cfg.overflow
                    && visible(tray)
                    && pid(bar) == pid(tray)
                    && (55..950).contains(&b.w)
                    && (55..1300).contains(&b.h)
            }) {
                if self
                    .overflow_since
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    .as_millis()
                    >= 80
                {
                    self.tray.reveal_above(tray, b, || {
                        draw::frame(b.w, b.h, &[Rect::new(12, 12, b.w - 24, b.h - 24)], 9.)
                    });
                }
            } else {
                self.overflow_since = None;
                self.tray.hide()
            }
        }
    }
    pub fn animate(&mut self, target: &Levels, cfg: &Settings, phase: f32) -> bool {
        let fading = self.start.fade() | self.tray.fade() | self.logo.fade();
        let dt = self.previous.elapsed().as_secs_f32().min(0.085);
        self.previous = Instant::now();
        let Some(r) = self.span.filter(|r| cfg.audio && r.w > 320) else {
            self.gpu.hide();
            self.bars.hide();
            self.levels.fill(0.);
            return fading;
        };
        let r = if cfg.eq_position == 0 {
            r
        } else {
            eq_bounds(r, crate::layer::work_for(r), cfg)
        };
        let mut peak = 0f32;
        let attack = 1. - (-dt / 0.041).exp();
        let release = 1. - (-dt * 1000. / cfg.spectrum_decay.clamp(60, 300) as f32).exp();
        for (v, x) in self.levels.iter_mut().zip(target) {
            *v += (*x - *v) * if *x > *v { attack } else { release };
            peak = peak.max(*v);
        }
        if peak < 0.019 {
            self.gpu.hide();
            self.bars.hide();
            return fading;
        }
        if cfg.spectrum_opacity == 0 || (cfg.pause_covered && self.spectrum_coverage.hidden(r)) {
            self.gpu.hide();
            self.bars.hide();
            return fading;
        }
        let alpha = ((peak * 1600.).min(255.) * cfg.spectrum_opacity.min(100) as f32 / 100.) as u8;
        if self.gpu.render(r, &self.levels, cfg, phase, alpha) {
            self.bars.hide();
            return true;
        }
        if self
            .spectrum
            .as_ref()
            .is_none_or(|b| b.width() != r.w as u32)
        {
            self.spectrum = tiny_skia::Pixmap::new(r.w as u32, 54);
        }
        let Some(frame) = &mut self.spectrum else {
            self.gpu.hide();
            self.bars.hide();
            return fading;
        };
        crate::visualizer::paint(frame, &self.levels, cfg, phase);
        self.bars.upload(
            r,
            frame,
            ((peak * 1600.).min(255.) * cfg.spectrum_opacity.min(100) as f32 / 100.) as u8,
        );
        self.bars.place(r, HWND_BOTTOM);
        true
    }
}
fn eq_bounds(span: Rect, work: Rect, c: &Settings) -> Rect {
    if c.eq_position == 0 || work.w < 320 || work.h < 54 {
        return span;
    }
    let w = (work.w * c.eq_span.clamp(20, 100) as i32 / 100).max(320);
    let pos = match c.eq_position {
        1 => 100,
        2 => 0,
        _ => c.eq_y.min(100) as i32,
    };
    Rect::new(
        work.x + (work.w - w) / 2,
        work.y + (work.h - 54) * pos / 100,
        w,
        54,
    )
}
#[test]
fn movable_spectrum_keeps_monitor_offset() {
    let a = Rect::new(-1600, 12, 1600, 900);
    let r = Rect::new(-1300, 850, 1000, 54);
    let mut s = Settings::new(a);
    assert_eq!(eq_bounds(r, a, &s), r);
    s.eq_position = 3;
    s.eq_y = 50;
    s.eq_span = 80;
    assert_eq!(eq_bounds(r, a, &s), Rect::new(-1440, 435, 1280, 54));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maximized_bounds_allow_invisible_resize_margins() {
        let bar = Rect::new(0, 1392, 2560, 48);
        assert!(spans_workspace(Rect::new(0, 0, 2560, 1392), bar));
        assert!(spans_workspace(Rect::new(-8, -8, 2576, 1408), bar));
        assert!(!spans_workspace(Rect::new(0, 0, 1280, 1392), bar));
        assert!(!spans_workspace(Rect::new(2560, 0, 2560, 1392), bar));
    }
    #[test]
    fn suppress_duplicate_while_explorer_recenters() {
        let mut a = Anchor::default();
        let t = Instant::now();
        let at = |ms| t + std::time::Duration::from_millis(ms);
        let old = Some(Rect::new(815, 1392, 45, 48));
        let new = Some(Rect::new(793, 1392, 45, 48));
        assert!(!a.ready(old, t, true));
        assert!(a.ready(old, at(210), true));
        assert!(!a.ready(new, at(230), true));
        assert!(!a.ready(new, at(350), true));
        assert!(!a.ready(old, at(370), true));
        assert!(!a.ready(old, at(480), true));
        assert!(a.ready(old, at(575), true));
        assert!(a.ready(new, at(580), false));
        assert!(!a.ready(None, at(590), false));
    }
    #[test]
    fn follows_start_after_login() {
        let bar = Rect::new(0, 1392, 2560, 48);
        let tray = Some(Rect::new(2310, 1392, 250, 48));
        for x in [815, 793, 771, 793] {
            let start = Rect::new(x, 1392, 45, 48);
            assert_eq!(button(start), Rect::new(x + 12, 1405, 23, 23));
            let shape = layout(bar, Some(start), tray, true);
            assert_eq!(shape.len(), 2);
            assert_eq!(shape[0].x, x - 19);
        }
    }
    #[test]
    fn fallback() {
        assert_eq!(layout(Rect::new(0, 0, 1280, 48), None, None, true).len(), 1);
    }
}
