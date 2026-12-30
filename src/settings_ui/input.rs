//! Mouse and keyboard dispatch, including modal editors and drag gestures.
use super::*;

impl Center {
    pub(crate) fn character(&mut self, code: u32) {
        let Some(v) = self.view.as_mut() else {
            return;
        };
        let Some(c) = char::from_u32(code).filter(|c| !c.is_control()) else {
            return;
        };
        if let Some(city) = &mut v.session.city {
            city.push(c);
            self.last = None;
            return;
        }
        if let Some(server) = &mut v.session.server {
            server.push(c);
            self.last = None;
            return;
        }
        if v.session.dialog.is_some() || !v.search.open && !c.is_alphanumeric() {
            return;
        }
        if !v.search.open {
            v.search.start(false);
        }
        v.search.push(c);
        self.last = None;
    }
    pub(crate) fn down(&mut self, p: POINT, cfg: &Settings) {
        let Some(v) = self.view.as_mut() else {
            return;
        };
        if v.session.city.is_some()
            || v.session.server.is_some()
            || v.search.open
            || v.session.dialog.is_some()
        {
            return;
        }
        let (x, y) = local(self.rect, p);
        v.wake = Instant::now();
        if hit(x, y, &[]) == Some(Hit::Try) {
            self.trying = self.window.present(self.rect, 0);
            return;
        }
        if v.tab == wallpapers::TAB {
            if v.wallpapers.down(x, y) {
                self.last = None;
            }
            return;
        }
        if v.compare.is_some() && (756..1168).contains(&x) && (86..236).contains(&y) {
            v.split_drag = true;
            v.compare = Some((x - 756).clamp(0, 412));
            self.last = None;
            return;
        }
        if v.tab == 15 && layout_editor::contains(x, y) {
            if y < 430
                && unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0
                && v.session.editor.protect(cfg, x, y)
            {
                self.last = None;
                return;
            }
            if v.session.editor.motion(cfg, x, y) {
                self.last = None;
            }
            return;
        }
        if let Some(mut drag) = v.slider_at(cfg, &self.displayed, x, y) {
            drag.motion(cfg, x, area());
            v.slider = Some(drag);
            self.last = None;
        }
    }
    pub(crate) fn click(&mut self, p: POINT, cfg: &mut Settings, f: &Fonts) -> bool {
        let Some(v) = self.view.as_mut() else {
            return false;
        };
        unsafe {
            SetForegroundWindow(self.window.hwnd);
            SetFocus(self.window.hwnd);
        }
        let list = rows_for(v.tab, cfg, v.session.slot, v.session.card);
        let (x, y) = local(self.rect, p);
        v.wake = Instant::now();
        if v.session.dialog.is_some() {
            return false;
        }
        if self.trying {
            self.trying = false;
            self.window.present(self.rect, self.alpha);
            return false;
        }
        if v.session.city.is_some() {
            self.last = None;
            return city_dialog::click(&mut v.session, cfg, x, y, f);
        }
        if v.session.server.is_some() {
            self.last = None;
            return studio::server_click(&mut v.session, cfg, x, y);
        }
        if v.search.open {
            self.last = None;
            return v.search_click(cfg, x, y);
        }
        if v.tab == wallpapers::TAB && v.wallpapers.finish_drag(x) {
            self.last = None;
            return false;
        }
        if v.tab == wallpapers::TAB && x >= 209 && !matches!(hit(x, y, &[]), Some(Hit::Close)) {
            v.wallpapers.click(x, y, self.window.hwnd);
            self.last = None;
            return false;
        }
        if let Some(done) = studio::click(v, cfg, x, y) {
            self.last = None;
            return done;
        }
        if v.split_drag {
            v.split_drag = false;
            self.last = None;
            return false;
        }
        if let Some(mut drag) = v.slider.take() {
            drag.motion(cfg, x, area());
            self.last = None;
            if drag.draft != *cfg {
                v.session.remember(std::mem::replace(cfg, drag.draft));
                return true;
            }
            return false;
        }
        if v.tab == 15 && (v.session.editor.dragging() || layout_editor::contains(x, y)) {
            self.last = None;
            let old = cfg.clone();
            let changed = v.session.editor.click(cfg, x, y);
            if changed {
                v.session.remember(old);
            }
            return changed;
        }
        let changed = match v.pick(cfg, &list, x, y) {
            Some(Hit::Search | Hit::Favorites) => {
                v.search.start(x > 153);
                false
            }
            Some(Hit::Star(i)) => {
                v.session.star(cfg, list[i].1);
                true
            }
            Some(Hit::History) => v.session.undo(cfg),
            Some(Hit::Redo) => v.session.redo(cfg),
            Some(Hit::Try) => {
                v.session.message = "Удерживайте «Примерить» мышью";
                false
            }
            Some(Hit::Compare) => {
                v.compare = if v.compare.is_some() { None } else { Some(206) };
                false
            }
            Some(Hit::Turn(dir)) => {
                let tab = ORDER[dir as usize * PER_PAGE];
                v.select(tab);
                false
            }
            Some(Hit::Close) => {
                self.hide();
                return false;
            }
            Some(Hit::Tab(tab)) => {
                v.select(tab);
                false
            }
            Some(Hit::Inspect(i)) => {
                v.focus = None;
                v.inspect(&list, i);
                false
            }
            Some(Hit::Page(page)) => {
                v.session.clear();
                v.focus = None;
                v.page = page;
                false
            }
            Some(Hit::Row(i, dir)) => {
                v.focus = None;
                v.activate(cfg, &list, i, dir, area())
            }
            None => return false,
        };
        if changed {
            self.last = None;
        } else {
            self.redraw(cfg, f);
        }
        changed
    }
    pub(crate) fn key(&mut self, key: u32, cfg: &mut Settings, f: &Fonts) -> bool {
        let Some(v) = self.view.as_mut() else {
            return false;
        };
        let list = rows_for(v.tab, cfg, v.session.slot, v.session.card);
        v.wake = Instant::now();
        if v.session.city.is_some() {
            self.last = None;
            return city_dialog::key(
                &mut v.session,
                cfg,
                key as u16,
                unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0,
            );
        }
        if v.session.server.is_some() {
            self.last = None;
            return studio::server_key(&mut v.session, cfg, key as u16);
        }
        if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0 {
            match key as u16 {
                VK_Y if !v.search.open => {
                    self.last = None;
                    return v.session.redo(cfg);
                }
                VK_F => {
                    v.search.start(false);
                    self.last = None;
                    return false;
                }
                VK_Z if !v.search.open => {
                    self.last = None;
                    return v.session.undo(cfg);
                }
                _ => {}
            }
        }
        if v.session.dialog.is_some() {
            return false;
        }
        if v.search.open {
            v.search_key(cfg, key as u16);
            self.last = None;
            return false;
        }
        if v.tab == wallpapers::TAB && v.wallpapers.key(key as u16, self.window.hwnd) {
            self.last = None;
            return false;
        }
        let mut changed = false;
        match key as u16 {
            VK_ESCAPE => {
                self.hide();
                return false;
            }
            VK_TAB | VK_NEXT | VK_PRIOR => {
                let backwards = key == VK_PRIOR as u32
                    || (key == VK_TAB as u32 && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0);
                v.select(cycle(&ORDER, v.tab, if backwards { -1 } else { 1 }));
            }
            VK_F6 => {
                v.next_page(cfg, &list);
                v.focus = if v.details(cfg, &list).is_empty() {
                    None
                } else {
                    Some(list.len())
                };
            }
            VK_DOWN | VK_UP => {
                let down = key == VK_DOWN as u32;
                let len = list.len() + v.details(cfg, &list).len();
                let next = match v.focus {
                    None if down => 0,
                    None => len - 1,
                    Some(i) => (i + if down { 1 } else { len - 1 }) % len,
                };
                if next < list.len() {
                    v.inspect(&list, next);
                }
                v.focus = Some(next);
            }
            VK_LEFT | VK_RIGHT | VK_RETURN | VK_SPACE => {
                let i = v.focus.unwrap_or(v.selected);
                let details = v.details(cfg, &list);
                if let Some(item) = list.iter().chain(&details).nth(i) {
                    v.focus = Some(i);
                    if matches!(item.2, Control::Step(_))
                        || matches!(key as u16, VK_RETURN | VK_SPACE)
                    {
                        changed = v.activate(
                            cfg,
                            &list,
                            i,
                            if key == VK_LEFT as u32 { -1 } else { 1 },
                            area(),
                        );
                    }
                }
            }
            _ => return false,
        }
        if changed {
            self.last = None;
        } else {
            self.redraw(cfg, f);
        }
        changed
    }
}
