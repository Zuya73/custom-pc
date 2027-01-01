//! Optional Alt+Tab palette. Window titles and icons live only for one gesture.
use crate::{
    config::Rect,
    draw::{self, Fonts, LILAC, PALE, PINK, WHITE},
    layer::{self, Layer},
};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
struct Entry {
    window: HWND,
    title: String,
    pid: u32,
    icon: Option<Pixmap>,
    requested: bool,
    finished: bool,
}
fn cloaked(h: HWND) -> bool {
    let mut cloak = 0u32;
    unsafe {
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4);
    }
    cloak != 0
}
// A window moved to a different virtual desktop can remain WS_VISIBLE.
fn selectable(h: HWND, pid: u32) -> bool {
    same_window(h, pid) && !cloaked(h)
}
unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
    if IsWindowVisible(h) == 0 || h == GetShellWindow() {
        return 1;
    }
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    if ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
        || (ex & WS_EX_APPWINDOW == 0 && !GetWindow(h, GW_OWNER).is_null())
    {
        return 1;
    }
    if cloaked(h) {
        return 1;
    }
    let mut title = [0u16; 256];
    let n = GetWindowTextW(h, title.as_mut_ptr(), title.len() as i32);
    if n > 0 {
        let entries = &mut *(data as *mut Vec<Entry>);
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        entries.push(Entry {
            pid,
            icon: None,
            requested: false,
            finished: false,
            window: h,
            title: String::from_utf16_lossy(&title[..n as usize]),
        });
    }
    1
}
fn advance(index: usize, count: usize, back: bool) -> usize {
    if count < 2 {
        return 0;
    }
    if back {
        (index + count - 1) % count
    } else {
        (index + 1) % count
    }
}
// The snapshot is stable so late icon replies still index the same entries.
// Bypass stale HWNDs if an application disappears during the gesture.
fn next_live(
    mut index: usize,
    count: usize,
    back: bool,
    valid: impl Fn(usize) -> bool,
) -> Option<usize> {
    for _ in 0..count {
        index = advance(index, count, back);
        if valid(index) {
            return Some(index);
        }
    }
    None
}
// WM_GETICON is a synchronous cross-process call. One slow window must not
// block keyboard navigation. The reply channel lives for one gesture only.
type Icons = std::sync::mpsc::Receiver<(usize, Option<Pixmap>)>;
type Requests = std::sync::mpsc::Sender<(usize, usize, u32)>;
fn icon_worker() -> Option<(Requests, Icons)> {
    let (request, rx) = std::sync::mpsc::channel::<(usize, usize, u32)>();
    let (tx, results) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("Neon window icons".into())
        .spawn(move || {
            while let Ok((i, h, pid)) = rx.recv() {
                let hwnd = h as HWND;
                let icon = if same_window(hwnd, pid) {
                    crate::dock_apps::window_icon(hwnd)
                } else {
                    None
                };
                if tx.send((i, icon)).is_err() {
                    break;
                }
            }
        })
        .ok()?;
    Some((request, results))
}
fn same_window(h: HWND, pid: u32) -> bool {
    let mut current = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut current);
    }
    current != 0 && current == pid && unsafe { IsWindowVisible(h) != 0 }
}
fn first_choice(front: Option<usize>, count: usize, back: bool) -> usize {
    front.map_or_else(
        || if back { count.saturating_sub(1) } else { 0 },
        |i| advance(i, count, back),
    )
}
// Owned dialogs usually have no row. Treat the owner's row as current in
// that case, but prefer an explicitly listed WS_EX_APPWINDOW popup.
fn front_row(rows: &[Entry], front: HWND, root: HWND) -> Option<usize> {
    rows.iter()
        .position(|row| row.window == front)
        .or_else(|| rows.iter().position(|row| row.window == root))
}
struct Slide {
    from: f32,
    to: f32,
    start: Instant,
}
impl Slide {
    fn at(&self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() / 0.088).min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
}
pub struct Switcher {
    live: crate::dock::preview::Preview,
    waiting: bool,
    view: Option<Layer>,
    rows: Vec<Entry>,
    selected: usize,
    icons: Option<(Requests, Icons)>,
    background: Option<Pixmap>,
    viewport: Option<(Rect, usize, usize)>,
    slide: Option<Slide>,
    opening: Option<Instant>,
    last: Instant,
}
impl Switcher {
    pub fn new() -> Self {
        Self {
            live: crate::dock::preview::Preview::new(),
            waiting: false,
            view: None,
            rows: Vec::new(),
            selected: 0,
            icons: None,
            background: None,
            viewport: None,
            slide: None,
            opening: None,
            last: Instant::now(),
        }
    }
    pub fn cancel(&mut self) {
        if let Some(view) = &mut self.view {
            view.hide();
        }
        self.live.hide();
        self.waiting = false;
        self.rows.clear();
        self.icons = None;
        self.viewport = None;
        self.slide = None;
        self.opening = None;
        self.background = None;
    }
    pub fn tick(&mut self, f: &Fonts) -> bool {
        if !self.rows.is_empty()
            && (self.last.elapsed() > Duration::from_secs(30)
                || (self.last.elapsed() > Duration::from_millis(300)
                    && unsafe { GetAsyncKeyState(VK_MENU as i32) >= 0 }))
        {
            self.cancel();
        }
        if self.rows.is_empty() {
            return false;
        }
        if self.waiting && self.last.elapsed() >= Duration::from_millis(72) {
            self.waiting = false;
            if let Some((r, _, _)) = self.viewport {
                let area = layer::work_for(r);
                let free = area.right() - r.right() - 24;
                let scale = (free * 48 / 276).clamp(0, 74);
                let row = &self.rows[self.selected];
                if scale >= 36
                    && selectable(row.window, row.pid)
                    && self.live.show(
                        row.window,
                        r.right() + 12 + 276 * scale / 96,
                        r.y + r.h / 2 + 160 * scale / 96,
                        scale,
                    )
                {
                    self.live.passive();
                }
            }
        }
        if !self.live.source().is_null()
            && !same_window(self.live.source(), self.rows[self.selected].pid)
        {
            self.live.hide();
        }
        let preview = self.live.animate();
        let dirty = self.collect_icons();
        if dirty || self.slide.is_some() {
            self.paint(f, false);
        } else if let (Some((rect, _, _)), Some(_)) = (self.viewport, self.opening) {
            let alpha = self.alpha();
            if let Some(view) = &mut self.view {
                view.present(rect, alpha);
            }
        }
        self.waiting
            || preview
            || self.opening.is_some()
            || self.slide.is_some()
            || self.rows.iter().any(|e| e.requested)
    }
    fn alpha(&mut self) -> u8 {
        let Some(start) = self.opening else {
            return 255;
        };
        let u = (start.elapsed().as_secs_f32() / 0.095).min(1.);
        let alpha = (255. - 163. * (1. - u).powi(3)).round() as u8;
        if alpha == 255 {
            self.opening = None;
        }
        alpha
    }
    fn collect_icons(&mut self) -> bool {
        let mut dirty = false;
        if let Some((_, rx)) = &self.icons {
            loop {
                let (i, icon) = match rx.try_recv() {
                    Ok(reply) => reply,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        // An unavailable icon worker must not keep the animation loop hot.
                        self.icons = None;
                        for row in &mut self.rows {
                            row.requested = false;
                        }
                        break;
                    }
                };
                let r = &mut self.rows[i];
                r.requested = false;
                r.finished = true;
                dirty |= icon.is_some();
                r.icon = icon;
            }
        }
        dirty
    }
    pub fn input(&mut self, cmd: usize, f: &Fonts) {
        if cmd != 1 && cmd != 2 {
            let chosen = self
                .rows
                .get(self.selected)
                .map(|row| (row.window, row.pid));
            self.cancel();
            if let (3, Some((h, pid))) = (cmd, chosen) {
                if selectable(h, pid) {
                    // The owner may be disabled while a modal dialog is open.
                    crate::dock_apps::focus(h);
                }
            }
            return;
        }
        self.last = Instant::now();
        let first = self.rows.is_empty();
        if first {
            unsafe {
                EnumWindows(Some(collect), (&mut self.rows as *mut Vec<Entry>) as isize);
                let front = GetForegroundWindow();
                if self.rows.is_empty() {
                    return;
                }
                let position = front_row(&self.rows, front, GetAncestor(front, GA_ROOTOWNER));
                if let Some(i) = position {
                    self.rows[..=i].rotate_right(1);
                }
                self.selected = first_choice(position.map(|_| 0), self.rows.len(), cmd == 2);
            }
            self.icons = icon_worker();
        } else {
            let Some(next) = next_live(self.selected, self.rows.len(), cmd == 2, |i| {
                selectable(self.rows[i].window, self.rows[i].pid)
            }) else {
                self.cancel();
                return;
            };
            // Repeated Tab with one surviving window should not flash its thumbnail.
            if self.selected == next {
                return;
            }
            self.selected = next;
        }
        let _ = self.collect_icons();
        let p = layer::cursor();
        let work = layer::work_for(Rect::new(p.x, p.y, 1, 1));
        let count = self
            .rows
            .len()
            .min(((work.h - 114) / 54).clamp(1, 7) as usize);
        let start = self
            .selected
            .saturating_sub(count / 2)
            .min(self.rows.len() - count);
        let width = (work.w - 32).clamp(275, 588);
        let height = 96 + 54 * count as i32;
        let rect = Rect::new(
            work.x + (work.w - width) / 2,
            work.y + (work.h - height) / 2,
            width,
            height,
        )
        .fit(work);
        if let Some((tx, _)) = &self.icons {
            for (i, r) in self.rows.iter_mut().enumerate().skip(start).take(count) {
                if !r.requested && !r.finished {
                    r.requested = tx.send((i, r.window as usize, r.pid)).is_ok();
                }
            }
        }
        let to = 80. + (self.selected - start) as f32 * 54.;
        let from = self.slide.as_ref().map_or_else(
            || {
                self.viewport
                    .map_or(to, |(_, _, previous)| 80. + previous as f32 * 54.)
            },
            Slide::at,
        );
        self.slide = (crate::motion::animations_enabled()
            && (to - from).abs() > 0.05
            && (to - from).abs() <= 108.)
            .then(|| Slide {
                from,
                to,
                start: Instant::now(),
            });
        self.live.hide();
        self.waiting = true;
        self.viewport = Some((rect, start, self.selected - start));
        self.paint(f, first);
    }
    fn paint(&mut self, f: &Fonts, first: bool) {
        let Some((rect, start, index)) = self.viewport else {
            return;
        };
        let width = rect.w;
        let height = rect.h;
        let count = ((height - 96) / 54) as usize;
        let w = width as f32;
        let t = Transform::identity();
        let mut b = if let Some(bg) = self
            .background
            .as_ref()
            .filter(|img| img.width() == width as u32 && img.height() == height as u32)
        {
            bg.clone()
        } else {
            let mut b = Pixmap::new(width as u32, height as u32).unwrap();
            let bg = draw::round(2., 2., w - 4., height as f32 - 4., 22.);
            draw::fill(
                &mut b,
                &bg,
                &draw::gradient(
                    0.,
                    0.,
                    w,
                    height as f32,
                    &[[45, 27, 64, 252], [17, 13, 31, 255]],
                ),
                t,
            );
            draw::line(&mut b, &bg, &draw::edge(w, height as f32), 1.5, t);
            draw::text(
                &mut b,
                &f.semibold,
                "Открытые окна",
                (95., 29.),
                17.,
                0.,
                WHITE,
            );
            self.background = Some(b.clone());
            b
        };
        draw::text(
            &mut b,
            &f.semibold,
            &format!("{} / {}", self.selected + 1, self.rows.len()),
            (w - 56., 29.),
            14.,
            0.,
            LILAC,
        );
        let target = 80. + index as f32 * 54.;
        let y = self.slide.as_ref().map_or(target, Slide::at);
        if (y - target).abs() < 0.05 {
            self.slide = None;
        }
        {
            let plate = draw::round(16., y - 25., w - 32., 50., 13.);
            draw::fill(
                &mut b,
                &plate,
                &draw::gradient(16., 0., w, 0., &[[115, 77, 168, 158], [168, 74, 156, 78]]),
                t,
            );
            draw::fill(
                &mut b,
                &draw::round(17., y - 12., 3., 24., 1.5),
                &draw::solid(PINK),
                t,
            );
        }
        for (i, row) in self.rows.iter().skip(start).take(count).enumerate() {
            let y = 80 + i as i32 * 54;
            let on = start + i == self.selected;
            if let Some(pic) = &row.icon {
                b.draw_pixmap(
                    0,
                    0,
                    pic.as_ref(),
                    &PixmapPaint::default(),
                    Transform::from_scale(30. / pic.width() as f32, 30. / pic.height() as f32)
                        .post_translate(33., y as f32 - 15.),
                    None,
                );
            } else {
                draw::circle(&mut b, 48., y as f32, 5., if on { PINK } else { LILAC }, t);
            }
            crate::launcher::label(
                &mut b,
                f,
                &row.title,
                (79, y, width - 110),
                15.,
                if on { WHITE } else { PALE },
            );
        }
        draw::text(
            &mut b,
            &f.semibold,
            "Shift  ·  Назад      Esc  ·  Отмена",
            (w * 0.5, height as f32 - 23.),
            13.,
            0.,
            PALE,
        );
        if first && crate::motion::animations_enabled() {
            self.opening = Some(Instant::now());
        }
        let alpha = self.alpha();
        let view = self
            .view
            .get_or_insert_with(|| Layer::new("Neon · Открытые окна", false));
        if view.upload(rect, &b, alpha) {
            view.place(rect, HWND_TOPMOST);
        }
    }
}
#[test]
fn modal_dialog_is_part_of_its_owner_unless_listed_separately() {
    let entry = |id: usize| Entry {
        window: id as HWND,
        title: String::new(),
        pid: 3,
        icon: None,
        requested: false,
        finished: false,
    };
    let mut rows = vec![entry(1), entry(2), entry(3)];
    let dialog = 4usize as HWND;
    let owner = rows[0].window;
    let position = front_row(&rows, dialog, owner);
    assert_eq!(position, Some(0));
    assert_eq!(first_choice(position, rows.len(), false), 1);
    assert_eq!(first_choice(position, rows.len(), true), 2);
    rows.push(entry(4));
    assert_eq!(front_row(&rows, dialog, owner), Some(3));
    assert_eq!(front_row(&rows, 5usize as HWND, 6usize as HWND), None);
}
#[test]
fn cycling_skips_closed_windows_and_stops_when_empty() {
    assert_eq!(next_live(0, 4, false, |i| i != 1), Some(2));
    assert_eq!(next_live(0, 4, true, |i| i != 3), Some(2));
    assert_eq!(next_live(2, 4, true, |i| i == 2), Some(2));
    assert_eq!(next_live(2, 4, false, |_| false), None);
    assert_eq!(next_live(0, 0, false, |_| true), None);
}
#[test]
fn cycles_both_directions() {
    assert_eq!(advance(0, 0, false), 0);
    assert_eq!(advance(0, 1, true), 0);
    assert_eq!(advance(0, 12, true), 11);
    assert_eq!(advance(11, 12, false), 0);
    assert_eq!(first_choice(None, 5, true), 4);
    assert_eq!(first_choice(None, 5, false), 0);
    assert_eq!(first_choice(Some(0), 5, true), 4);
}

