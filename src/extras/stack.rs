use super::*;
use crate::config::CARD_IDS;
use crate::draw::{alpha, circle};

#[derive(Default)]
pub(super) struct Stacks {
    last: Option<Layout>,
    top: [Option<usize>; 4],
    assigned: [u8; 19],
    original: [Option<Rect>; 19],
}
#[derive(PartialEq, Eq)]
struct Layout {
    work: Rect,
    rects: [Option<Rect>; 19],
    visible: [bool; 19],
    groups: [u8; 19],
    scales: [u8; 19],
    column: [bool; 19],
    scale: i32,
    gap: u8,
    locked: [bool; 4],
}
impl Layout {
    fn read(cfg: &Settings, work: Rect) -> Self {
        Self {
            work,
            rects: std::array::from_fn(|i| position(cfg, i)),
            visible: std::array::from_fn(|i| enabled(cfg, i)),
            groups: cfg.stacks,
            scales: cfg.widget_scale,
            column: cfg.column,
            scale: cfg.scale,
            gap: cfg.slot_gap,
            locked: cfg.locked,
        }
    }
}
fn group(cfg: &Settings, i: usize) -> Option<usize> {
    if cfg.column[i] {
        return None;
    }
    cfg.stacks[i]
        .checked_sub(1)
        .filter(|v| *v < 4)
        .map(usize::from)
}
fn enabled(cfg: &Settings, i: usize) -> bool {
    if !CARD_IDS.contains(&i) {
        return false;
    }
    if i < 4 {
        !cfg.hidden[i]
    } else {
        cfg.extra[i - 4]
    }
}
fn members(cfg: &Settings, g: usize) -> impl Iterator<Item = usize> + '_ {
    CARD_IDS
        .into_iter()
        .filter(move |&i| group(cfg, i) == Some(g) && enabled(cfg, i))
}
fn position(cfg: &Settings, i: usize) -> Option<Rect> {
    if i < 4 {
        Some(cfg.panels[i])
    } else {
        cfg.extra_pos[i - 4]
    }
}
fn set(cfg: &mut Settings, i: usize, r: Rect) {
    if i < 4 {
        cfg.panels[i] = r
    } else {
        cfg.extra_pos[i - 4] = Some(r)
    }
}
impl Stacks {
    fn current(&self, cfg: &Settings, g: usize) -> Option<usize> {
        self.top[g]
            .filter(|&n| group(cfg, n) == Some(g) && enabled(cfg, n))
            .or_else(|| members(cfg, g).next())
    }
    fn sync(&mut self, cfg: &mut Settings, area: Rect) {
        for i in CARD_IDS {
            if self.assigned[i] != cfg.stacks[i] {
                if cfg.stacks[i] == 0 {
                    let original = self.original[i].take();
                    let current = position(cfg, i);
                    // Leaving a stack can restore a different scale while the
                    // card still covers its former group.
                    if current.is_some_and(|r| !cfg.slot_available(i, r)) {
                        let restore = original.filter(|r| {
                            (r.w, r.h) == cfg.card_size(i)
                                && cfg.slot_available(i, *r)
                                && (r.fit(area) == *r || r.fit(work_for(*r)) == *r)
                        });
                        let slot = restore.unwrap_or_else(|| cfg.free_card_slot(i, area));
                        set(cfg, i, slot);
                    }
                } else if self.assigned[i] == 0 {
                    self.original[i] = position(cfg, i);
                }
                self.assigned[i] = cfg.stacks[i];
            }
        }
        for g in 0..4 {
            self.top[g] = self.current(cfg, g);
            let mut list = members(cfg, g);
            let Some(first) = list.next() else { continue };
            if list.next().is_none() {
                continue;
            }
            drop(list);
            let first = members(cfg, g)
                .find(|&j| cfg.locked.get(j) == Some(&true))
                .unwrap_or(first);
            let mut r = position(cfg, first).unwrap_or_else(|| cfg.free_card_slot(first, area));
            let (w, h) = cfg.card_size(first);
            if (r.w, r.h) != (w, h) {
                r = Rect::new(r.x, r.y, w, h).fit(work_for(r));
            }
            move_group(cfg, g, r);
        }
    }
    fn rotate(&mut self, cfg: &Settings, i: usize, forward: bool) -> bool {
        let Some(g) = group(cfg, i) else { return false };
        let ids = members(cfg, g).collect::<Vec<_>>();
        let Some(index) = ids.iter().position(|&n| Some(n) == self.current(cfg, g)) else {
            return false;
        };
        if ids.len() < 2 {
            return false;
        }
        let shift = if forward { 1 } else { ids.len() - 1 };
        self.top[g] = Some(ids[(index + shift) % ids.len()]);
        true
    }
}
fn move_group(cfg: &mut Settings, g: usize, r: Rect) {
    for j in CARD_IDS {
        if group(cfg, j) == Some(g) && enabled(cfg, j) {
            set(cfg, j, r)
        }
    }
}
pub(super) fn decorated(
    cfg: &Settings,
    i: usize,
    fonts: &Fonts,
    render: impl FnOnce(&Fonts) -> Pixmap,
) -> Pixmap {
    let content = crate::palette::with_card(cfg, i, true, || {
        crate::efficiency::with_contrast(i, || render(&fonts.for_card(cfg, i)))
    });
    crate::palette::with_card(cfg, i, false, || {
        let zoom = crate::palette::zoom();
        let mut b = if zoom < 1. {
            let (w, h) = (content.width() as i32, content.height() as i32);
            let mut frame = crate::efficiency::with_contrast(i, || {
                crate::draw::card_background(Rect::new(0, 0, w, h))
            });
            let transform = Transform::from_scale(zoom, zoom)
                .post_translate(w as f32 * (1. - zoom) * 0.5, h as f32 * (1. - zoom) * 0.5);
            frame.draw_pixmap(
                0,
                0,
                content.as_ref(),
                &tiny_skia::PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bilinear,
                    ..Default::default()
                },
                transform,
                None,
            );
            frame
        } else {
            content
        };
        let t = Transform::from_scale(b.width() as f32 / 412., b.height() as f32 / 154.);
        let glow = cfg.widget_glow[i] as f32 / 100.;
        if glow > 0. {
            for (width, base) in [(12., 28.), (7., 58.), (3., 112.)] {
                let mut a = LILAC;
                let mut z = PINK;
                a[3] = (glow * base) as u8;
                z[3] = a[3];
                line(
                    &mut b,
                    &round(5., 5., 402., 144., 17.),
                    &gradient(0., 0., 412., 154., &[a, z, a]),
                    width,
                    t,
                );
            }
        }
        if let Some(g) = group(cfg, i) {
            let n = members(cfg, g).count();
            if n > 1 {
                for (p, id) in members(cfg, g).enumerate() {
                    let x = 206. + 9. * (p as f32 - (n - 1) as f32 / 2.);
                    circle(
                        &mut b,
                        x,
                        144.,
                        if id == i { 2.6 } else { 1.8 },
                        if id == i { PINK } else { LILAC },
                        t,
                    )
                }
            }
        }
        let (top, bottom) = cfg.column_edges(i);
        if top || bottom {
            seams(&mut b, top, bottom)
        }
        b
    })
}
// Continue the outer stroke across adjacent layered windows. Replace the
// transparent rounded corners as well as the two inner horizontal borders.
fn seams(b: &mut Pixmap, top: bool, bottom: bool) {
    let (w, h) = (b.width() as usize, b.height() as usize);
    let scale = w as f32 / 412.;
    let px = |v: f32| (v * scale).round() as usize;
    for upper in [true, false] {
        if !(if upper { top } else { bottom }) {
            continue;
        }
        let at = |row: usize| if upper { row } else { h - 1 - row };
        let pixels = b.pixels_mut();
        let base = at(px(11.)) * w;
        let edge = at(px(25.)) * w;
        for row in 0..px(24.) {
            let offset = at(row) * w;
            if row < px(8.) {
                for x in px(18.)..w - px(18.) {
                    pixels[offset + x] = pixels[base + x];
                }
            }
            let side = if row < px(10.) { px(19.) } else { px(12.) };
            for x in 0..side {
                pixels[offset + x] = pixels[edge + x];
                pixels[offset + w - 1 - x] = pixels[edge + w - 1 - x];
            }
        }
        if upper {
            fill(
                b,
                &round(28., 0., 356., 1., 0.5),
                &solid([186, 151, 240, 74]),
                Transform::from_scale(scale, scale),
            );
        }
    }
}
impl Extras {
    pub(crate) fn sync(&mut self, cfg: &mut Settings, area: Rect) {
        if self.stacks.last.as_ref() == Some(&Layout::read(cfg, area)) {
            return;
        }
        cfg.arrange_cards(area, crate::layer::work_for);
        if cfg.stacks != [0; 19] || self.stacks.assigned != cfg.stacks {
            self.stacks.sync(cfg, area)
        }
        self.stacks.last = Some(Layout::read(cfg, area));
    }
    pub(crate) fn style(
        &self,
        cfg: &Settings,
        i: usize,
        fonts: &Fonts,
        render: impl FnOnce(&Fonts) -> Pixmap,
    ) -> Pixmap {
        decorated(cfg, i, fonts, render)
    }
    pub(crate) fn hidden(&self, cfg: &Settings, i: usize) -> bool {
        !enabled(cfg, i) || group(cfg, i).is_some_and(|g| self.stacks.current(cfg, g) != Some(i))
    }
    pub(crate) fn moved(&self, cfg: &mut Settings, i: usize) {
        if let Some(r) = position(cfg, i) {
            if cfg.column[i] {
                cfg.move_card(i, r, work_for(r))
            } else if let Some(g) = group(cfg, i) {
                move_group(cfg, g, r)
            }
        }
    }
    pub(crate) fn place_group(&mut self, cfg: &Settings, i: usize, widgets: &mut [Layer]) {
        for j in CARD_IDS {
            if (j == i || cfg.column[i] && cfg.column[j]) && !self.hidden(cfg, j) {
                if j < 4 {
                    widgets[j].place(cfg.panels[j], HWND_TOP)
                } else if let (Some(w), Some(r)) = (&mut self.cards[j - 4], cfg.extra_pos[j - 4]) {
                    w.place(r, HWND_TOP)
                }
            }
        }
        self.placement = Instant::now();
    }
    pub(crate) fn index(&self, h: HWND) -> Option<usize> {
        self.cards
            .iter()
            .position(|v| v.as_ref().is_some_and(|c| c.hwnd == h))
            .map(|i| i + 4)
    }
    pub(crate) fn wheel(&mut self, cfg: &Settings, i: usize, forward: bool) -> bool {
        self.stacks.rotate(cfg, i, forward)
    }
    pub(crate) fn pulse(&mut self, cfg: &Settings, widgets: &mut [Layer], covered: &[bool]) {
        for (i, w) in widgets.iter_mut().enumerate() {
            if !covered[i] && !self.hidden(cfg, i) {
                w.present(cfg.panels[i], alpha(cfg, i));
            }
        }
        for (i, w) in self.cards.iter_mut().enumerate() {
            if self.covered[i] {
                continue;
            }
            if let (Some(layer), Some(r)) = (w, cfg.extra_pos[i]) {
                layer.present(r, alpha(cfg, i + 4));
            }
        }
    }
}
#[test]
fn separating_a_main_card_cannot_take_the_first_extra_cards_slot() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    cfg.extra[0] = true;
    cfg.extra_pos[0] = Some(cfg.panels[1]);
    cfg.panels[1] = cfg.panels[0];
    cfg.stacks[..2].fill(1);
    let mut stacks = Stacks::default();
    stacks.sync(&mut cfg, area);
    cfg.stacks[1] = 0;
    stacks.sync(&mut cfg, area);
    assert_ne!(Some(cfg.panels[1]), cfg.extra_pos[0]);
    assert_ne!(cfg.panels[1], cfg.panels[0]);
}

