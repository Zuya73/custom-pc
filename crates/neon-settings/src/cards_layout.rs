//! Geometry shared by the desktop and the settings layout editor.
use super::{Rect, Settings, CARD_IDS};
impl Settings {
    fn present_card(&self, i: usize) -> bool {
        if i < 4 {
            !self.hidden[i]
        } else {
            self.extra[i - 4]
        }
    }
    pub(crate) fn card_rect(&self, i: usize) -> Option<Rect> {
        if i < 4 {
            Some(self.panels[i])
        } else {
            self.extra_pos[i - 4]
        }
    }
    pub(crate) fn put_card(&mut self, i: usize, r: Rect) {
        if i < 4 {
            self.panels[i] = r
        } else {
            self.extra_pos[i - 4] = Some(r)
        }
    }
    pub fn card_scale(&self, i: usize) -> i32 {
        let first = if self.column[i] {
            CARD_IDS
                .into_iter()
                .find(|&j| self.column[j] && self.present_card(j))
        } else if self.stacks[i] != 0 {
            CARD_IDS.into_iter().find(|&j| {
                !self.column[j] && self.stacks[j] == self.stacks[i] && self.present_card(j)
            })
        } else {
            None
        };
        let custom = self.widget_scale[first.unwrap_or(i)];
        if custom == 0 {
            self.scale
        } else {
            i32::from(custom.clamp(65, 150))
        }
    }
    pub fn card_size(&self, i: usize) -> (i32, i32) {
        let s = self.card_scale(i);
        ((412 * s + 50) / 100, (154 * s + 50) / 100)
    }

    pub fn slot_available(&self, i: usize, r: Rect) -> bool {
        self.can_place(i, r, false)
    }

    fn can_place(&self, i: usize, r: Rect, moving_column: bool) -> bool {
        let seam = (self.card_scale(i) * 3 + 50) / 100;
        let overlaps = |p: Rect, margin: i32| {
            r.right() > p.x
                && p.right() > r.x
                && r.bottom() > p.y + margin
                && p.bottom() > r.y + margin
        };
        !self.protected.is_some_and(|p| overlaps(p, 0))
            && !CARD_IDS.into_iter().any(|j| {
                i != j
                    && (!moving_column || !self.column[j])
                    && self.present_card(j)
                    && self.card_rect(j).is_some_and(|p| overlaps(p, seam))
            })
    }

    // Use the persistent ID, including for main widgets leaving a stack.
    pub fn free_card_slot(&self, i: usize, area: Rect) -> Rect {
        let (w, h) = self.card_size(i);
        self.find_slot(i, area, (w, h), false).unwrap_or_else(|| {
            let step = h - (self.card_scale(i) * 3 + 50) / 100;
            Rect::new(area.x, area.y + i.saturating_sub(4) as i32 * step, w, h).fit(area)
        })
    }

    fn find_slot(
        &self,
        i: usize,
        area: Rect,
        (w, h): (i32, i32),
        moving_column: bool,
    ) -> Option<Rect> {
        let step = h - (self.card_scale(i) * 3 + 50) / 100;
        for column in 0..(area.w / w).max(1) {
            for row in 0..=(area.h - h).max(0) / step {
                let r =
                    Rect::new(area.right() - (column + 1) * w, area.y + row * step, w, h).fit(area);
                if self.can_place(i, r, moving_column) {
                    return Some(r);
                }
            }
        }
        // A free gap may lie between grid lines. Slide a candidate up and left
        // until it touches a card, a protected region or the work area edge.
        let obstacles = CARD_IDS
            .into_iter()
            .filter(|&j| j != i && self.present_card(j))
            .filter_map(|j| self.card_rect(j));
        let xs = std::iter::once(area.x)
            .chain(obstacles.clone().chain(self.protected).map(|p| p.right()));
        let ys = std::iter::once(area.y)
            .chain(obstacles.map(|p| p.bottom() - (h - step)))
            .chain(self.protected.map(|p| p.bottom()));
        for y in ys {
            for x in xs.clone() {
                let r = Rect::new(x, y, w, h);
                if r.fit(area) == r && self.can_place(i, r, moving_column) {
                    return Some(r);
                }
            }
        }
        None
    }

