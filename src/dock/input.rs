use super::*;

// A focus change (e.g. the secure desktop) can swallow the mouse-up
// message. A short grace period lets a queued, normal click run first.
fn missed_release(since: &mut Option<Instant>, down: bool, now: Instant) -> bool {
    if down {
        *since = None;
        return false;
    }
    now.saturating_duration_since(*since.get_or_insert(now)) >= Duration::from_millis(150)
}

#[test]
fn drag_recovery_waits_for_a_continuous_release() {
    let mut since = None;
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    assert!(!missed_release(&mut since, false, at(0)));
    assert!(!missed_release(&mut since, false, at(80)));
    assert!(!missed_release(&mut since, true, at(120)));
    assert!(!missed_release(&mut since, true, at(1600)));
    assert!(!missed_release(&mut since, false, at(1700)));
    assert!(missed_release(&mut since, false, at(1860)));
}

impl Dock {
    pub(super) fn recover_grab(&mut self, now: Instant) {
        if self.grab.is_none() {
            return;
        }
        let held = unsafe {
            let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                VK_RBUTTON
            } else {
                VK_LBUTTON
            };
            GetAsyncKeyState(button as i32) < 0
        };
        if missed_release(&mut self.released_since, held, now) {
            self.up();
            self.polled = now;
            self.dirty = true;
            self.menu_dirty = true;
        }
    }
    pub fn key(&mut self, h: HWND, key: u32, wheel_pos: Option<POINT>) {
        if self.deck.owns(h) {
            match key {
                27 => self.deck.hide(),
                0x21 | 0x22 => self.deck.scroll(key == 0x21),
                _ => {}
            }
            return;
        }
        if self.preview.owns(h) {
            if key == 27 {
                self.preview.hide();
                self.tip.hide();
            } else if matches!(key, 0x21 | 0x22) {
                self.preview.cycle(key == 0x21);
            }
            return;
        }
        if self.overflow.owns(h) {
            self.overflow.key(key);
            return;
        }
        if self.geo.wheel
            && self.is_bar(h)
            && self.enabled
            && self.grab.is_none()
            && matches!(key, 0x21 | 0x22)
        {
            if let Some(Hit::Dock(i)) = self.layout.hit(wheel_pos.unwrap_or_else(cursor)) {
                if let Some(a) = i.checked_sub(2).and_then(|j| self.apps.list().get(j)) {
                    self.preview.hide();
                    self.tip.hide();
                    self.shown_tip = false;
                    self.hov_time = Instant::now();
                    a.cycle_window(key == 0x21);
                    self.polled = Instant::now();
                }
                return;
            }
        }
        if self.flyout.owns(h) && key == 27 {
            self.flyout.hide();
            return;
        }
        if matches!(key, 0x21 | 0x22)
            && (self.flyout.owns(h)
                || self.is_bar(h)
                    && self.layout.hit(wheel_pos.unwrap_or_else(cursor)) == Some(Hit::Tray(2)))
        {
            if self.is_bar(h) && !self.flyout.owns(h) {
                self.flyout.ensure_volume();
            }
            self.flyout.wheel(key == 0x21);
            return;
        }
        if self.open && self.is_menu(h) && self.launcher.key(key) {
            self.close()
        }
    }
    pub fn character(&mut self, h: HWND, ch: char) {
        if self.open && self.is_menu(h) && !ch.is_control() {
            self.launcher.character(ch)
        }
    }
    fn slot(&self, h: HWND, p: POINT) -> Option<usize> {
        if self.is_bar(h) {
            if let Some(Hit::Dock(i)) = self.layout.hit(p) {
                return i.checked_sub(2);
            }
        } else if self.is_menu(h) && self.open {
            let r = bounds(h)?;
            let (x, y) = menu_point(r, p);
            return self.launcher.pin(x, y);
        }
        None
    }
    pub fn tray_press(&mut self, h: HWND, p: POINT, right: bool) {
        if self.overflow.owns(h) {
            self.overflow.press(p, right)
        } else if self.overflow.visible()
            && !(self.is_bar(h) && self.layout.hit(p) == Some(Hit::Tray(0)))
        {
            self.overflow.hide();
        }
    }
    pub fn down(&mut self, h: HWND, p: POINT) {
        if self.deck.owns(h) {
            self.deck.down(h, p);
            return;
        }
        if self.preview.owns(h) {
            self.preview.down(p);
            return;
        }
        if self.is_menu(h) && self.open {
            if let Some(r) = bounds(h) {
                let (x, y) = menu_point(r, p);
                self.launcher.press(x, y);
            }
        }
        self.flyout.down(h, p);
        if self.enabled && self.is_bar(h) {
            if let Some(Hit::Dock(i)) = self.layout.hit(p) {
                self.motion.press(Some(i));
                self.dirty = true;
            }
        }
        if !self.enabled {
            return;
        }
        if let Some(i) = self.slot(h, p) {
            self.released_since = None;
            self.original_slot = i;
            self.grab = Some((h, i, false));
            if self.open {
                self.launcher.drag_state(true);
            }
            unsafe {
                SetCapture(h);
            }
            self.preview.hide();
            self.tip.hide();
            self.shown_tip = false;
        }
    }
    pub fn drag(&mut self, p: POINT) {
        self.deck.drag(p, self.layout.bar);
        self.flyout.drag(p);
        if let Some((h, from, _)) = self.grab {
            if let Some(to) = self.slot(h, p).filter(|to| *to != from) {
                self.apps.reorder(from, to);
                self.motion.reorder(from, to, self.layout.count);
                self.grab = Some((h, to, true));
                self.dirty = true;
                self.menu_dirty = true;
            }
        }
    }
    pub fn up(&mut self) {
        self.released_since = None;
        self.deck.up();
        self.motion.press(None);
        self.launcher.release();
        self.launcher.drag_state(false);
        self.preview.up();
        self.flyout.up();
        if let Some((h, to, changed)) = self.grab.take() {
            if changed && !self.apps.save_order(self.original_slot, to) {
                self.motion.icons_changed();
                self.dirty = true;
                self.menu_dirty = true;
            }
            self.hov_time = Instant::now();
            if unsafe { GetCapture() } == h {
                unsafe {
                    ReleaseCapture();
                }
            }
        }
    }
    pub fn click(&mut self, h: HWND, p: POINT, fonts: &Fonts) {
        if self.deck.owns(h) {
            self.deck_click(p);
            self.dirty = true;
            return;
        }
        if self.preview.owns(h) {
            if let Some(Hit::Dock(i)) = self.hover {
                if let Some(app) = i.checked_sub(2).and_then(|i| self.apps.list().get(i)) {
                    if self.preview.click(p, app) {
                        self.notify("Windows не приняла запрос на закрытие окна");
                    }
                }
            }
            return;
        }
        if self.overflow.owns(h) {
            self.overflow.click(p, false);
            return;
        }
        if !self.is_bar(h) || self.layout.hit(p) != Some(Hit::Tray(0)) {
            self.overflow.hide();
        }
        if let Some((owner, i, moved)) = self.grab {
            if owner == h {
                let target = self.layout.hit(p);
                if matches!(target, Some(Hit::Shelf(_))) || self.deck.group(p).is_some() {
                    if let Some(app) = self.apps.list().get(i) {
                        if let Some(Hit::Shelf(fav)) = target {
                            if let Some(path) = dock_apps::personal::place(app, fav) {
                                if app.pinned() || self.apps.try_pin(&path, false) {
                                    crate::feedback::play(crate::feedback::Cue::Tap);
                                }
                            } else {
                                self.notify("Не удалось закрепить приложение")
                            }
                        } else if let Some(g) = self.deck.group(p) {
                            dock_apps::groups::assign(app, g);
                        }
                    }
                    if moved {
                        self.apps.reorder(i, self.original_slot)
                    }
                    self.grab = Some((h, self.original_slot, false));
                    self.motion.icons_changed();
                    self.dirty = true;
                    self.menu_dirty = true;
                    self.polled = Instant::now();
                    self.up();
                    self.deck.hide();
                    return;
                }
            }
            if self.open && owner == h {
                if let Some(group) = bounds(self.menu.hwnd).and_then(|r| {
                    let (x, y) = menu_point(r, p);
                    self.launcher.group_at(x, y)
                }) {
                    let saved = self
                        .apps
                        .list()
                        .get(i)
                        .is_some_and(|app| dock_apps::groups::assign(app, group));
                    if moved {
                        self.apps.reorder(i, self.original_slot);
                        self.grab = Some((h, self.original_slot, false));
                        self.motion.icons_changed();
                        self.dirty = true;
                    }
                    if saved {
                        self.launcher
                            .after_drop(group, self.original_slot, self.apps.list());
                        crate::feedback::play(crate::feedback::Cue::Tap);
                    } else {
                        self.notify("Не удалось сохранить группу");
                    }
                    self.menu_dirty = true;
                    self.up();
                    return;
                }
            }
            if owner != h || moved || self.slot(h, p) != Some(i) {
                return;
            }
            // Click is dispatched before Up. Release our drag capture before
            // another process can take focus or present a modal dialog.
            self.up();
        }
        if self.flyout.owns(h) {
            self.flyout.click(p);
            return;
        }
        if !matches!(self.layout.hit(p), Some(Hit::Tray(1..=5))) {
            self.flyout.hide();
        }
        if self.is_menu(h) && self.open {
            let r = bounds(h).unwrap_or_else(|| self.layout.menu());
            let (x, y) = menu_point(r, p);
            if let Some(i) = self.launcher.pin(x, y) {
                self.motion.launch(i + 2);
                if let Some(a) = self.apps.list().get(i) {
                    self.flight
                        .start(a, p, self.layout.bar, self.effects && self.geo.launch)
                }
            }
            if self.launcher.click(x, y, self.apps.list()) {
                self.close()
            }
            self.menu_dirty = true;
            return;
        }
        if !self.is_bar(h) || !self.enabled {
            return;
        }
        let hit = self.layout.hit(p);
        if self.deck.mode() == Some(false) && !matches!(hit, Some(Hit::Shelf(_))) {
            self.deck.hide();
            self.dirty = true;
        }
        if let Some(Hit::Dock(i @ 0..=1)) = hit {
            self.toggle(i == 1, fonts);
            return;
        }
        self.close();
        match hit {
            Some(Hit::Shelf(fav)) => self.deck_show(fav),
            Some(Hit::Weather) => open(
                self.weather
                    .as_ref()
                    .map_or(crate::weather::URL, |w| w.url.as_str()),
            ),
            Some(Hit::Dock(i)) => {
                if let Some(app) = self.apps.list().get(i - 2) {
                    self.motion.launch(i);
                    self.flight
                        .start(app, p, self.layout.bar, self.effects && self.geo.launch);
                    dock_apps::activate(app)
                }
            }
            Some(Hit::Tray(0)) => {
                self.overflow.toggle();
                self.preview.hide();
                self.tip.hide();
                self.shown_tip = false;
            }
            Some(Hit::Tray(k @ (1..=5))) => {
                self.preview.hide();
                self.tip.hide();
                self.shown_tip = false;
                self.flyout.toggle(if k == 5 { 6 } else { k });
            }

            _ => {}
        }
    }
    pub fn context(&mut self, h: HWND, p: POINT) -> bool {
        if self.deck.owns(h) {
            self.deck_context(p);
            return true;
        }
        if self.preview.owns(h) {
            let target = self
                .preview_app()
                .and_then(|a| a.preview_target(self.preview.target(p, a)?));
            self.preview.hide();
            self.tip.hide();
            if let Some(a) = target {
                if let Some((path, pinned)) = dock_apps::context(&a, self.bar.hwnd, p) {
                    self.apps.toggle_pin(&path, pinned);
                }
            }
            return true;
        }
        if self.overflow.owns(h) {
            self.overflow.click(p, true);
            return true;
        }
        self.overflow.hide();
        if self.is_menu(h) && self.open {
            self.menu_dirty = true;
            if let Some(r) = bounds(h) {
                let (x, y) = menu_point(r, p);
                if let Some(idx) = self.launcher.group_at(x, y) {
                    self.launcher.select_group(idx);
                    crate::events::set_dock_group(idx);
                    crate::feedback::play(crate::feedback::Cue::Tap);
                } else if let Some(path) = self.launcher.entry(x, y) {
                    self.launcher.manage(path.to_owned(), h, p, &mut self.apps);
                } else if let Some(i) = self.slot(h, p) {
                    if let Some(app) = self.apps.list().get(i) {
                        if let Some((path, pinned)) = dock_apps::context(app, h, p) {
                            self.apps.toggle_pin(&path, pinned);
                        }
                    }
                }
            }
            return true;
        }
        if self.flyout.owns(h) {
            return true;
        }
        self.flyout.hide();
        if !self.is_bar(h) {
            return false;
        }
        self.close();
        self.preview.hide();
        self.tip.hide();
        self.shown_tip = false;
        if let Some(Hit::Dock(i)) = self.layout.hit(p) {
            if i >= 2 {
                if let Some(app) = self.apps.list().get(i - 2) {
                    if let Some((path, pinned)) = dock_apps::context(app, h, p) {
                        self.apps.toggle_pin(&path, pinned);
                    }
                    return true;
                }
            }
        }
        false
    }
}
impl Dock {
    pub fn files(&mut self, h: HWND, p: POINT, files: Vec<std::path::PathBuf>) {
        let menu = self.is_menu(h) && self.open;
        let app = self.slot(h, p).and_then(|i| self.apps.list().get(i));
        if (!menu && app.is_none()) || files.is_empty() {
            return;
        }
        if self.pending_drop.is_some() {
            self.notify("Предыдущий файл ещё открывается");
            return;
        }
        self.pending_drop = dock_apps::start_drop(app, menu, files);
        if self.pending_drop.is_none() {
            self.notify("Не удалось обработать перетаскивание");
        }
    }
}
