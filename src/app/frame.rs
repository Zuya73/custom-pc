use super::*;

impl App {
    pub(super) fn tick(&mut self) {
        if let Some(rx) = &self.customize {
            match rx.try_recv() {
                Ok(Ok(s)) | Ok(Err(s)) => {
                    self.customize = None;
                    if !s.is_empty() {
                        self.toast.show(&self.fonts, &s);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.customize = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(msg) = self.profiles.poll() {
            if !msg.is_empty() {
                self.toast.show(&self.fonts, &msg)
            }
        }
        if self.normal_session && self.profiles.update(&mut self.cfg, self.area) {
            self.apply_settings();
            return;
        }
        self.extras.sync(&mut self.cfg, self.area);
        if !self.profiles.active()
            && self.scenes.tick(
                &mut self.cfg,
                Instant::now(),
                neon_platform::process::foreground_path,
            )
        {
            self.apply_settings();
            return;
        }
        if let Some(msg) = self.usb.poll(self.cfg.usb_osd && self.cfg.notifications) {
            self.notify(msg);
        }
        if let Some(msg) = self.shelf.tick(&self.fonts) {
            self.notify(msg);
        }
        if let Some(msg) = self.updater.tick(
            self.normal_session && self.cfg.release_notifications,
            self.cfg.auto_update,
        ) {
            self.notify(&msg)
        }
        let current = area();
        if self.area != current {
            self.center.reposition();
            self.area = current;
            self.cfg
                .resize(self.cfg.scale, current, false, crate::layer::work_for);
            self.repaint();
        }
        let now = draw::local();
        let selected = self.weather.select(&self.cfg.weather_city);
        let last_error = self.weather.error;
        let weather_changed = ((weather_enabled(&self.cfg) || self.weather.pending())
            && self.weather.tick())
            || selected;
        if self.weather.error == Some(Failure::City) && self.weather.error != last_error {
            self.notify("Город не найден · вставьте ссылку на прогноз");
        }
        self.center.update_status(&self.updater.status);
        self.center.diagnostics(
            [self.stats.cpu_c, self.stats.gpu_c, self.stats.ram_c],
            self.stats.cpu_source,
            self.audio.lock().unwrap().ready,
            self.weather.value.is_some() && !self.weather.offline,
        );
        self.dock.acrylic = self.cfg.acrylic;
        self.others.configure(&self.cfg);
        self.dock.configure(&self.cfg);
        self.others.sync(
            self.cfg.panel_mode == PanelMode::Custom,
            self.cfg.acrylic,
            self.weather
                .value
                .as_ref()
                .filter(|_| self.cfg.weather_on_dock()),
        );
        let paused = crate::shell::fullscreen(unsafe { GetForegroundWindow() });
        if self.normal_session {
            self.workspace.sync(&self.cfg, paused);
            self.files.tick(
                &self.fonts,
                self.cfg.file_shelf,
                paused || self.drag.is_some(),
            );
        }
        if self.normal_session {
            self.extras
                .game(&self.cfg, &self.fonts, &self.stats, paused);
        }
        self.desktop.tick(&self.cfg, paused, &self.fonts);
        if self.clean != self.desktop.clean() {
            self.clean = self.desktop.clean();
            self.panel_keys();
            if self.clean {
                self.extras.conceal();
                for w in &mut self.widgets {
                    w.hide()
                }
                self.fades = Default::default();
            } else {
                self.images = Default::default();
                self.schedule.invalidate();
                self.repaint();
            }
        }
        self.indicators.tick(&self.cfg, &self.fonts, paused);
        let suspend = paused && self.extras.game_mode(&self.cfg);
        {
            let mut sound = self.audio.lock().unwrap();
            sound.media = self.cfg.media_only;
            sound.enabled = self.cfg.audio && !suspend && self.cfg.panel_mode != PanelMode::Stock;
        }
        if paused {
            self.extras.hide_details();
            if !suspend || self.extras.game_hud(&self.cfg) {
                if let Some(stats) = self.metrics.poll() {
                    self.stats = stats;
                    self.extras.metrics();
                }
            }
            if !self.paused {
                self.guides.hide();
                self.osd.hide();
                self.shelf.close();
                self.toast.hide();
                self.win
                    .sync(crate::winkey::Keys::off(), self.widgets[0].hwnd);
                self.switcher.cancel();
                self.dock.hide();
                self.shell.clean(None);
            }
            self.paused = true;
            return;
        }
        if self.paused {
            self.paused = false;
            if self.extras.game_mode(&self.cfg) && !self.extras.game_hud(&self.cfg) {
                self.metrics.invalidate();
            }
            self.schedule.invalidate();
            self.repaint();
        }
        if self.schedule.check(&self.cfg, &self.widgets) {
            self.repaint();
        }
        let (refresh, events) = draw::events::tick();
        for message in events {
            self.notify(&message);
        }
        if self.minute != now || refresh {
            self.minute = now;
            self.schedule.mark(0);
        }
        if let Some(stats) = self.metrics.poll() {
            for (index, (name, value, level)) in [
                ("CPU", stats.cpu_c, self.cfg.temp_limits[0]),
                ("GPU", stats.gpu_c, self.cfg.temp_limits[1]),
                ("RAM", stats.ram_c, self.cfg.temp_limits[2]),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(value) = value {
                    if value >= level && !self.temperatures[index] {
                        self.notify(&format!("{name} · {value} °C"));
                        self.temperatures[index] = true;
                    }
                    if value < level - 5 {
                        self.temperatures[index] = false;
                    }
                }
            }
            self.dock.speed(stats.network);
            self.dock.temperatures(stats.cpu_c, stats.gpu_c);
            self.others
                .each(|d| d.temperatures(stats.cpu_c, stats.gpu_c));
            self.extras.metrics();
            self.stats = stats;
            self.schedule.mark(1);
        }
        if let Some(rx) = &self.wall_pending {
            match rx.try_recv() {
                Ok(color) => {
                    self.wall = color.or(self.wall);
                    self.wall_pending = None
                }
                Err(mpsc::TryRecvError::Disconnected) => self.wall_pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if (self.cfg.accent == 4
            || (self.cfg.acrylic && self.cfg.live_wallpaper && !self.cfg.theme_override))
            && self.wall_pending.is_none()
            && Instant::now() >= self.poll_wall
        {
            self.poll_wall = Instant::now() + crate::palette::wallpaper_interval();
            let (tx, rx) = mpsc::channel();
            if thread::Builder::new()
                .name("neon-live-tint".into())
                .spawn(move || {
                    let _ = tx.send(crate::palette::desktop_color());
                })
                .is_ok()
            {
                self.wall_pending = Some(rx);
            }
        }
        if crate::palette::select(&self.cfg, self.wall) {
            self.center.invalidate();
            self.sync_cursor();
            self.repaint();
            self.others.each(|d| d.invalidate());
            self.dock.invalidate();
        }
        if self.clean {
            self.panel_tick();
            return;
        }
        if weather_changed
            || (self.cfg.animations
                && !self.extras.hidden(&self.cfg, 2)
                && self.weather.value.is_some()
                && draw::weather_animate(self.widgets[2].hwnd))
        {
            self.schedule.mark(2);
        }
        for i in 0..self.widgets.len() {
            if self.schedule.ready(&self.cfg, i) {
                self.render(i);
            }
        }
        let front = desktop(unsafe { GetForegroundWindow() }) || self.front > Instant::now();
        self.extras.details(
            &self.cfg,
            &self.fonts,
            &self.stats,
            &self.widgets,
            self.drag.is_some(),
        );
        self.extras.tick(
            &mut self.cfg,
            &self.fonts,
            self.stats,
            self.area,
            front,
            self.drag.map(|d| d.0),
        );
        for msg in self.extras.notifications() {
            self.notify(&msg);
        }
        for (i, w) in self.widgets.iter_mut().enumerate() {
            if self.clean || self.extras.hidden(&self.cfg, i) {
                w.hide();
                continue;
            }
            if self.drag.is_some_and(|d| d.0 == i) {
                continue;
            }
            w.place(
                self.cfg.panels[i],
                if front { HWND_TOP } else { HWND_BOTTOM },
            );
        }
        self.panel_tick();
    }
}