#[test]
fn stack_skips_hidden_and_rotates_both_ways() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    cfg.stacks[0] = 1;
    cfg.stacks[3] = 1;
    cfg.stacks[4] = 1;
    cfg.extra[0] = true;
    cfg.hidden[3] = false;
    assert!(!enabled(&cfg, 3));
    let mut state = Stacks::default();
    state.sync(&mut cfg, area);
    assert_eq!(cfg.extra_pos[0], Some(cfg.panels[0]));
    assert_eq!(state.current(&cfg, 0), Some(0));
    assert!(state.rotate(&cfg, 0, true));
    assert_eq!(state.current(&cfg, 0), Some(4));
    assert!(state.rotate(&cfg, 4, false));
    assert_eq!(state.current(&cfg, 0), Some(0));
    cfg.extra[0] = false;
    assert!(!state.rotate(&cfg, 0, false));
    cfg.extra[0] = true;
    cfg.stacks[4] = 0;
    state.sync(&mut cfg, area);
    assert_ne!(cfg.extra_pos[0], Some(cfg.panels[0]));
}

impl Extras {
    pub(crate) fn flow(&mut self, cfg: &Settings, t: f32) {
        for (i, layer) in self.cards.iter_mut().enumerate() {
            if !self.covered[i] {
                if let Some(w) = layer {
                    if cfg.widget_line[i + 4] > 0 {
                        crate::palette::with_card(cfg, i + 4, false, || {
                            w.flow(t, cfg.column_edges(i + 4))
                        });
                    }
                }
            }
        }
    }
}

