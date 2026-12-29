use super::*;
use crate::draw::{alpha, circle};

#[derive(Default)]
pub(super) struct Stacks {
    top: [Option<usize>; 4],
    assigned: [u8; 19],
    original: [Option<Rect>; 19],
}
fn group(cfg: &Settings, i: usize) -> Option<usize> {
    cfg.stacks[i]
        .checked_sub(1)
        .filter(|v| *v < 4)
        .map(usize::from)
}
fn enabled(cfg: &Settings, i: usize) -> bool {
    if i < 4 {
        !cfg.hidden[i]
    } else {
        cfg.extra[i - 4]
    }
}
fn members(cfg: &Settings, g: usize) -> impl Iterator<Item = usize> + '_ {
    (0..19).filter(move |&i| group(cfg, i) == Some(g) && enabled(cfg, i))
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
        for i in 0..19 {
            if self.assigned[i] != cfg.stacks[i] {
                if cfg.stacks[i] == 0 {
                    let original = self.original[i].take();
                    let current = position(cfg, i);
                    // A loaded stack can have identical saved rectangles. If the
                    // editor already chose a separate slot, keep that choice.
                    let occupied = |r: Rect| {
                        (0..19).any(|j| i != j && enabled(cfg, j) && position(cfg, j) == Some(r))
                    };
                    if current.is_some_and(occupied) {
                        let restore = original.filter(|r| {
                            r.w == cfg.panels[0].w && r.h == cfg.panels[0].h && !occupied(*r)
                        });
                        let slot = restore.unwrap_or_else(|| {
                            let mut layout = cfg.clone();
                            if i < 4 {
                                layout.hidden[i] = true
                            }
                            free_slot(&layout, area, i.saturating_sub(4))
                        });
                        set(cfg, i, slot.fit(work_for(slot)));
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
            let mut r = position(cfg, first).unwrap_or_else(|| free_slot(cfg, area, first - 4));
            if r.w != cfg.panels[0].w || r.h != cfg.panels[0].h {
                r = Rect::new(r.x, r.y, cfg.panels[0].w, cfg.panels[0].h).fit(work_for(r));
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
    for j in 0..19 {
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
    let mut b = render(&fonts.weight(cfg.widget_font[i]));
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
    b
}
impl Extras {
    pub(crate) fn sync(&mut self, cfg: &mut Settings, area: Rect) {
        if cfg.stacks != [0; 19] || self.stacks.assigned != cfg.stacks {
            self.stacks.sync(cfg, area)
        }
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
        if let (Some(g), Some(r)) = (group(cfg, i), position(cfg, i)) {
            move_group(cfg, g, r)
        }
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
    pub(crate) fn pulse(&mut self, cfg: &Settings, widgets: &mut [Layer; 4]) {
        for (i, w) in widgets.iter_mut().enumerate() {
            if !self.hidden(cfg, i) {
                w.present(cfg.panels[i], alpha(cfg, i));
            }
        }
        for (i, w) in self.cards.iter_mut().enumerate() {
            if let (Some(layer), Some(r)) = (w, cfg.extra_pos[i]) {
                layer.present(r, alpha(cfg, i + 4));
            }
        }
    }
}
#[test]
fn stack_skips_hidden_and_rotates_both_ways() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    cfg.stacks[0] = 1;
    cfg.stacks[3] = 1;
    cfg.stacks[4] = 1;
    cfg.extra[0] = true;
    cfg.hidden[3] = true;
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