    // The primary work area can stay exactly the same when another display
    // disappears. Leave reachable cards alone, including intentional overlaps.
    pub fn recover_cards(&mut self, area: Rect, work_for: impl Fn(Rect) -> Rect) {
        let mut column_recovery = None;
        for i in CARD_IDS {
            let Some(r) = self.card_rect(i) else { continue };
            if r.fit(area) == r {
                continue;
            }
            let work = work_for(r);
            let mut next = r.fit(work);
            if next == r {
                continue;
            }
            if self.column[i] && self.present_card(i) {
                column_recovery.get_or_insert((i, r, work));
                continue;
            }
            if self.present_card(i) && !self.slot_available(i, next) {
                next = self.free_card_slot(i, work);
            }
            self.put_card(i, next);
        }
        if let Some((i, target, work)) = column_recovery {
            // A wrapped column is a single draggable unit. Recovering each
            // member separately would undo collision checks on the next layout.
            self.arrange_column(i, target, work, true);
        }
    }
    // A tall column wraps beside itself and remains one draggable group.
    fn arrange_column(&mut self, anchor: usize, target: Rect, area: Rect, recover: bool) {
        let mut ids = [0usize; CARD_IDS.len()];
        let mut len = 0;
        for i in CARD_IDS {
            if self.column[i] && self.present_card(i) {
                ids[len] = i;
                len += 1
            }
        }
        let ids = &ids[..len];
        let Some(k) = ids.iter().position(|v| *v == anchor) else {
            return;
        };
        let (w, h) = self.card_size(anchor);
        let gap = self.slot_gap.min(24) as i32;
        let stride = h + gap;
        let rows = ((area.h + gap) / stride).max(1).min(len as i32);
        let cols = (len as i32 + rows - 1) / rows;
        let x = target.x + (k as i32 / rows) * (w + 5);
        let y = target.y - (k as i32 % rows) * stride;
        let left = (area.x + (cols - 1) * (w + 5)).min((area.right() - w).max(area.x));
        let mut x = x.clamp(left, (area.right() - w).max(left));
        let mut y = y.clamp(area.y, (area.bottom() + gap - rows * stride).max(area.y));
        if recover {
            let width = cols * (w + 5) - 5;
            let height = rows * stride - gap;
            let bounds = Rect::new(x + w - width, y, width, height);
            if width <= area.w && height <= area.h && !self.can_place(anchor, bounds, true) {
                if let Some(slot) = self.find_slot(anchor, area, (width, height), true) {
                    x = slot.right() - w;
                    y = slot.y;
                }
            }
        }
        for (n, &i) in ids.iter().enumerate() {
            let n = n as i32;
            self.put_card(
                i,
                Rect::new(x - n / rows * (w + 5), y + n % rows * stride, w, h).fit(area),
            );
        }
    }
    pub fn move_card(&mut self, i: usize, target: Rect, area: Rect) {
        if !CARD_IDS.contains(&i) {
            return;
        }
        let (w, h) = self.card_size(i);
        let r = Rect::new(target.x, target.y, w, h).fit(area);
        self.put_card(i, r);
        if self.column[i] {
            self.arrange_column(i, r, area, false)
        } else if self.stacks[i] != 0 {
            for j in CARD_IDS {
                if !self.column[j] && self.stacks[j] == self.stacks[i] && self.present_card(j) {
                    self.put_card(j, r)
                }
            }
        }
    }
    pub fn arrange_cards(&mut self, area: Rect, work_for: impl Fn(Rect) -> Rect) {
        let standard = ((412 * self.scale + 50) / 100, (154 * self.scale + 50) / 100);
        if self.widget_scale == [0; 19]
            && self.column == [false; 19]
            && self
                .panels
                .iter()
                .chain(self.extra_pos.iter().flatten())
                .all(|r| (r.w, r.h) == standard)
        {
            return;
        }
        let before: [Option<Rect>; 19] = std::array::from_fn(|i| self.card_rect(i));
        let mut anchor = (0..3).find(|&i| self.column[i] && self.locked[i] && self.present_card(i));
        for i in CARD_IDS {
            let (w, h) = self.card_size(i);
            let existing = self.card_rect(i);
            if self.column[i] && self.present_card(i) && anchor.is_none() {
                anchor = Some(i);
                if existing.is_none() {
                    let left = (area.right() - w - self.panels[0].w - 5).max(area.x);
                    self.put_card(i, Rect::new(left, area.y, w, h));
                }
            }
            let Some(old) = existing else { continue };
            // Preserve a previously aligned vertical chain while resizing an
            // individual member. Detached positions remain independent.
            let mut adjusted = old;
            if !self.column[i] && self.present_card(i) {
                for (j, prior) in before[..i].iter().enumerate().rev() {
                    let Some(prev) = prior else { continue };
                    if self.column[j] || !self.present_card(j) {
                        continue;
                    }
                    let gap = old.y - prev.bottom();
                    if !(-5..=2).contains(&gap) || (old.right() != prev.right() && old.x != prev.x)
                    {
                        continue;
                    }
                    if let Some(new) = self.card_rect(j) {
                        adjusted.y = new.bottom() + gap;
                    }
                    break;
                }
            }
            if (old.w, old.h) == (w, h) && adjusted == old {
                continue;
            }
            let a = if old.fit(area) == old {
                area
            } else {
                work_for(old)
            };
            let x = if old.right() >= a.right() - 2 {
                a.right() - w
            } else {
                old.x
            };
            let y = if old.bottom() >= a.bottom() - 2 {
                a.bottom() - h
            } else {
                adjusted.y
            };
            self.put_card(i, Rect::new(x, y, w, h).fit(a));
        }
        if let Some(i) = anchor {
            let r = self.card_rect(i).unwrap();
            let a = if r.fit(area) == r { area } else { work_for(r) };
            self.arrange_column(i, r, a, false);
        }
    }
    pub fn can_drag(&self, i: usize, separate: bool) -> bool {
        CARD_IDS.contains(&i)
            && !(0..3).any(|j| {
                self.locked[j]
                    && (j == i
                        || !separate && self.column[i] && self.column[j]
                        || self.stacks[i] != 0 && self.stacks[j] == self.stacks[i])
            })
    }
    pub fn detach(&mut self, i: usize, separate: bool) -> bool {
        if separate && self.magnetic && self.column[i] && self.can_drag(i, true) {
            self.widget_scale[i] = self.card_scale(i) as u8;
            self.column[i] = false;
            true
        } else {
            false
        }
    }
    pub fn attach(&mut self, i: usize, work_for: impl Fn(Rect) -> Rect) -> bool {
        if !self.magnetic
            || !self.can_drag(i, false)
            || self.column[i]
            || self.stacks[i] != 0
            || !self.present_card(i)
        {
            return false;
        }
        let Some(r) = self.card_rect(i) else {
            return false;
        };
        let gap = i32::from(self.slot_gap);
        let already = self.column.iter().any(|v| *v);
        let work = work_for(r);
        let Some((j, anchor)) = CARD_IDS
            .into_iter()
            .filter(|&j| {
                j != i
                    && self.present_card(j)
                    && self.can_drag(j, false)
                    && self.stacks[j] == 0
                    && (!already || self.column[j])
            })
            .filter_map(|j| self.card_rect(j).map(|p| (j, p)))
            .filter(|&(_, p)| (r.x - p.x).abs() <= 16 || (r.right() - p.right()).abs() <= 16)
            .filter(|&(j, p)| {
                if i < j {
                    (r.bottom() + gap - p.y).abs() <= 14
                } else {
                    (p.bottom() + gap - r.y).abs() <= 14
                }
            })
            .filter(|&(_, p)| work_for(p) == work)
            .min_by_key(|&(_, p)| (r.x - p.x).abs())
        else {
            return false;
        };
        self.widget_scale[i] = self.widget_scale[j];
        self.column[i] = true;
        self.column[j] = true;
        self.arrange_column(j, anchor, work, false);
        true
    }
    pub fn column_edges(&self, i: usize) -> (bool, bool) {
        if !self.column[i] || !self.present_card(i) {
            return (false, false);
        }
        let Some(r) = self.card_rect(i) else {
            return (false, false);
        };
        let mut top = false;
        let mut bottom = false;
        for j in CARD_IDS {
            if j == i || !self.column[j] || !self.present_card(j) {
                continue;
            }
            if let Some(other) = self.card_rect(j).filter(|p| p.x == r.x && p.w == r.w) {
                top |= other.bottom() == r.y;
                bottom |= other.y == r.bottom();
            }
        }
        (top, bottom)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unplugged_column_does_not_cover_a_reachable_clock_after_reflow() {
        let area = Rect::new(0, 0, 1920, 1032);
        let secondary = Rect::new(1920, 0, 1280, 720);
        let mut cfg = Settings::new(area);
        cfg.panels[0].y = 154;
        let clock = cfg.panels[0];
        cfg.column[1..=2].fill(true);
        cfg.move_card(1, Rect::new(2100, 0, 412, 154), secondary);
        let before = cfg.panels;
        cfg.recover_cards(area, |_| secondary);
        assert_eq!(cfg.panels, before);
        cfg.recover_cards(area, |_| area);
        cfg.arrange_cards(area, |_| area);
        assert_eq!(cfg.panels[0], clock);
        assert_eq!(cfg.panels[1].x, cfg.panels[2].x);
        assert_eq!(cfg.panels[1].bottom(), cfg.panels[2].y);
        for i in 1..=2 {
            assert_eq!(cfg.panels[i].fit(area), cfg.panels[i]);
            assert!(cfg.slot_available(i, cfg.panels[i]));
        }
    }
    #[test]
    fn wrapped_column_recovers_outside_protected_strip_on_a_short_screen() {
        let area = Rect::new(0, 0, 1920, 340);
        let secondary = Rect::new(-1600, 0, 1600, 900);
        let mut cfg = Settings::new(area);
        cfg.column[..3].fill(true);
        cfg.protected = Some(Rect::new(450, 0, 250, 340));
        cfg.move_card(0, Rect::new(-1000, 0, 412, 154), secondary);
        cfg.recover_cards(area, |_| area);
        cfg.arrange_cards(area, |_| area);
        assert!(cfg.panels[2].right() < cfg.panels[0].x);
        for i in 0..3 {
            assert!(cfg.panels[i].x >= 700);
            assert_eq!(cfg.panels[i].fit(area), cfg.panels[i]);
            assert!(cfg.slot_available(i, cfg.panels[i]));
        }
    }

    #[test]
    fn narrow_desktop_uses_space_between_cards_and_protected_strip() {
        let area = Rect::new(0, 0, 1024, 600);
        let mut cfg = Settings::new(area);
        for p in &mut cfg.panels[..3] {
            p.x = 0;
        }
        cfg.protected = Some(Rect::new(850, 0, 174, 600));
        let slot = cfg.free_card_slot(4, area);
        assert_eq!(slot.fit(area), slot);
        assert!(cfg.slot_available(4, slot));
    }

    #[test]
    fn drag_middle_wrap_and_clamp() {
        let a = Rect::new(-1920, 0, 1920, 640);
        let mut cfg = Settings::new(a);
        cfg.extra[0] = true;
        cfg.column[..5].fill(true);
        cfg.widget_scale[0] = 125;
        cfg.arrange_cards(a, |_| a);
        cfg.move_card(1, Rect::new(-900, 222, 412, 154), a);
        assert_eq!(cfg.panels[1].y, 222);
        assert_eq!(cfg.panels[1].w, 515);
        assert_eq!(cfg.column_edges(1), (true, true));
        assert_eq!(cfg.column_edges(2), (true, false));
        let fourth = cfg.extra_pos[0].unwrap();
        assert!(fourth.right() < cfg.panels[0].x);
        cfg.move_card(4, Rect::new(-3000, 500, 0, 0), a);
        for p in cfg.panels {
            assert_eq!(p, p.fit(a));
        }
        assert_ne!(fourth, cfg.extra_pos[0].unwrap());
    }
    #[test]
    fn independent_sizes_preserve_right_anchor() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut cfg = Settings::new(a);
        cfg.widget_scale[1] = 80;
        cfg.arrange_cards(a, |_| a);
        assert_eq!(cfg.panels[0].w, 412);
        assert_eq!(cfg.panels[1].w, 330);
        assert_eq!(cfg.panels[1].right(), a.right());
        assert_eq!(cfg.panels[2].y, cfg.panels[1].bottom() - 3);
        cfg.widget_scale[1] = 0;
        cfg.arrange_cards(a, |_| a);
        assert_eq!(cfg.panels[1].w, 412);
        assert_eq!(cfg.panels[2].y, cfg.panels[1].bottom() - 3);
    }
}