#[test]
#[ignore = "interactive Windows shell, preview and cancel without switching"]
fn live_switcher_preview() {
    if std::env::var_os("NEON_TEST_OVERFLOW").is_none() {
        return;
    }
    let _ = layer::register(Some(DefWindowProcW));
    let f = Fonts::load().unwrap();
    let mut s = Switcher::new();
    s.input(1, &f);
    assert!(!s.rows.is_empty());
    let h = s.view.as_ref().unwrap().hwnd;
    assert!(layer::visible(h));
    let pos = s.selected;
    let mut last_alpha = 0;
    for _ in 0..22 {
        let _ = s.tick(&f);
        let alpha = s.alpha();
        assert!(alpha >= last_alpha);
        last_alpha = alpha;
        std::thread::sleep(Duration::from_millis(6));
    }
    assert_eq!(last_alpha, 255);
    assert!(!s.waiting);
    println!("DWM preview attached: {}", !s.live.source().is_null());
    assert!(s.rows.iter().any(|e| e.finished));
    s.input(2, &f);
    assert_eq!(advance(s.selected, s.rows.len(), false), pos);
    s.input(4, &f);
    assert!(s.rows.is_empty() && !layer::visible(h));
    assert!(s.icons.is_none() && s.slide.is_none() && s.viewport.is_none());
    assert!(s.live.source().is_null());
    assert!(!s.tick(&f));
}

#[test]
#[ignore = "measure repeated switcher navigation without activating other apps"]
fn live_navigation_latency() {
    if std::env::var_os("NEON_TEST_OVERFLOW").is_none() {
        return;
    }
    let _ = layer::register(Some(DefWindowProcW));
    let f = Fonts::load().unwrap();
    let mut s = Switcher::new();
    let mut elapsed = Vec::new();
    for i in 0..40 {
        let start = Instant::now();
        s.input(if i % 2 == 0 { 1 } else { 2 }, &f);
        elapsed.push(start.elapsed().as_micros());
    }
    let count = s.rows.len();
    s.input(4, &f);
    assert!(count > 0);
    let first = elapsed.remove(0);
    elapsed.sort();
    println!(
        "windows={count} first={first}us median={}us p95={}us max={}us",
        elapsed[19], elapsed[37], elapsed[38]
    );
}
