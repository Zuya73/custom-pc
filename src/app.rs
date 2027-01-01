//! Composition root, UI lifetime and Windows message pump.
mod cards;
mod forecast;
mod frame;
mod input;
mod menu;
mod shortcuts;
use crate::{
    audio,
    config::{PanelMode, Rect, Settings, SCALES},
    draw,
    layer::*,
    metrics::Metrics,
    shell::{desktop, Shell},
    weather::{Failure, Forecast, URL},
};
use crate::{
    events::{self, window_proc, Event},
    motion::animations_enabled,
};
use cards::Fade;
use forecast::{weather_enabled, Weather};
use menu::Tray;
use std::{
    mem,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

fn recovery_settings(area: Rect) -> Settings {
    let mut s = Settings::new(area);
    s.panel_mode = PanelMode::Stock;
    s.audio = false;
    s.volume_osd = false;
    s.caps_osd = false;
    s.language_osd = false;
    s.focus_border = false;
    s.file_shelf = false;
    s.live_wallpaper = false;
    s.animations = false;
    s.notifications = false;
    s.acrylic = false;
    s.hidden = [false, true, true, true];
    s
}
struct App {
    scenes: crate::config::SceneScheduler,
    profiles: crate::bindings::Profiles,
    clean: bool,
    safe: bool,
    settings_file: Option<crate::config::SettingsFile>,
    usb: crate::indicators::Usb,
    schedule: crate::efficiency::Schedule,
    edge_tick: Instant,
    workspace: crate::workspace::Workspace,
    files: crate::file_bar::FileBar,
    normal_session: bool,
    refresh_rate: u32,
    customize: Option<mpsc::Receiver<Result<String, String>>>,
    system_cursor: Option<crate::palette::CursorSession>,
    updater: crate::updates::Updater,
    center: crate::settings_ui::Center,
    pressed: Option<(usize, POINT)>,
    paused: bool,
    fullscreen_focus: bool,
    metrics_suspended: bool,
    shortcuts: shortcuts::Shortcuts,
    guard: crate::tray_guard::Guard,
    win: crate::winkey::Binding,
    drives: u32,
    temperatures: frame::TemperatureAlerts,
    toast: crate::notice::Toast,
    wall: Option<[u8; 3]>,
    poll_wall: Instant,
    wall_pending: Option<mpsc::Receiver<Option<[u8; 3]>>>,
    images: [Option<tiny_skia::Pixmap>; 3],
    fades: [Option<Fade>; 3],
    usage: [f32; 4],
    tray: Tray,
    widgets: [Layer; 3],
    extras: crate::extras::Extras,
    cfg: Settings,
    metrics: crate::metrics::Feed,
    fonts: draw::Fonts,
    weather: Weather,
    shell: Shell,
    others: crate::dock::Others,
    osd: crate::osd::Osd,
    shelf: crate::shelf::Shelf,
    indicators: crate::indicators::Indicators,
    desktop: crate::desktop::Desktop,
    switcher: crate::switcher::Switcher,
    dock: crate::dock::Dock,
    audio: audio::Shared,
    stats: crate::metrics::Snapshot,
    drag_origin: Option<POINT>,
    drag: Option<(usize, i32, i32)>,
    guides: crate::guides::Guides,
    front: Instant,
    minute: chrono::NaiveDateTime,
    area: Rect,
}
impl App {
    fn new() -> Option<Self> {
        // Load both fonts concurrently with Explorer discovery, hardware counters and WASAPI.
        let fonts = thread::spawn(draw::Fonts::load);
        let widgets = [0, 1, 2]
            .map(|id| neon_core::desktop::CARDS[id].window)
            .map(|s| Layer::new(&format!("Neon Tokyo Rust · {s}"), true));
        let tray = Tray::new(widgets[0].hwnd);
        let area = area();
        let safe = matches!(
            std::env::args().nth(1).as_deref(),
            Some("--safe-mode" | "--recovered")
        );
        // A broken file disables writes, independently of explicit safe mode.
        // Keep the normal UI readiness handshake during an installer restart.
        let (settings_file, cfg, warning) = if safe {
            (None, recovery_settings(area), None)
        } else {
            match crate::config::SettingsFile::open(area, crate::layer::work_for) {
                Ok((file, cfg)) => (Some(file), cfg, None),
                Err(e) => {
                    let warning = if e.kind() == std::io::ErrorKind::InvalidData {
                        "Ошибка settings.json · запись отключена"
                    } else {
                        "Нет доступа к settings.json"
                    };
                    (None, recovery_settings(area), Some(warning))
                }
            }
        };
        crate::motion::configure(&cfg);
        crate::palette::select(&cfg, None);
        let mut dock = crate::dock::Dock::new();
        if cfg.panel_mode == PanelMode::Custom {
            crate::dock_apps::notifications_enabled(cfg.notifications && cfg.dock_badges);
            dock.prefetch();
        }
        let metrics = Metrics::worker();
        let stats = Default::default();
        let audio = audio::start(cfg.audio, cfg.media_only);
        let mut app = Self {
            scenes: Default::default(),
            profiles: Default::default(),
            clean: false,
            safe,
            settings_file,
            usb: Default::default(),
            schedule: Default::default(),
            edge_tick: Instant::now(),
            workspace: Default::default(),
            files: Default::default(),
            normal_session: false,
            refresh_rate: crate::pacing::desktop_hz(),
            customize: None,
            system_cursor: Default::default(),
            center: crate::settings_ui::Center::new(),
            extras: crate::extras::Extras::new(),
            pressed: None,
            paused: false,
            fullscreen_focus: false,
            metrics_suspended: false,
            shortcuts: Default::default(),
            drives: unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() },
            temperatures: Default::default(),
            toast: crate::notice::Toast::new(),
            guard: Default::default(),
            win: Default::default(),
            wall: None,
            poll_wall: Instant::now(),
            wall_pending: None,
            images: Default::default(),
            fades: Default::default(),
            usage: [0.; 4],
            tray,
            widgets,
            weather: Weather::new(&cfg.weather_city),
            cfg,
            fonts: fonts.join().ok()??,
            metrics,

            shell: Shell::new(),
            others: Default::default(),
            osd: crate::osd::Osd::new(),
            shelf: Default::default(),
            indicators: Default::default(),
            desktop: Default::default(),
            switcher: crate::switcher::Switcher::new(),
            updater: Default::default(),
            dock,
            audio,
            stats,
            drag_origin: None,
            drag: None,
            guides: Default::default(),
            front: Instant::now(),
            minute: draw::local(),
            area,
        };
        app.extras.sync(&mut app.cfg, app.area);
        if weather_enabled(&app.cfg) {
            app.weather.tick();
        }
        app.repaint();
        if let Some(msg) = warning {
            app.center.settings_warning(Some(msg));
            app.toast.show(&app.fonts, msg);
        }
        Some(app)
    }
    fn save(&mut self) -> bool {
        let error = match &mut self.settings_file {
            Some(file) => match file.save(&self.profiles.persistent(&self.cfg)) {
                Ok(()) => {
                    self.center.settings_warning(None);
                    return true;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    "Файл изменён · перезапустите Neon"
                }
                Err(_) => "Не удалось сохранить настройки",
            },
            None if self.safe => "Безопасный режим · запись отключена",
            None => "Проверьте settings.json и перезапустите Neon",
        };
        if !self.safe {
            crate::health::record(crate::health::Event::SaveFailed);
        }
        self.center.settings_warning(Some(error));
        self.toast.show(&self.fonts, error);
        false
    }
    fn show(&mut self) {
        self.front = Instant::now() + Duration::from_secs(8);
    }
    fn panel_keys(&mut self) {
        self.shelf.configure(&self.cfg);
        let owner = self.widgets[0].hwnd;
        unsafe {
            UnregisterHotKey(owner, 41);
            UnregisterHotKey(owner, 46);
            if self.cfg.clear_desktop || self.desktop.clean() {
                RegisterHotKey(
                    owner,
                    46,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_F9 as u32,
                );
            }
            if self.cfg.panel_mode != PanelMode::Stock {
                RegisterHotKey(
                    owner,
                    41,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_F12 as u32,
                );
            }
        }
    }

    fn notify(&mut self, msg: &str) {
        self.dock.notify(msg);
        if self.cfg.notifications && !self.paused {
            crate::feedback::play(crate::feedback::Cue::Notice);
            self.toast.show(&self.fonts, msg)
        }
    }
    fn sync_cursor(&mut self) {
        if let Some(session) = &mut self.system_cursor {
            session.sync(self.cfg.neon_cursors && self.cfg.system_cursors);
        }
    }
    fn apply_settings(&mut self) {
        // A saved scene can still refer to a monitor that was unplugged.
        self.cfg.recover_cards(self.area, crate::layer::work_for);
        self.weather.select(&self.cfg.weather_city);
        self.schedule.invalidate();
        if !self.cfg.notifications {
            self.toast.hide()
        }
        crate::feedback::configure(&self.cfg);
        crate::motion::configure(&self.cfg);
        crate::palette::select(&self.cfg, self.wall);
        self.sync_cursor();
        self.panel_keys();
        self.shell.clean(None);
        if self.cfg.panel_mode != PanelMode::Custom {
            self.dock.hide()
        } else {
            self.others.each(|d| d.invalidate());
            self.dock.invalidate();
            self.dock.configure(&self.cfg);
            self.dock.notify("Настройки обновлены");
        }
        self.images = Default::default();
        self.fades = Default::default();
        // Repaint synchronizes stack membership and final widget positions.
        self.repaint();
        self.save();
        self.tick();
    }
    fn mode(&mut self, mode: PanelMode) {
        self.center.hide();
        self.cfg.panel_mode = mode;
        self.panel_keys();
        self.dock.hide();
        self.shell.clean(None);
        self.save();
        self.panel_tick();
    }
    fn panel_tick(&mut self) {
        crate::dock_apps::notifications_enabled(
            self.cfg.panel_mode == PanelMode::Custom
                && self.cfg.notifications
                && self.cfg.dock_badges,
        );
        if self.cfg.panel_mode != PanelMode::Custom {
            self.sync_shortcuts(false);
            self.win
                .sync(crate::winkey::Keys::off(), self.widgets[0].hwnd);
            self.switcher.cancel();
        }
        if self.cfg.panel_mode != PanelMode::Custom {
            crate::launcher::cancel_timer();
            self.guard.sync(null_mut());
        }
        match self.cfg.panel_mode {
            PanelMode::Classic => self.shell.tick(&self.cfg),
            PanelMode::Custom => {
                let span = self.dock.tick(
                    self.weather
                        .value
                        .as_ref()
                        .filter(|_| self.cfg.weather_on_dock()),
                );
                self.sync_shortcuts(span.is_some());
                self.win.sync(
                    if span.is_some() && !self.fullscreen_focus {
                        crate::winkey::Keys {
                            start: self.cfg.win_key,
                            volume: self.cfg.volume_osd,
                            switcher: self.cfg.switcher,
                        }
                    } else {
                        crate::winkey::Keys::off()
                    },
                    self.widgets[0].hwnd,
                );
                if !self.cfg.switcher || span.is_none() || self.fullscreen_focus {
                    self.switcher.cancel();
                }
                self.guard.sync(if span.is_some() {
                    self.dock.handle()
                } else {
                    null_mut()
                });
                self.shell.clean(span);
            }
            PanelMode::Stock => self.shell.clean(None),
        }
    }
}
pub fn run(smoke: bool) -> bool {
    unsafe {
        if !register(Some(window_proc)) {
            return false;
        }
        let Some(mut app) = App::new() else {
            return false;
        };
        if !smoke && !app.safe {
            crate::health::record(crate::health::Event::Started);
            app.normal_session = true;
            crate::workspace::recovery();
            app.system_cursor = Some(Default::default());
            app.sync_cursor();
            crate::feedback::configure(&app.cfg);
        }
        let _wallpaper = (!smoke && !app.safe).then(crate::wallpaper::start);
        let started = Instant::now();
        let mut pending_move = None;
        let mut clock = crate::pacing::Clock::new();
        let mut rotation = crate::visualizer::Rotation::default();
        let mut ambient = crate::ambient::Glow::default();
        let mut last_animation: Option<Instant> = None;
        let owner = app.widgets[0].hwnd;
        app.panel_keys();
        RegisterHotKey(owner, 43, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_N as u32);
        if std::env::args().nth(1).as_deref() == Some("--settings") {
            app.center.show(&app.cfg, &app.fonts)
        }

        app.tick();
        let mut last = Instant::now();
        if !app.paused {
            app.dock.animate(&app.fonts);
        }
        app.tray.add();
        let mut startup = crate::updates::Startup::pending();
        let mut startup_menu = menu::StartupMenu::default();
        'ui: loop {
            // Bound input bursts without starving animation. PeekMessage also
            // dispatches sent messages when the posted queue is empty.
            for _ in 0..32 {
                let mut msg: MSG = mem::zeroed();
                let posted = PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0;
                if posted {
                    if msg.message == crate::osd::CHANGED {
                        clock.input();
                    }
                    if msg.message == WM_QUIT {
                        break 'ui;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    if msg.message == events::START_MOVED
                        && app.cfg.panel_mode == PanelMode::Classic
                    {
                        app.shell.tick(&app.cfg);
                    }
                }
                let events = events::drain();
                if !events.is_empty() {
                    clock.input();
                }
                for event in events {
                    if startup.is_some()
                        && !matches!(event, Event::Menu(h, _) if app.files.owns(h))
                        && startup_menu.intercept(&event, GetForegroundWindow(), Instant::now())
                    {
                        continue;
                    }
                    // Coalesce mouse motion only. Flush before button transitions so
                    // the last drag position is always applied before saving it.
                    if let Event::Move(p) = event {
                        pending_move = Some(p);
                    } else {
                        if let Some(p) = pending_move.take() {
                            app.handle(Event::Move(p));
                        }
                        app.handle(event);
                    }
                }
                if !posted || clock.due() {
                    break;
                }
            }
            if clock.due() {
                let frame_start = Instant::now();
                if let Some(p) = pending_move.take() {
                    app.handle(Event::Move(p));
                }
                if last.elapsed() >= Duration::from_millis(40) {
                    app.tick();
                    if let Some(check) = &mut startup {
                        if !app.normal_session || app.widgets.iter().any(|w| IsWindow(w.hwnd) == 0)
                        {
                            break 'ui;
                        }
                        if check.tick(Instant::now()) {
                            startup = None;
                            if let Some(menu) = startup_menu.take(
                                GetForegroundWindow(),
                                cursor(),
                                Instant::now(),
                                |p| WindowFromPoint(p),
                            ) {
                                app.handle(menu);
                            }
                        }
                    }
                    last = Instant::now();
                } else if app.cfg.panel_mode == PanelMode::Classic && app.shell.tracking() {
                    app.shell.tick(&app.cfg);
                }
                let mut levels = app.audio.lock().unwrap().levels;
                crate::visualizer::balance(&mut levels, app.cfg.eq_gain);
                if !app.paused && !app.clean && draw::bass(&levels, &app.cfg) {
                    app.extras
                        .pulse(&app.cfg, &mut app.widgets, &app.schedule.covered);
                }
                if !app.paused
                    && app.cfg.animations
                    && !app.clean
                    && app.cfg.theme_flow
                    && app.cfg.theme_edge
                    && app.edge_tick.elapsed() >= Duration::from_millis(32)
                {
                    app.edge_tick = Instant::now();
                    let t = started.elapsed().as_secs_f32() / 6.;
                    for (i, w) in app.widgets.iter_mut().enumerate() {
                        if !app.clean
                            && !app.schedule.covered[i]
                            && !app.extras.hidden(&app.cfg, i)
                            && app.cfg.widget_line[i] > 0
                        {
                            crate::palette::with_card(&app.cfg, i, false, || {
                                w.flow(t, app.cfg.column_edges(i))
                            });
                        }
                    }
                    app.extras.flow(&app.cfg, t);
                }
                rotation.update(&app.cfg, &levels, Instant::now());
                ambient.update(&app.cfg, &levels, app.paused);
                let switching = app.switcher.tick(&app.fonts);
                let active = app
                    .shell
                    .animate(&levels, &app.cfg, started.elapsed().as_secs_f32());
                if let Some(cmd) = app.center.take_command() {
                    app.customize(cmd);
                }
                if app.center.poll(&mut app.cfg) {
                    app.apply_settings();
                }
                let animating = app.others.animate(&app.fonts)
                    | (!app.paused
                        && (app.toast.tick()
                            | app.indicators.animate()
                            | app.desktop.animate()
                            | app.workspace.animate()
                            | app.animate_cards()
                            | app.dock.animate(&app.fonts)
                            | app.osd.tick(
                                &app.fonts,
                                app.cfg.notifications && app.cfg.panel_mode == PanelMode::Custom,
                                app.cfg.volume_osd && app.cfg.panel_mode == PanelMode::Custom,
                            )
                            | app.center.tick(&app.cfg, &app.fonts)));
                let idle = if app.paused && !app.others.has_active() {
                    Some(Duration::from_millis(if app.extras.game_mode(&app.cfg) {
                        250
                    } else {
                        80
                    }))
                } else if switching || active || animating || app.shell.tracking() {
                    None
                } else {
                    Some(
                        app.center
                            .preview_delay()
                            .unwrap_or(Duration::from_millis(45)),
                    )
                };
                if idle.is_none() {
                    if let Some(prev) = last_animation.replace(frame_start) {
                        let ms = (frame_start - prev).as_secs_f32() * 1000.;
                        app.center.frame(ms);
                        let fps = if app.cfg.sync_refresh {
                            app.cfg.fps.min(app.refresh_rate)
                        } else {
                            app.cfg.fps
                        };
                        crate::health::frame(ms, fps);
                    }
                } else {
                    last_animation = None;
                }
                let period = crate::pacing::frame_period(
                    app.cfg.fps,
                    app.refresh_rate,
                    app.cfg.sync_refresh,
                );
                clock.advance(frame_start, period, idle);
                if smoke && started.elapsed() >= Duration::from_secs(8) {
                    break;
                }
            }
            clock.wait();
        }
        UnregisterHotKey(owner, 41);
        UnregisterHotKey(owner, 42);
        UnregisterHotKey(owner, 43);
        UnregisterHotKey(owner, 44);
        UnregisterHotKey(owner, 45);
        UnregisterHotKey(owner, 46);

        if smoke {
            let sound = *app.audio.lock().unwrap();
            let ok = (!sound.enabled || sound.media || sound.ready)
                && app
                    .widgets
                    .iter()
                    .enumerate()
                    .all(|(i, w)| visible(w.hwnd) != app.extras.hidden(&app.cfg, i));
            drop(app);
            if !ok {
                std::process::exit(2)
            }
        }
        true
    }
}

#[test]
fn safe_start_preserves_system_input() {
    let s = recovery_settings(Rect::new(0, 0, 2560, 1392));
    assert!(s.panel_mode == PanelMode::Stock);
    assert!(
        !s.win_key
            && !s.audio
            && !s.volume_osd
            && !s.switcher
            && !s.system_cursors
            && !s.desktop_toggle
            && !s.animations
    );
}
