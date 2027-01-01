use super::*;
impl Launcher {
    pub fn key(&mut self, vk: u32) -> bool {
        if self.creating.is_some() {
            self.edit_folder(vk);
            return false;
        }
        if self.confirm.is_some() {
            self.dirty = true;
            match vk {
                0x1b | 8 => self.confirm = None,
                9 => self.approve = !self.approve,
                0x25 => self.approve = false,
                0x27 => self.approve = true,
                0x0d => return self.resolve_power(self.approve),
                _ => {}
            }
            return false;
        }
        if self.favorites {
            self.dirty = true;
            match vk {
                0x1b | 8 => self.favorites = false,
                0x26 => self.favorite_index = self.favorite_index.saturating_sub(1),
                // At capacity the last row is a hint, not an "Add folder" action.
                0x28 => {
                    self.favorite_index = (self.favorite_index + 1)
                        .min(self.dirs.len())
                        .min(MAX_FAVORITES - 1)
                }
                0x0d => return self.favorite_open(self.favorite_index),
                _ => {}
            }
            return false;
        }
        if let Some(i) = self.power {
            self.dirty = true;
            match vk {
                0x1b => self.power = None,
                0x26 => self.power = Some((i + 2) % 3),
                0x28 => self.power = Some((i + 1) % 3),
                0x0d => return self.invoke_power(i),
                _ => {}
            }
            return false;
        }
        if vk == 0x0d && self.answer.is_some() {
            self.copy_answer();
            return false;
        }
        let last = self.results.len().saturating_sub(1);
        self.failed = false;
        match vk {
            8 | 0x1b if self.query.is_empty() && !matches!(self.view, View::All) => {
                self.switch_folders()
            }
            0x1b => return true,
            0x0d => return self.launch(self.selected),
            8 => {
                self.query.pop();
                self.filter()
            }
            0x21 => self.page(-1),
            0x22 => self.page(1),
            0x24 => self.selected = 0,
            0x23 => self.selected = last,
            0x25 => self.selected = self.selected.saturating_sub(1),
            0x27 => self.selected = (self.selected + 1).min(last),
            0x26 => self.selected = self.selected.saturating_sub(2),
            0x28 => self.selected = (self.selected + 2).min(last),
            _ => return false,
        }
        self.dirty = true;
        false
    }
    pub fn character(&mut self, ch: char) {
        if let Some((_, s)) = &mut self.creating {
            if !ch.is_control() && s.chars().count() < 26 {
                s.push(ch);
                self.failed = false;
                self.dirty = true;
            }
            return;
        }
        if !self.favorites
            && self.confirm.is_none()
            && self.power.is_none()
            && !ch.is_control()
            && self.query.chars().count() < 96
        {
            self.focus = true;
            self.query.push(ch);
            self.filter();
        }
    }
    pub(super) fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| within(*r, (x, y)))
            .map(|(h, _)| *h)
    }
    pub fn entry(&self, x: i32, y: i32) -> Option<&Path> {
        if self.commands() {
            return None;
        }
        if self.query.is_empty() && matches!(self.view, View::Folders) {
            return None;
        }
        if let Some(Hit::Item(i)) = self.hit(x, y) {
            return Some(&self.entries[*self.results.get(i)?].path);
        }
        None
    }
    pub fn drag_state(&mut self, active: bool) {
        if self.dragging != active {
            self.dirty = true;
            self.dragging = active;
        }
    }
    pub fn group_at(&self, x: i32, y: i32) -> Option<usize> {
        if let Some(Hit::Group(idx)) = self.hit(x, y) {
            Some(idx)
        } else {
            None
        }
    }
    pub fn after_drop(&mut self, group: usize, index: usize, apps: &[App]) {
        self.select_group(group);
        self.pins = apps
            .iter()
            .take(index)
            .filter(|a| group == 0 || dock_apps::groups::group(a) == group)
            .count()
            / self.columns;
        self.hits.clear();
    }
    pub fn pin(&self, x: i32, y: i32) -> Option<usize> {
        if let Some(Hit::Pin(i)) = self.hit(x, y) {
            Some(i)
        } else {
            None
        }
    }
    pub fn press(&mut self, x: i32, y: i32) {
        self.pressed = self.hit(x, y);
    }
    pub fn release(&mut self) {
        self.pressed = None;
    }
    pub fn click(&mut self, x: i32, y: i32, apps: &[App]) -> bool {
        self.dirty = true;
        let hit = self.hit(x, y);
        // A wheel event, a new index or the folder picker may have changed
        // the list between mouse-down and mouse-up.
        let pressed = self.pressed.take();
        if pressed != hit
            && (pressed.is_some()
                || matches!(
                    hit,
                    Some(
                        Hit::Item(_)
                            | Hit::Favorite(_)
                            | Hit::RemoveFavorite(_)
                            | Hit::AddFolder
                            | Hit::ConfirmPower(true)
                    )
                ))
        {
            return false;
        }
        self.failed = false;
        match hit {
            Some(Hit::FolderDialog(ok)) => self.edit_folder(if ok { 13 } else { 27 }),
            Some(Hit::ConfirmPower(yes)) => return self.resolve_power(yes),
            Some(Hit::Folders) => self.switch_folders(),
            Some(Hit::Dismiss) => {
                self.power = None;
                self.confirm = None;
                self.favorites = false;
                self.hits.clear();
            }
            Some(Hit::Favorite(i)) => return self.favorite_open(i),
            Some(Hit::AddFolder) => return self.favorite_open(self.dirs.len()),
            Some(Hit::RemoveFavorite(i)) => {
                self.remove_favorite(i);
            }
            Some(Hit::Answer) => self.copy_answer(),
            Some(Hit::Power) => self.power = Some(0),
            Some(Hit::PowerAction(i)) => return self.invoke_power(i),
            Some(Hit::Delay(0)) => {
                cancel_timer();
                self.power = None;
                self.hits.clear();
            }
            Some(Hit::Delay(m)) => {
                if self.power.is_some() && matches!(m, 15 | 30 | 60) {
                    self.confirm_power(30);
                    self.delay = m;
                }
            }
            Some(Hit::Center) => {
                crate::events::open_center();
                return true;
            }
            Some(Hit::Quick(0)) if self.commands() => {
                self.query.clear();
                self.filter()
            }
            Some(Hit::Quick(0)) if !self.query.trim().is_empty() => {
                crate::search::files(&self.query);
                return true;
            }
            Some(Hit::Quick(0)) => {
                self.load_dirs();
                self.favorites = true;
                self.favorite_index = 0;
            }
            Some(Hit::Search) => self.focus = true,
            Some(Hit::Close) => return true,
            Some(Hit::Clear) => {
                self.query.clear();
                self.filter()
            }
            Some(Hit::Group(i)) => self.select_group(i),
            Some(Hit::Pin(i)) => {
                if let Some(app) = apps.get(i) {
                    dock_apps::activate(app);
                    return true;
                }
            }
            Some(Hit::Pins(delta)) => {
                self.hits.clear();
                self.pins = self
                    .pins
                    .saturating_add_signed(delta as isize)
                    .min(apps.len().saturating_sub(1) / self.columns)
            }
            Some(Hit::Page(delta)) => self.page(delta),
            Some(Hit::Item(i)) => return self.launch(i),
            Some(Hit::Quick(i)) => {
                self.failed = !quick(i);
                return !self.failed;
            }
            None => {}
        }
        false
    }
}
