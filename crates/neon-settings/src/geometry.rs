use crate::{Rect, Settings};
impl Settings {
    // Grid coordinates are monitor-local, including monitors left of the primary.
    // Nearby edges override grid alignment, but only within eight physical pixels.
    pub fn snap_widget(&self, index: usize, mut r: Rect, work: Rect) -> Rect {
        if self.grid {
            let step = self.grid_step.clamp(4, 48);
            let near = |n: i32| (n + step / 2).div_euclid(step) * step;
            r.x = work.x + near(r.x - work.x);
            r.y = work.y + near(r.y - work.y);
        }
        if self.snap {
            let mut dx = 9i32;
            let mut dy = 9i32;
            let nearest = |d: &mut i32, n: i32| {
                if n.abs() < d.abs() {
                    *d = n
                }
            };
            nearest(&mut dx, work.x - r.x);
            nearest(&mut dx, work.right() - r.right());
            nearest(&mut dy, work.y - r.y);
            nearest(&mut dy, work.bottom() - r.bottom());
            let main = self
                .panels
                .iter()
                .enumerate()
                .filter(|(i, _)| !self.hidden[*i])
                .map(|(i, p)| (i, *p));
            let extra = self
                .extra_pos
                .iter()
                .enumerate()
                .filter(|(i, _)| self.extra[*i])
                .filter_map(|(i, p)| p.map(|r| (i + 4, r)));
            let gap = (self.scale * 3 + 50) / 100;
            for (i, p) in main.chain(extra) {
                if i == index
                    || (self.column[i] && self.column.get(index) == Some(&true))
                    || (self.stacks[i] != 0 && self.stacks.get(index) == Some(&self.stacks[i]))
                    || p.x >= work.right()
                    || p.y >= work.bottom()
                    || p.right() <= work.x
                    || p.bottom() <= work.y
                {
                    continue;
                }
                if p.bottom() + 8 >= r.y && r.bottom() + 8 >= p.y {
                    for x in [p.x, p.right() - r.w, p.right(), p.x - r.w] {
                        nearest(&mut dx, x - r.x)
                    }
                }
                if p.right() + 8 >= r.x && r.right() + 8 >= p.x {
                    for y in [p.y, p.bottom() - r.h, p.bottom() - gap, p.y - r.h + gap] {
                        nearest(&mut dy, y - r.y)
                    }
                }
            }
            if dx.abs() <= 8 {
                r.x += dx
            }
            if dy.abs() <= 8 {
                r.y += dy
            }
        }
        self.avoid(index, r.fit(work), work)
    }
    pub fn card_point(&self, i: usize, r: Rect, p: (i32, i32)) -> (i32, i32) {
        let zoom = self.widget_zoom[i].clamp(80, 100) as f32 / 100.;
        let inv =
            |v: i32, n: i32| ((v as f32 - n as f32 * 0.5) / zoom + n as f32 * 0.5).floor() as i32;
        (inv(p.0 - r.x, r.w), inv(p.1 - r.y, r.h))
    }
    pub fn avoid(&self, _i: usize, r: Rect, work: Rect) -> Rect {
        let Some(p) = self.protected else { return r };
        let clear = |v: Rect| {
            v.x >= p.right() || v.y >= p.bottom() || v.right() <= p.x || v.bottom() <= p.y
        };
        if clear(r) {
            return r;
        }
        [
            Rect { x: p.x - r.w, ..r },
            Rect { x: p.right(), ..r },
            Rect { y: p.y - r.h, ..r },
            Rect { y: p.bottom(), ..r },
        ]
        .into_iter()
        .map(|v| v.fit(work))
        .filter(|&v| clear(v))
        .min_by_key(|v| (v.x - r.x).abs() + (v.y - r.y).abs())
        .unwrap_or(r)
    }
    pub fn align_grid(&mut self, work_for: impl Fn(Rect) -> Rect) {
        let mut layout = self.clone();
        layout.grid = true;
        layout.snap = false;
        let mut placed: Vec<(Rect, Rect)> = Vec::new();
        // Keep locked cards in place. If rounding would cover a neighbour,
        // try one grid step on the same axis before falling back.
        let mut cards: Vec<(usize, Rect)> = self
            .panels
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, _)| !self.hidden[*i])
            .collect();
        cards.extend(
            self.extra_pos
                .iter()
                .enumerate()
                .filter(|(i, _)| self.extra[*i])
                .filter_map(|(i, p)| p.map(|r| (i + 4, r))),
        );
        cards.sort_by_key(|(i, _)| !self.locked.get(*i).copied().unwrap_or(false));
        let overlaps = |a: Rect, b: Rect| {
            a.x + 5 < b.right()
                && b.x + 5 < a.right()
                && a.y + 5 < b.bottom()
                && b.y + 5 < a.bottom()
        };
        for &(i, r) in &cards {
            let mut next = r;
            if !self.locked.get(i).copied().unwrap_or(false) {
                let work = work_for(r);
                let base = layout.snap_widget(i, r, work);
                let step = self.grid_step;
                for (dx, dy) in [(0, 0), (0, step), (0, -step), (step, 0), (-step, 0)] {
                    let t = layout.avoid(
                        i,
                        Rect::new(base.x + dx, base.y + dy, r.w, r.h).fit(work),
                        work,
                    );
                    if !placed
                        .iter()
                        .any(|&(old, new)| overlaps(t, new) && !overlaps(r, old))
                    {
                        next = t;
                        break;
                    }
                }
            }
            if i < 4 {
                self.panels[i] = next
            } else {
                self.extra_pos[i - 4] = Some(next)
            }
            placed.push((r, next));
        }
    }
    pub fn resize(&mut self, scale: i32, area: Rect, align: bool, work_for: impl Fn(Rect) -> Rect) {
        if !align {
            self.recover_cards(area, &work_for);
            // Rebuilding a small, individually sized widget at global scale
            // first would clamp it to an edge even if it already fits.
            if self.widget_scale[..3].iter().any(|&v| v != 0) {
                self.scale = scale;
                self.arrange_cards(area, work_for);
                return;
            }
        }
        let areas = if align || self.panels.iter().all(|r| r.fit(area) == *r) {
            [area; 4]
        } else {
            self.panels
                .map(|r| if r.fit(area) == r { area } else { work_for(r) })
        };
        self.resize_in(scale, areas, align);
        self.arrange_cards(area, work_for);
    }
    fn resize_in(&mut self, scale: i32, areas: [Rect; 4], align: bool) {
        let area = areas[0];
        let first = self.panels[0];
        let step = first.h - (self.scale * 3 + 50) / 100;
        let paired = self.panels[..3].iter().enumerate().all(|(i, r)| {
            r.x == first.x - (i / 2) as i32 * first.w && r.y == first.y + (i % 2) as i32 * step
        });
        let together = areas[..3].iter().all(|a| *a == area)
            && (paired
                || align
                || self.panels[..3]
                    .iter()
                    .enumerate()
                    .all(|(i, r)| r.x == first.x && r.y == first.y + i as i32 * step));
        self.scale = scale;
        let w = (412 * scale + 50) / 100;
        let h = (154 * scale + 50) / 100;
        let step = h - (scale * 3 + 50) / 100;
        let mut x = first.x;
        let mut y = first.y;
        if align || first.right() >= area.right() - 2 {
            x = area.right() - w
        }
        if align {
            y = area.y
        }
        let rows = if h + 2 * step > area.h && 2 * w <= area.w {
            2
        } else {
            3
        };
        if rows == 2 {
            x = x.max(area.x + w);
        }
        y = y.min(area.bottom() - h - (rows - 1) * step).max(area.y);
        for (i, r) in self.panels.iter_mut().enumerate() {
            let area = areas[i];
            let (left, top) = if together {
                (x - (i as i32 / rows) * w, y + (i as i32 % rows) * step)
            } else {
                (
                    if r.right() >= area.right() - 2 {
                        area.right() - w
                    } else {
                        r.x
                    },
                    if r.bottom() >= area.bottom() - 2 {
                        area.bottom() - h
                    } else {
                        r.y
                    },
                )
            };
            *r = Rect::new(left, top, w, h).fit(area);
        }
    }
}