#[test]
fn magnets_cannot_pull_widgets_across_a_display_boundary() {
    let above = Rect::new(0, -1080, 1920, 1080);
    let below = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(below);
    cfg.magnetic = true;
    cfg.panels[0] = Rect::new(60, -154, 412, 154);
    cfg.panels[1] = Rect::new(60, 0, 412, 154);
    assert!(!cfg.attach(1, |r| if r.y < 0 { above } else { below }));
    assert_eq!(cfg.panels[1].y, 0);
}

#[test]
fn magnets_locks_gap_and_detach() {
    let mut cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
    cfg.panels[0] = Rect::new(50, 50, 412, 154);
    cfg.panels[1] = Rect::new(52, 208, 412, 154);
    assert!(!cfg.attach(1, |_| Rect::new(0, 0, 1920, 1080)));
    cfg.magnetic = true;
    cfg.slot_gap = 6;
    cfg.locked[0] = true;
    assert!(!cfg.attach(1, |_| Rect::new(0, 0, 1920, 1080)));
    cfg.locked[0] = false;
    assert!(cfg.attach(1, |_| Rect::new(0, 0, 1920, 1080)));
    assert_eq!(cfg.panels[1].y, cfg.panels[0].bottom() + 6);
    assert_eq!(cfg.column_edges(1), (false, false));
    cfg.locked[0] = true;
    assert!(!cfg.can_drag(1, false));
    assert!(cfg.detach(1, true));
    assert!(!cfg.column[1]);
}
