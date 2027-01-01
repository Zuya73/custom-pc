//! An independent, non-activating second row. Hit testing uses the same
//! logical coordinates as painting even on a scaled or secondary monitor.
use super::*;
use crate::{
    dock_apps::{personal, App},
    draw::{edge, fill, gradient, line, round, solid, text, ICE, LILAC, PALE, PINK, WHITE},
};
use std::path::PathBuf;
const WIDTH: i32 = 536;
const HEIGHT: i32 = 154;
const PAGE: usize = 7;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Close,
    Previous,
    Next,
    Move,
    Item(usize),
    Group(usize),
}
fn target(x: i32, y: i32) -> Option<Target> {
    match (x, y) {
        (490..=530, 4..=36) => Some(Target::Close),
        (405..=440, 4..=36) => Some(Target::Previous),
        (446..=484, 4..=36) => Some(Target::Next),
        (5..=402, 4..=36) => Some(Target::Move),
        (16..=519, 40..=107) => Some(Target::Item(((x - 16) / 72) as usize)),
        (16..=515, 114..=144) => Some(Target::Group(((x - 16) / 100) as usize)),
        _ => None,
    }
}
enum Entry {
    App(App),
    Dir(PathBuf),
    Add,
}
struct Content {
    items: Vec<Entry>,
    page: usize,
    favorite: bool,
    style: u8,
}
impl Content {
    fn pages(&self) -> usize {
        self.items.len().div_ceil(PAGE).max(1)
    }
    fn item(&self, i: usize) -> Option<&Entry> {
        self.items.get(self.page * PAGE + i)
    }
    fn paint(&self, f: &Fonts, hot: Option<Target>, drag: bool) -> Pixmap {
        let mut b = Pixmap::new(WIDTH as u32, HEIGHT as u32).unwrap();
        let t = Transform::identity();
        let bg = round(2., 2., 532., 150., 19.);
        fill(
            &mut b,
            &bg,
            &gradient(0., 0., 536., 154., &[[49, 29, 69, 254], [16, 12, 30, 254]]),
            t,
        );
        line(&mut b, &bg, &edge(536., 154.), 1.4, t);
        crate::launcher::label(
            &mut b,
            f,
            if self.favorite {
                "Избранное"
            } else {
                "Второй ряд"
            },
            (20, 21, 160),
            15.,
            WHITE,
        );
        crate::launcher::label(
            &mut b,
            f,
            if drag {
                "Перетащи на группу"
            } else if self.favorite {
                "Перемещение за заголовок"
            } else {
                "Перенос между группами"
            },
            (146, 21, 193),
            12.,
            PALE,
        );
        text(
            &mut b,
            &f.semibold,
            &format!("{} / {}", self.page + 1, self.pages()),
            (375., 21.),
            12.,
            0.,
            LILAC,
        );
        for (kind, s, x) in [
            (Target::Close, "×", 510.),
            (Target::Previous, "‹", 423.),
            (Target::Next, "›", 465.),
        ] {
            if hot == Some(kind) {
                fill(
                    &mut b,
                    &round(x - 15., 7., 30., 28., 9.),
                    &solid([132, 84, 190, 115]),
                    t,
                )
            }
            text(
                &mut b,
                &f.semibold,
                s,
                (x, 20.),
                20.,
                0.,
                if kind == Target::Close { PINK } else { PALE },
            )
        }
        for i in 0..PAGE {
            let Some(item) = self.item(i) else { break };
            let x = 52. + 72. * i as f32;
            let over = hot == Some(Target::Item(i));
            fill(
                &mut b,
                &round(x - 34., 40., 68., 67., 12.),
                &solid([150, 112, 212, if over { 92 } else { 28 }]),
                t,
            );
            let name = match item {
                Entry::App(app) => {
                    if let Some(pic) = &app.icon {
                        let selected = art::styled(pic, self.style);
                        b.draw_pixmap(
                            x as i32 - 16,
                            48,
                            selected.as_ref().unwrap_or(pic).as_ref(),
                            &PixmapPaint::default(),
                            t,
                            None,
                        )
                    } else {
                        text(
                            &mut b,
                            &f.semibold,
                            &app.name.chars().take(1).collect::<String>(),
                            (x, 64.),
                            19.,
                            0.,
                            LILAC,
                        )
                    }
                    app.name.clone()
                }
                Entry::Dir(p) => {
                    fill(&mut b, &round(x - 15., 52., 14., 14., 3.), &solid(ICE), t);
                    fill(
                        &mut b,
                        &round(x - 15., 56., 30., 21., 4.),
                        &gradient(x - 15., 56., 30., 21., &[ICE, LILAC, PINK]),
                        t,
                    );
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string()
                }
                Entry::Add => {
                    text(&mut b, &f.semibold, "+", (x, 64.), 24., 0., LILAC);
                    "Папка".into()
                }
            };
            crate::launcher::label(
                &mut b,
                f,
                &name,
                (x as i32 - 27, 93, 55),
                11.,
                if over { WHITE } else { PALE },
            );
        }
        if self.items.is_empty() {
            text(
                &mut b,
                &f.semibold,
                "Перетащи значок с панели на стрелку второго ряда",
                (268., 73.),
                15.,
                0.,
                PALE,
            )
        }
        for (i, s) in dock_apps::groups::NAMES.iter().enumerate() {
            let x = 16. + i as f32 * 100.;
            let active = hot == Some(Target::Group(i));
            fill(
                &mut b,
                &round(x, 114., 96., 30., 10.),
                &solid([168, 107, 225, if active { 110 } else { 46 }]),
                t,
            );
            text(
                &mut b,
                &f.semibold,
                if drag && i == 0 {
                    "Без группы"
                } else {
                    s
                },
                (x + 48., 129.),
                13.,
                0.,
                if active { WHITE } else { PALE },
            );
        }
        b
    }
}
#[derive(Default)]
pub(super) struct Deck {
    layer: Option<Layer>,
    content: Option<Content>,
    painted_page: Option<usize>,
    rect: Rect,
    origin: Option<(i32, i32)>,
    grab: Option<(Target, POINT)>,
    hot: Option<Target>,
    dirty: bool,
}
impl Deck {
    pub fn owns(&self, h: HWND) -> bool {
        self.layer.as_ref().is_some_and(|l| l.hwnd == h)
    }
    pub fn visible(&self) -> bool {
        self.content.is_some()
    }
    pub fn mode(&self) -> Option<bool> {
        self.content.as_ref().map(|c| c.favorite)
    }
    pub fn hide(&mut self) {
        self.up();
        if let Some(l) = &mut self.layer {
            l.hide()
        }
        self.content = None;
        self.painted_page = None;
        self.hot = None;
    }
    fn at(&self, p: POINT) -> Option<Target> {
        let r = self.rect;
        if !self.visible() || r.w <= 0 || r.h <= 0 {
            return None;
        }
        target(
            ((p.x - r.x) * WIDTH).div_euclid(r.w),
            ((p.y - r.y) * HEIGHT).div_euclid(r.h),
        )
    }
    // Wheel messages and a new mouse-down can arrive before the next frame.
    // Never dispatch an app or folder action for a page the user hasn't seen.
    fn action_at(&self, p: POINT) -> Option<Target> {
        let hit = self.at(p)?;
        if matches!(hit, Target::Item(_)) && self.painted_page != Some(self.content.as_ref()?.page)
        {
            return None;
        }
        Some(hit)
    }
    pub fn group(&self, p: POINT) -> Option<usize> {
        if let Some(Target::Group(i)) = self.at(p) {
            Some(i)
        } else {
            None
        }
    }
    pub fn down(&mut self, h: HWND, p: POINT) {
        self.grab = self.action_at(p).map(|k| {
            (
                k,
                POINT {
                    x: p.x - self.rect.x,
                    y: p.y - self.rect.y,
                },
            )
        });
        if self.grab.is_some() {
            unsafe {
                SetCapture(h);
            }
            self.dirty = true
        }
    }
    pub fn up(&mut self) {
        if self.grab.take().is_some() {
            self.dirty = true;
            if self.owns(unsafe { GetCapture() }) {
                unsafe {
                    ReleaseCapture();
                }
            }
        }
    }
    pub fn drag(&mut self, p: POINT, bar: Rect) {
        if let Some((Target::Move, diff)) = self.grab {
            let area = work_for(bar);
            let x = (p.x - diff.x).clamp(area.x, (area.right() - self.rect.w).max(area.x));
            let y = (p.y - diff.y).clamp(area.y, (area.bottom() - self.rect.h).max(area.y));
            self.rect.x = x;
            self.rect.y = y;
            if self.mode() == Some(true) {
                self.origin = Some((x, y))
            }
            if let Some(l) = &mut self.layer {
                l.place(self.rect, HWND_TOPMOST)
            }
        }
    }
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
    pub fn scroll(&mut self, back: bool) {
        // A pressed slot must still refer to the same entry on release or drop.
        if matches!(self.grab, Some((Target::Item(_), _))) {
            return;
        }
        if let Some(c) = &mut self.content {
            c.page = if back {
                c.page.saturating_sub(1)
            } else {
                (c.page + 1).min(c.pages() - 1)
            };
            self.dirty = true
        }
    }
    pub fn animate(&mut self, p: POINT, f: &Fonts) -> bool {
        if !self.visible() {
            return false;
        }
        let hot = self.at(p);
        let drag = matches!(self.grab, Some((Target::Item(_), _)));
        if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 }
            || (self.mode() == Some(false)
                && hot.is_none()
                && self.grab.is_none()
                && p.y < self.rect.y + self.rect.h
                && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 })
        {
            self.hide();
            return false;
        }
        let (Some(c), Some(l)) = (&self.content, &mut self.layer) else {
            return false;
        };
        if self.dirty || hot != self.hot {
            self.dirty = false;
            self.hot = hot;
            if !l.upload(self.rect, &fit_image(c.paint(f, hot, drag), self.rect), 255) {
                self.hide();
                return false;
            }
            self.painted_page = Some(c.page);
            l.place(self.rect, HWND_TOPMOST);
        }
        false
    }
}
impl Dock {
    pub(super) fn deck_show(&mut self, favorite: bool) {
        if self.deck.mode() == Some(favorite) {
            self.deck.hide();
            self.dirty = true;
            return;
        }
        self.deck.hide();
        self.close();
        self.preview.hide();
        self.tip.hide();
        self.shown_tip = false;
        self.flyout.hide();
        self.overflow.hide();
        let mut items: Vec<_> = self
            .apps
            .list()
            .iter()
            .enumerate()
            .filter(|(i, a)| {
                if favorite {
                    personal::favorite(a)
                } else {
                    personal::second(a) || *i >= self.layout.count
                }
            })
            .map(|(_, a)| Entry::App(a.clone()))
            .collect();
        if favorite {
            self.launcher.load_dirs();
            items.extend(self.launcher.dirs.iter().cloned().map(Entry::Dir));
            if self.launcher.dirs.len() < 8 {
                items.push(Entry::Add)
            }
        }
        let l = self.layout;
        let w = l.px(WIDTH);
        let h = l.px(HEIGHT);
        let initial = (l.bar.x + (l.bar.w - w) / 2, l.bar.y - h - l.px(9));
        let (x, y) = if favorite {
            self.deck.origin.unwrap_or(initial)
        } else {
            initial
        };
        self.deck.rect = Rect::new(
            x.clamp(l.bar.x, (l.bar.right() - w).max(l.bar.x)),
            y.min(l.bar.y - h).max(work_for(l.bar).y),
            w,
            h,
        );
        self.deck.content = Some(Content {
            items,
            page: 0,
            favorite,
            style: l.geo.icons,
        });
        self.deck
            .layer
            .get_or_insert_with(|| Layer::new("Neon · Избранное", true));
        self.deck.dirty = true;
        self.dirty = true;
    }
    pub(super) fn deck_context(&mut self, p: POINT) {
        let Some(Target::Item(i)) = self.deck.action_at(p) else {
            return;
        };
        if let Some(Entry::App(a)) = self.deck.content.as_ref().and_then(|c| c.item(i)) {
            let Some(live) = self.apps.list().iter().find(|app| app.same_slot(a)) else {
                self.deck.hide();
                return;
            };
            if let Some((path, pin)) = dock_apps::context(live, self.bar.hwnd, p) {
                self.apps.toggle_pin(&path, pin)
            }
            self.deck.hide();
            self.polled = Instant::now();
        }
    }
    pub(super) fn deck_click(&mut self, p: POINT) {
        let Some((pressed, _)) = self.deck.grab else {
            return;
        };
        let Some(target) = self.deck.at(p) else {
            return;
        };
        let Some(c) = &self.deck.content else { return };
        if pressed != target {
            if let (Target::Item(index), Target::Group(g)) = (pressed, target) {
                if let Some(Entry::App(app)) = c.item(index) {
                    if dock_apps::groups::assign(app, g) {
                        self.polled = Instant::now();
                        self.motion.icons_changed();
                        self.dirty = true;
                        crate::feedback::play(crate::feedback::Cue::Tap);
                    }
                }
            }
            return;
        }
        match target {
            Target::Move => {}
            Target::Close => self.deck.hide(),
            Target::Previous => self.deck.scroll(true),
            Target::Next => self.deck.scroll(false),
            Target::Group(i) => {
                crate::events::set_dock_group(i);
                self.deck.hide()
            }
            Target::Item(i) => {
                match c.item(i) {
                    Some(Entry::App(app)) => {
                        if let Some(live) = self.apps.list().iter().find(|a| a.same_slot(app)) {
                            self.flight.start(
                                live,
                                p,
                                self.layout.bar,
                                self.geo.launch && self.effects,
                            );
                            dock_apps::activate(live);
                        }
                    }
                    Some(Entry::Dir(path)) => {
                        if let Some(j) = self.launcher.dirs.iter().position(|v| v == path) {
                            self.launcher.favorite_open(j);
                        }
                    }
                    Some(Entry::Add) => {
                        self.launcher.favorite_open(self.launcher.dirs.len());
                        self.deck.hide();
                        return;
                    }
                    None => return,
                }
                if !c.favorite {
                    self.deck.hide()
                }
            }
        }
    }
}
#[test]
fn wheel_cannot_redirect_a_shelf_press_to_another_page() {
    let mut deck = Deck {
        content: Some(Content {
            items: (0..=PAGE).map(|_| Entry::Add).collect(),
            page: 0,
            favorite: true,
            style: 0,
        }),
        painted_page: Some(0),
        rect: Rect::new(-804, 70, WIDTH * 3 / 2, HEIGHT * 3 / 2),
        ..Deck::default()
    };
    let p = POINT { x: -726, y: 166 };
    let first = deck.action_at(p).unwrap();
    assert_eq!(first, Target::Item(0));
    deck.grab = Some((first, p));
    deck.scroll(false);
    assert_eq!(deck.content.as_ref().unwrap().page, 0);
    deck.grab = None;
    deck.scroll(false);
    assert_eq!(deck.content.as_ref().unwrap().page, 1);
    assert_eq!(deck.action_at(p), None);
    deck.painted_page = Some(1);
    assert_eq!(deck.action_at(p), Some(Target::Item(0)));
}
#[test]
fn hit_targets_and_demo() {
    let f = Fonts::load().unwrap();
    let items = (0..8).map(|i| Entry::App(dock_apps::test_pin(i))).collect();
    let mut c = Content {
        items,
        page: 0,
        favorite: false,
        style: 0,
    };
    assert_eq!(target(32, 114), Some(Target::Group(0)));
    assert_eq!(target(503, 47), Some(Target::Item(6)));
    assert_eq!(target(538, 21), None);
    let b = c.paint(&f, Some(Target::Group(3)), true);
    c.page = 1;
    assert!(c.item(0).is_some());
    assert!(c.item(1).is_none());
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        b.save_png(std::path::PathBuf::from(dir).join("deck15.png"))
            .unwrap();
    }
}
