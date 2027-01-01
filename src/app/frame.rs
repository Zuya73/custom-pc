use super::*;
use crate::metrics::{CpuTemperatureSource, Snapshot};

#[derive(Default)]
pub(super) struct TemperatureAlerts {
    active: [bool; 3],
    cpu: Option<CpuTemperatureSource>,
}

impl TemperatureAlerts {
    fn check(&mut self, stats: &Snapshot, limits: [i32; 3]) -> [Option<i32>; 3] {
        if stats.cpu_source.is_some() && self.cpu != stats.cpu_source {
            self.cpu = stats.cpu_source;
            self.active[0] = false;
        }
        let values = [stats.cpu_c, stats.gpu_c, stats.ram_c];
        std::array::from_fn(|i| {
            let value = values[i]?;
            if value < limits[i] - 5 {
                self.active[i] = false;
            }
            if value >= limits[i] && !self.active[i] {
                self.active[i] = true;
                Some(value)
            } else {
                None
            }
        })
    }
}

#[test]
fn sensor_change_rearms_only_the_cpu_alarm() {
    let mut alerts = TemperatureAlerts::default();
    let limits = [90, 85, 70];
    let mut s = Snapshot {
        cpu_source: Some(CpuTemperatureSource::CoreTemp),
        cpu_c: Some(98),
        gpu_c: Some(87),
        ..Default::default()
    };
    assert_eq!(alerts.check(&s, limits), [Some(98), Some(87), None]);
    assert_eq!(alerts.check(&Snapshot::default(), limits), [None; 3]);
    assert_eq!(alerts.check(&s, limits), [None; 3]);
    s.cpu_source = Some(CpuTemperatureSource::HwInfo);
    assert_eq!(alerts.check(&s, limits), [Some(98), None, None]);
    s.cpu_c = Some(88);
    assert_eq!(alerts.check(&s, limits), [None; 3]);
    s.cpu_c = Some(92);
    assert_eq!(alerts.check(&s, limits), [None; 3]);
    s.cpu_c = Some(78);
    assert_eq!(alerts.check(&s, limits), [None; 3]);
    s.cpu_c = Some(91);
    assert_eq!(alerts.check(&s, limits), [Some(91), None, None]);
}

impl App {
    fn publish_metrics(&mut self, stats: Snapshot) {
        let update = |dock: &mut crate::dock::Dock| {
            dock.speed(stats.network);
            dock.temperatures(stats.cpu_c, stats.gpu_c);
        };
        update(&mut self.dock);
        self.others.each(update);
        self.extras.metrics();
        self.stats = stats;
        self.schedule.mark(1);
    }

    pub(super) fn invalidate_metrics(&mut self) {
        self.metrics.invalidate();
        self.publish_metrics(Snapshot {
            thermal: self.stats.thermal,
            history: self.stats.history,
            traffic: self.stats.traffic,
            frames: self.stats.frames,
            ..Default::default()
        });
    }

    pub(super) fn tick(&mut self) {
        if let Some(message) = crate::launch::poll() {
            self.notify(message);
        }
        if let Some(message) = crate::dock_apps::poll_pin_error() {
            self.notify(message);
        }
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
        let fullscreen = crate::shell::fullscreen_state(unsafe { GetForegroundWindow() });
        let paused = fullscreen.primary;
        if fullscreen.focused && !self.fullscreen_focus {
            self.shelf.close();
        }
        self.fullscreen_focus = fullscreen.focused;
        if let Some(msg) = self.updater.tick(
            self.normal_session && self.cfg.release_notifications,
            self.cfg.auto_update,
            self.cfg.notifications && !self.paused && !fullscreen.focused,
        ) {
            self.notify(&msg)
        }
        self.center.update_status(&self.updater.status);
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
        let stop_metrics = suspend && !self.extras.game_hud(&self.cfg);
        if stop_metrics && !self.metrics_suspended {
            // Invalidate while entering the pause. The profile might be
            // different by the time the game exits or its HUD is enabled.
            self.invalidate_metrics();
        }
        self.metrics_suspended = stop_metrics;
        {
            let mut sound = self.audio.lock().unwrap();
            sound.media = self.cfg.media_only;
            sound.enabled = self.cfg.audio && !suspend && self.cfg.panel_mode != PanelMode::Stock;
        }
        if paused {
            self.extras.hide_details();
            if !stop_metrics {
                if let Some(stats) = self.metrics.poll() {
                    self.publish_metrics(stats);
                }
            }
            if !self.paused {
                self.guides.hide();
                self.osd.hide();
                self.toast.hide();
                self.paused = true;
                self.sync_shortcuts(false);
                self.win
                    .sync(crate::winkey::Keys::off(), self.widgets[0].hwnd);
                self.switcher.cancel();
                self.dock.hide();
                self.shell.clean(None);
            }
            return;
        }
        if self.paused {
            self.paused = false;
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
            let alerts = self.temperatures.check(&stats, self.cfg.temp_limits);
            for (name, value) in ["CPU", "GPU", "RAM"].into_iter().zip(alerts) {
                if let Some(value) = value {
                    self.notify(&format!("{name} · {value} °C"));
                }
            }
            self.publish_metrics(stats);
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
