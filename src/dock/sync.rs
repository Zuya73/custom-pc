use super::*;
// None means hidden. A visible chip without a forecast still opens the automatic location page.
// Compare the name on each tick, including when two cities have identical observations.
pub(super) fn sync_weather(
    chip: &mut Option<art::WeatherChip>,
    enabled: bool,
    forecast: Option<&Forecast>,
    refresh: bool,
) -> bool {
    if !enabled {
        return chip.take().is_some();
    }
    if !refresh
        && chip.as_ref().is_some_and(|prev| {
            prev.temp == forecast.map(|f| f.temp)
                && prev.city == forecast.map_or("", |f| f.city.trim())
                && prev.cached == forecast.is_some_and(|f| f.from_cache)
                && prev.condition == forecast.map_or("", |f| f.condition.as_str())
        })
    {
        return false;
    }
    let next = art::WeatherChip::from_forecast(forecast);
    if chip.as_ref() == Some(&next) {
        return false;
    }
    *chip = Some(next);
    true
}

pub(super) fn same_tip(
    hover: Option<Hit>,
    old: &[dock_apps::App],
    next: &[dock_apps::App],
) -> bool {
    let Some(Hit::Dock(i @ 2..)) = hover else {
        return hover.is_some();
    };
    old.get(i - 2)
        .zip(next.get(i - 2))
        .is_some_and(|(a, b)| a.same_slot(b) && a.name == b.name && a.running == b.running)
}
impl Dock {
    pub fn tick(&mut self, forecast: Option<&Forecast>) -> Option<Rect> {
        self.tick_on(find("Shell_TrayWnd"), forecast)
    }
    pub(super) fn tick_on(&mut self, shell: HWND, forecast: Option<&Forecast>) -> Option<Rect> {
        crate::launcher::check_timer(Instant::now());
        self.launcher.poll_picker();
        if let Some(ok) = dock_apps::personal::poll() {
            self.polled = Instant::now();
            if !ok {
                self.notify("Не удалось загрузить значок PNG или ICO")
            }
        }
        if let Some(rx) = &self.pending_drop {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                result => {
                    self.pending_drop = None;
                    use dock_apps::DropResult;
                    match result {
                        Ok(DropResult::Opened) => crate::feedback::play(crate::feedback::Cue::Tap),
                        Ok(DropResult::Favorites(dirs)) => self.launcher.add_favorites(dirs),
                        Ok(DropResult::Unsupported) => {
                            self.notify("Выберите документы одного типа и подходящее приложение")
                        }
                        _ => self.notify("Не удалось открыть файлы в выбранном приложении"),
                    }
                }
            }
        }
        // Handle values can be reused before the next poll after Explorer restarts.
        let mut shell_pid = 0;
        if !shell.is_null() {
            unsafe {
                GetWindowThreadProcessId(shell, &mut shell_pid);
            }
        }
        let replaced = self.host != shell || self.host_pid != shell_pid;
        if replaced {
            if self.host_pid != 0 {
                self.apps.explorer_changed();
            }
            self.up();
            self.overflow.reset();
            self.expanded = false;
            self.flight.hide();
            self.hover = None;
            self.hov_time = Instant::now();
            self.polled = Instant::now();
            self.windows = None;
        }
        self.host = shell;
        self.host_pid = shell_pid;
        let shell_bounds = bounds(shell);
        let monitor = shell_bounds
            .map(|r| monitor_rect(r, true))
            .unwrap_or_else(screen);
        if unsafe { IsWindow(self.bar.hwnd) } == 0 {
            self.bar = drop_bar(shell != find("Shell_TrayWnd"));
            self.raster = Default::default();
            self.dirty = true;
        }
        let active = unsafe { GetForegroundWindow() };
        let Some(bar) = shell_bounds.filter(|r| {
            visible(shell)
                && r.x == monitor.x
                && r.w == monitor.w
                && r.bottom() == monitor.bottom()
                && Layout::supported(Rect::new(0, r.y - monitor.y, r.w, r.h))
                && !crate::shell::fullscreen_on(active, monitor)
        }) else {
            // Do not tear down the sound flyout explicitly requested via the OSD.
            if self.enabled {
                self.hide();
            }
            return None;
        };
        let n = Instant::now();
        let reset =
            replaced || !self.enabled || self.layout.bar != bar || self.layout.geo != self.geo;
        if reset {
            self.motion.configure(self.geo.pitch, self.geo.height);
            self.motion.zoom = self.geo.zoom;
            self.motion.dividers = self.geo.dividers;
            self.motion.icon_style = self.geo.icons;
            self.motion.progress = self.geo.progress;
            self.motion.counts = self.geo.counts;
            self.deck.hide();
            self.apps.second = self.geo.second;
            self.launcher.history(self.geo.history);
            self.motion.halo = self.geo.halo;
            self.launcher.columns = self.geo.columns as usize;
            self.launcher.icon_style = self.geo.icons;
            self.launcher.dock_group = self.geo.set as usize;
            self.polled = n;
            self.backdrop = None;
            if self.enabled {
                self.up();
                self.flyout.hide();
                self.preview.hide();
                self.tip.hide();
                self.shown_tip = false;
                self.menu_mouse = None;
                if self.closing {
                    self.closing = false;
                    self.menu_amount = 0.;
                    self.glass.hide();
                    self.menu.hide();
                }
            }
            self.apps
                .select(self.geo.set as usize, self.geo.limit(Layout::width(bar)));
            self.enabled = true;
            self.dirty = true;
            self.menu_dirty = true;
        }
        // While dragging we freeze the app list so slots cannot move under
        // the cursor. A lost mouse-up must never freeze it indefinitely.
        self.recover_grab(n);
        let due = n >= self.polled;
        {
            let limit = self.geo.limit(Layout::width(bar));
            if due {
                self.polled = n + Duration::from_millis(240);
                if self.grab.is_none() {
                    self.apps.request_data(limit, self.geo.progress);
                }
            }
            let mut same_label = false;
            if self.grab.is_none()
                && self.apps.update(limit, |old, next| {
                    same_label = same_tip(self.hover, old, next);
                    self.motion.replace(old, next)
                })
            {
                self.motion.icons_changed();
                let windows: Vec<_> = self
                    .apps
                    .list()
                    .iter()
                    .filter_map(|a| a.event_name())
                    .collect();
                if let Some(previous) = self.windows.replace(windows.clone()) {
                    for (id, name) in &windows {
                        if !previous.iter().any(|(old, _)| old == id) {
                            self.notify(&format!("Открыто · {name}"));
                        }
                    }
                    for (id, name) in previous {
                        if !windows.iter().any(|(new, _)| *new == id) {
                            self.notify(&format!("Закрыто · {name}"));
                        }
                    }
                }
                self.dirty = true;
                self.menu_dirty = true;
                let keep = self
                    .preview_app()
                    .is_some_and(|app| self.preview.matches(app));
                // Background progress and notification changes must not restart a visible tooltip.
                if !(keep || self.shown_tip && same_label && visible(self.tip.hwnd)) {
                    self.shown_tip = false;
                    self.preview.hide();
                    self.tip.hide();
                }
            }
        }
        if due || reset {
            self.maximized = self.geo.quiet
                && !active.is_null()
                && unsafe { IsZoomed(active) != 0 }
                && bounds(active).is_some_and(|r| monitor_rect(r, true) == monitor);
            let lang = language();
            if lang != self.language {
                self.backdrop = None;
                self.language = lang;
                self.dirty = true;
            }
        }
        // Invalidate both the backdrop and the hit target on the same frame.
        if sync_weather(&mut self.weather, self.geo.weather, forecast, due || reset) {
            self.dirty = true;
            self.backdrop = None;
            if self.hover == Some(Hit::Weather) {
                self.tip.hide();
                self.shown_tip = false;
            }
        }
        if due || reset {
            let minute = draw::local();
            if minute != self.minute {
                self.dirty = true;
                self.backdrop = None;
                self.minute = minute;
            }
        }
        let next = Layout::configured(bar, self.apps.visible(), self.geo);
        if reset || self.layout.count != next.count {
            let from = next.fit_dock_x(self.layout.dock);
            self.slide = (!reset
                && from != next.dock
                && self.layout.dock.abs_diff(next.dock) <= 88
                && self.effects
                && crate::motion::animations_enabled())
            .then_some((n, from, next.dock));
            self.layout = next;
            self.dirty = true;
        }
        self.layout.show_weather = self.weather.is_some();
        if self.open {
            if active == self.menu.hwnd {
                self.initial_focus = null_mut();
            } else if self.changed.elapsed() > Duration::from_millis(220) {
                let outside = unsafe {
                    let target = WindowFromPoint(cursor());
                    (GetAsyncKeyState(VK_LBUTTON as i32) < 0
                        || GetAsyncKeyState(VK_RBUTTON as i32) < 0)
                        && target != self.menu.hwnd
                        && target != self.bar.hwnd
                };
                if self.initial_focus.is_null()
                    || active != self.initial_focus
                    || outside
                    || unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 }
                {
                    self.close()
                }
            }
        }
        if self.open && self.launcher.tick() {
            self.menu_dirty = true;
        }
        let span = Rect::new(bar.x, bar.y - 55, bar.w, 54);
        Some(span)
    }
}
