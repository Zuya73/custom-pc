//! Geometry shared by the desktop and the settings layout editor.
use super::{Rect, Settings};
impl Settings {
    fn present_card(&self, i: usize) -> bool {
        if i < 4 {
            !self.hidden[i]
        } else {
            self.extra[i - 4]
        }
    }
    fn card_rect(&self, i: usize) -> Option<Rect> {
        if i < 4 {
            Some(self.panels[i])
        } else {
            self.extra_pos[i - 4]
        }
    }
    fn put_card(&mut self, i: usize, r: Rect) {
        if i < 4 {
            self.panels[i] = r
        } else {
            self.extra_pos[i - 4] = Some(r)
        }
    }
    pub fn card_scale(&self, i: usize) -> i32 {
        let first = if self.column[i] {
            (0..19).find(|&j| self.column[j] && self.present_card(j))
        } else if self.stacks[i] != 0 {
            (0..19).find(|&j| {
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
    // A tall column wraps beside itself and remains one draggable group.
    fn arrange_column(&mut self, anchor: usize, target: Rect, area: Rect) {
        let mut ids = [0usize; 19];
        let mut len = 0;
        for i in 0..19 {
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
        let rows = (area.h / h).max(1).min(len as i32);
        let cols = (len as i32 + rows - 1) / rows;
        let x = target.x + (k as i32 / rows) * (w + 5);
        let y = target.y - (k as i32 % rows) * h;
        let left = (area.x + (cols - 1) * (w + 5)).min((area.right() - w).max(area.x));
        let x = x.clamp(left, (area.right() - w).max(left));
        let y = y.clamp(area.y, (area.bottom() - rows * h).max(area.y));
        for (n, &i) in ids.iter().enumerate() {
            let n = n as i32;
            self.put_card(
                i,
                Rect::new(x - n / rows * (w + 5), y + n % rows * h, w, h).fit(area),
            );
        }
    }
    pub fn move_card(&mut self, i: usize, target: Rect, area: Rect) {
        if i >= 19 {
            return;
        }
        let (w, h) = self.card_size(i);
        let r = Rect::new(target.x, target.y, w, h).fit(area);
        self.put_card(i, r);
        if self.column[i] {
            self.arrange_column(i, r, area)
        } else if self.stacks[i] != 0 {
            for j in 0..19 {
                if !self.column[j] && self.stacks[j] == self.stacks[i] && self.present_card(j) {
                    self.put_card(j, r)
                }
            }
        }
    }
    pub fn arrange_cards(&mut self, area: Rect) {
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
        let mut anchor = None;
        for i in 0..19 {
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
                crate::layer::work_for(old)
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
            let a = if r.fit(area) == r {
                area
            } else {
                crate::layer::work_for(r)
            };
            self.arrange_column(i, r, a);
        }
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
        for j in 0..19 {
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
    fn drag_middle_wrap_and_clamp() {
        let a = Rect::new(-1920, 0, 1920, 640);
        let mut cfg = Settings::new(a);
        cfg.extra[0] = true;
        cfg.column[..5].fill(true);
        cfg.widget_scale[0] = 125;
        cfg.arrange_cards(a);
        cfg.move_card(1, Rect::new(-900, 222, 412, 154), a);
        assert_eq!(cfg.panels[1].y, 222);
        assert_eq!(cfg.panels[1].w, 515);
        assert_eq!(cfg.column_edges(1), (true, true));
        assert_eq!(cfg.column_edges(2), (true, false));
        assert!(cfg.panels[3].right() < cfg.panels[0].x);
        let fourth = cfg.extra_pos[0].unwrap();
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
        cfg.arrange_cards(a);
        assert_eq!(cfg.panels[0].w, 412);
        assert_eq!(cfg.panels[1].w, 330);
        assert_eq!(cfg.panels[1].right(), a.right());
        assert_eq!(cfg.panels[2].y, cfg.panels[1].bottom() - 3);
        cfg.widget_scale[1] = 0;
        cfg.arrange_cards(a);
        assert_eq!(cfg.panels[1].w, 412);
        assert_eq!(cfg.panels[2].y, cfg.panels[1].bottom() - 3);
    }
}
