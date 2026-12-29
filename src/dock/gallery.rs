//! A maximum of four live DWM thumbnails. Navigation and captions belong to
//! Neon; only the selected, revalidated window can receive WM_CLOSE.
use super::*;
use crate::{
    dock_apps::App,
    draw::{edge, fill, gradient, line, round, solid, text, ICE, LILAC, PALE, PINK, WHITE},
};
const CELL: i32 = 300;
const TOP: i32 = 16;
const HEIGHT: i32 = 230;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Target {
    window: HWND,
    pid: u32,
    thread: u32,
}
impl Target {
    fn read(window: HWND) -> Option<Self> {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
        (pid != 0 && thread != 0 && unsafe { IsWindowVisible(window) != 0 }).then_some(Self {
            window,
            pid,
            thread,
        })
    }
    fn valid(self, app: &App) -> bool {
        Self::read(self.window) == Some(self) && app.matches_preview(self.window)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Window(Target),
    Close(Target),
    Page(bool),
}
struct Tile {
    target: Target,
    title: String,
}
#[derive(Default)]
pub(super) struct Gallery {
    host: Option<Layer>,
    previews: Vec<preview::Preview>,
    tiles: Vec<Tile>,
    rect: Rect,
    scale: i32,
    page: usize,
    limit: usize,
    anchor: i32,
    bar: Rect,
    hover: Option<Item>,
    pressed: Option<Item>,
    dirty: bool,
    effects: bool,
}
impl Gallery {
    pub fn owns(&self, h: HWND) -> bool {
        !self.tiles.is_empty()
            && (self.host.as_ref().is_some_and(|l| l.hwnd == h)
                || self.previews.iter().any(|v| v.owns(h)))
    }
    pub fn matches(&self, app: &App) -> bool {
        !self.tiles.is_empty()
            && self.tiles.len() == app.group_count().max(1)
            && self.tiles.iter().all(|t| t.target.valid(app))
    }
    pub fn tracks(&self, p: POINT, bar: Rect) -> bool {
        let r = self.rect;
        !self.tiles.is_empty() && p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < bar.y
    }
    pub fn hide(&mut self) {
        if let Some(l) = self.host.as_mut() {
            l.hide();
        }
        for thumbnail in &mut self.previews {
            thumbnail.hide();
        }
        self.tiles.clear();
        self.pressed = None;
        self.hover = None;
        self.dirty = false;
    }
    fn px(&self, n: i32) -> i32 {
        (n * self.scale + 24) / 48
    }
    fn visible(&self) -> &[Tile] {
        let a = self.page * self.limit;
        &self.tiles[a..(a + self.limit).min(self.tiles.len())]
    }
    fn hit(&self, p: POINT) -> Option<Item> {
        if self.tiles.is_empty()
            || p.x < self.rect.x
            || p.y < self.rect.y
            || p.y >= self.rect.bottom()
            || p.x >= self.rect.right()
        {
            return None;
        }
        let x = (p.x - self.rect.x) * 48 / self.scale;
        let y = (p.y - self.rect.y) * 48 / self.scale;
        if self.tiles.len() > self.limit && (6..38).contains(&y) {
            if (12..54).contains(&x) && self.page > 0 {
                return Some(Item::Page(true));
            }
            if x >= self.visible().len() as i32 * CELL - 30
                && (self.page + 1) * self.limit < self.tiles.len()
            {
                return Some(Item::Page(false));
            }
        }
        let x = x - 12;
        let y = y - self.top();
        if x < 0 || !(0..200).contains(&y) {
            return None;
        }
        let target = self.visible().get((x / CELL) as usize)?.target;
        let dx = x % CELL;
        if (256..292).contains(&dx) && (0..34).contains(&y) {
            Some(Item::Close(target))
        } else if dx < 294 {
            Some(Item::Window(target))
        } else {
            None
        }
    }
    fn top(&self) -> i32 {
        if self.tiles.len() > self.limit {
            TOP + 28
        } else {
            TOP
        }
    }
    pub fn target(&self, p: POINT, app: &App) -> Option<HWND> {
        match self.hit(p)? {
            Item::Window(t) | Item::Close(t) if t.valid(app) => Some(t.window),
            _ => None,
        }
    }
    pub fn down(&mut self, p: POINT) {
        // A wheel event can change page before the next compositor frame.
        self.pressed = if self.dirty { None } else { self.hit(p) };
    }
    pub fn up(&mut self) {
        self.pressed = None;
    }
    pub fn cycle(&mut self, back: bool) {
        if self.tiles.len() <= self.limit {
            return;
        }
        let last = self.tiles.len().div_ceil(self.limit) - 1;
        let next = if back {
            self.page.saturating_sub(1)
        } else {
            (self.page + 1).min(last)
        };
        if next != self.page {
            self.page = next;
            self.pressed = None;
            self.dirty = true;
        }
    }
    pub fn click(&mut self, p: POINT, app: &App) -> bool {
        let Some(item) = self.pressed.take() else {
            return false;
        };
        if self.hit(p) != Some(item) {
            return false;
        }
        match item {
            Item::Page(back) => {
                self.cycle(back);
                false
            }
            Item::Window(t) => {
                self.hide();
                if t.valid(app) {
                    dock_apps::focus(t.window);
                }
                false
            }
            Item::Close(t) => {
                self.hide();
                // Do not touch the process or bypass an application's own save dialog.
                t.valid(app) && unsafe { PostMessageW(t.window, WM_CLOSE, 0, 0) } == 0
            }
        }
    }
    pub fn show(&mut self, app: &App, x: i32, bar: Rect, f: &Fonts, effects: bool) -> bool {
        self.hide();
        for window in app.preview_sources() {
            let Some(target) = Target::read(window) else {
                continue;
            };
            if !target.valid(app) {
                continue;
            }
            let mut buf = [0u16; 200];
            let n = unsafe { GetWindowTextW(window, buf.as_mut_ptr(), buf.len() as i32) }.max(0)
                as usize;
            let title = if n == 0 {
                app.name.clone()
            } else {
                String::from_utf16_lossy(&buf[..n])
            };
            self.tiles.push(Tile { target, title });
        }
        if self.tiles.is_empty() {
            return false;
        }
        self.scale = bar.h.clamp(36, 96);
        self.limit = (((bar.w - 24) * 48 / self.scale - 24) / CELL).clamp(1, 4) as usize;
        self.page = self
            .tiles
            .iter()
            .position(|t| Some(t.target.window) == app.source())
            .unwrap_or_default()
            / self.limit;
        self.anchor = x;
        self.bar = bar;
        self.effects = effects;
        if !self.layout(f) {
            self.hide();
            return false;
        }
        true
    }
    fn layout(&mut self, f: &Fonts) -> bool {
        let width = self.px(CELL * self.visible().len() as i32 + 18);
        let height = self.px(HEIGHT + self.top() - TOP);
        let left = (self.anchor - width / 2).clamp(
            self.bar.x + 6,
            (self.bar.right() - width - 6).max(self.bar.x + 6),
        );
        self.rect = Rect::new(left, self.bar.y - height - self.px(8), width, height);
        self.hover = self.hit(cursor());
        self.dirty = false;
        for v in &mut self.previews {
            v.hide()
        }
        if self.host.is_none() {
            let l = Layer::new("Neon · Окна", true);
            unsafe {
                SetWindowLongPtrW(l.hwnd, GWLP_USERDATA, 1);
            }
            self.host = Some(l);
        }
        let img = self.render(f);
        let l = self.host.as_mut().unwrap();
        if !l.upload(self.rect, &img, if self.effects { 24 } else { 255 }) {
            return false;
        }
        if self.effects {
            l.start_fade();
        }
        l.place(self.rect, HWND_TOPMOST);
        for i in 0..self.visible().len() {
            if i >= self.previews.len() {
                self.previews.push(preview::Preview::new())
            }
            let x = self.rect.x + self.px(159 + CELL * i as i32);
            let bottom = self.rect.y + self.px(self.top() + 196);
            let target = self.visible()[i].target;
            self.previews[i].show_with_effects(target.window, x, bottom, self.scale, self.effects);
        }
        true
    }
    pub fn animate(&mut self, f: &Fonts, p: POINT) -> bool {
        if self.tiles.is_empty() {
            return false;
        }
        if self.dirty && !self.layout(f) {
            self.hide();
            return false;
        }
        let hover = self.hit(p);
        if self.hover != hover {
            self.hover = hover;
            let img = self.render(f);
            if let Some(l) = self.host.as_mut() {
                l.upload(self.rect, &img, l.opacity());
            }
        }
        let mut moving = self.host.as_mut().is_some_and(Layer::fade);
        for v in &mut self.previews {
            moving |= v.animate();
        }
        moving
    }
    fn render(&self, f: &Fonts) -> Pixmap {
        let w = CELL * self.visible().len() as i32 + 18;
        let h = HEIGHT + self.top() - TOP;
        let mut b = Pixmap::new(w as u32, h as u32).unwrap();
        let t = Transform::identity();
        let plate = round(2., 2., w as f32 - 4., h as f32 - 4., 21.);
        fill(
            &mut b,
            &plate,
            &gradient(
                0.,
                0.,
                w as f32,
                h as f32,
                &[[47, 29, 69, 254], [16, 12, 30, 254]],
            ),
            t,
        );
        line(&mut b, &plate, &edge(w as f32, h as f32), 1.5, t);
        if self.tiles.len() > self.limit {
            let pages = self.tiles.len().div_ceil(self.limit);
            text(
                &mut b,
                &f.semibold,
                &format!("Окна   ·   {} / {pages}", self.page + 1),
                (w as f32 / 2., 22.),
                14.,
                0.,
                PALE,
            );
            for (x, back, enabled, s) in [
                (31., true, self.page > 0, "‹"),
                (w as f32 - 31., false, self.page + 1 < pages, "›"),
            ] {
                if enabled {
                    text(
                        &mut b,
                        &f.semibold,
                        s,
                        (x, 22.),
                        22.,
                        0.,
                        if self.hover == Some(Item::Page(back)) {
                            PINK
                        } else {
                            LILAC
                        },
                    );
                }
            }
        }
        for (i, tile) in self.visible().iter().enumerate() {
            let x = 12 + i as i32 * CELL;
            let y = self.top();
            let hot = self.hover == Some(Item::Window(tile.target));
            let close = self.hover == Some(Item::Close(tile.target));
            let card = round(x as f32, y as f32, 294., 202., 13.);
            fill(
                &mut b,
                &card,
                &solid([169, 126, 235, if hot { 58 } else { 22 }]),
                t,
            );
            if hot || unsafe { GetForegroundWindow() == tile.target.window } {
                line(&mut b, &card, &solid(LILAC), 1., t);
            }
            crate::launcher::label(
                &mut b,
                f,
                &tile.title,
                (x + 13, y + 17, 238),
                14.,
                if hot { WHITE } else { PALE },
            );
            draw::circle(
                &mut b,
                (x + 274) as f32,
                (y + 17) as f32,
                13.,
                if close { PINK } else { [168, 124, 224, 55] },
                t,
            );
            text(
                &mut b,
                &f.semibold,
                "×",
                ((x + 274) as f32, (y + 16) as f32),
                19.,
                0.,
                if close { WHITE } else { ICE },
            );
            if !self
                .previews
                .get(i)
                .is_some_and(|v| v.source() == tile.target.window)
            {
                text(
                    &mut b,
                    &f.semibold,
                    "Открыть окно",
                    ((x + 147) as f32, (y + 114) as f32),
                    14.,
                    0.,
                    PALE,
                );
            }
        }
        fit_image(b, self.rect)
    }
}
#[test]
#[ignore = "offscreen DWM preview of test-owned windows only"]
fn private_gallery_lifecycle() {
    let _ = register(Some(DefWindowProcW));
    let f = Fonts::load().unwrap();
    let mut gallery = Gallery::default();
    let mut sources = Vec::new();
    for title in ["Neon · Эскиз 1", "Neon · Эскиз 2", "Neon · Эскиз 3"] {
        let mut layer = Layer::new(title, false);
        let mut image = Pixmap::new(240, 150).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(25, 12, 48, 255));
        let r = Rect::new(-20000, -20000, 240, 150);
        assert!(layer.upload(r, &image, 255));
        layer.place(r, HWND_BOTTOM);
        sources.push(layer);
    }
    let app = dock_apps::test_windows(&sources.iter().map(|l| l.hwnd as usize).collect::<Vec<_>>());
    let bar = Rect::new(0, -19000, 1920, 48);
    assert!(gallery.show(&app, 960, bar, &f, false));
    assert_eq!(gallery.visible().len(), 3);
    assert!(gallery.matches(&app));
    for v in &gallery.previews {
        assert!(!v.source().is_null());
    }
    let p = POINT {
        x: gallery.rect.x + 286,
        y: gallery.rect.y + 33,
    };
    gallery.down(p);
    let other = POINT {
        x: p.x + 300,
        y: p.y,
    };
    assert!(!gallery.click(other, &app));
    assert!(sources.iter().all(|l| visible(l.hwnd)));
    gallery.down(p);
    gallery.up();
    assert!(!gallery.click(p, &app));
    assert!(sources.iter().all(|l| visible(l.hwnd)));
    // Only the second synthetic window receives the request. Consume the message
    // without dispatching it, so even the test window stays alive.
    gallery.down(other);
    assert!(!gallery.click(other, &app));
    for (i, l) in sources.iter().enumerate() {
        let mut message: MSG = unsafe { std::mem::zeroed() };
        let found = unsafe { PeekMessageW(&mut message, l.hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE) };
        assert_eq!(found != 0, i == 1);
        assert!(visible(l.hwnd));
    }
    gallery.hide();
    assert!(gallery.previews.iter().all(|v| v.source().is_null()));
    for l in &mut sources {
        l.hide();
    }
}
#[test]
fn hit_targets_are_disjoint_at_each_scale() {
    let tile = |k| Tile {
        target: Target {
            window: null_mut(),
            pid: k,
            thread: 1,
        },
        title: String::new(),
    };
    for scale in [48, 60, 72, 84, 96] {
        let mut g = Gallery {
            tiles: vec![tile(1), tile(2), tile(3)],
            scale,
            limit: 2,
            rect: Rect::new(-900, 20, 618 * scale / 48, 258 * scale / 48),
            ..Default::default()
        };
        let pt = |x: i32, y: i32| POINT {
            x: -900 + x * scale / 48,
            y: 20 + y * scale / 48,
        };
        assert_eq!(g.hit(pt(286, 61)), Some(Item::Close(g.tiles[0].target)));
        assert_eq!(g.hit(pt(586, 83)), Some(Item::Window(g.tiles[1].target)));
        assert_eq!(g.hit(pt(587, 22)), Some(Item::Page(false)));
        g.down(pt(286, 61));
        g.cycle(false);
        g.down(pt(286, 61));
        assert!(g.pressed.is_none());
        assert_eq!(g.hit(pt(286, 61)), Some(Item::Close(g.tiles[2].target)));
    }
}