#[test]
fn separating_a_rescaled_card_from_a_saved_stack_finds_clear_space() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    cfg.stacks[..2].fill(1);
    cfg.widget_scale[1] = 65;
    cfg.panels[1] = cfg.panels[0];
    let mut stacks = Stacks::default();
    stacks.sync(&mut cfg, area);
    cfg.stacks[1] = 0;
    cfg.arrange_cards(area, |_| area);
    stacks.sync(&mut cfg, area);
    assert_eq!(cfg.panels[1].w, 268);
    assert!(cfg.slot_available(1, cfg.panels[1]));
}

#[test]
fn layout_memo_observes_spacing_and_locks() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    cfg.column[..2].fill(true);
    cfg.arrange_cards(area, crate::layer::work_for);
    let first = Layout::read(&cfg, area);
    cfg.slot_gap = 8;
    assert!(first != Layout::read(&cfg, area));
    cfg.arrange_cards(area, crate::layer::work_for);
    assert_eq!(cfg.panels[1].y - cfg.panels[0].bottom(), 8);
    let second = Layout::read(&cfg, area);
    cfg.locked[1] = true;
    assert!(second != Layout::read(&cfg, area));
    assert!(!cfg.can_drag(0, false));
    assert!(cfg.can_drag(0, true));
    cfg.column.fill(false);
    cfg.stacks[..2].fill(1);
    let anchor = cfg.panels[1];
    let mut stacks = Stacks::default();
    stacks.sync(&mut cfg, area);
    assert_eq!(cfg.panels[0], anchor);
}

impl Extras {
    pub(crate) fn conceal(&mut self) {
        self.state.mixer.sync(false);
        self.hide_details();
        for card in self.cards.iter_mut().flatten() {
            card.hide()
        }
        self.dirty.fill(true);
        self.placement = Instant::now();
    }
}
