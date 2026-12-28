use crate::{
    audio,
    config::{PanelMode, Rect, Settings, SCALES},
    draw,
    layer::*,
    metrics::Metrics,
    shell::{desktop, Shell},
    weather::{Forecast, URL},
};
use std::{
    cell::RefCell,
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

pub(crate) const START_MOVED: u32 = WM_APP + 11;
pub(crate) const SWITCH_PANEL: u32 = WM_APP + 12;
const TRAY: u32 = WM_APP + 10;
enum Event {
    Click(HWND, POINT),
    Key(HWND, u32),
    Char(HWND, char),
    Mode(PanelMode),
    Launcher,
    Down(HWND, POINT),
    Up,
    Move(POINT),
    Menu(HWND),
    Show,
    Taskbar,
}
thread_local! { static EVENTS:RefCell<Vec<Event>>=const{RefCell::new(Vec::new())};
 static RESTART:u32=unsafe{RegisterWindowMessageW(w!("TaskbarCreated"))};
}
unsafe extern "system" fn window_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let event = match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_KEYDOWN => Event::Key(h, wp as u32),
        WM_CHAR => Event::Char(h, char::from_u32(wp as u32).unwrap_or_default()),
        WM_MOUSEWHEEL => Event::Key(h, if ((wp >> 16) as i16) > 0 { 0x21 } else { 0x22 }),
        WM_HOTKEY if wp == 41 => Event::Mode(PanelMode::Stock),
        WM_HOTKEY if wp == 42 => Event::Launcher,
        SWITCH_PANEL => Event::Mode(if wp == 1 {
            PanelMode::Custom
        } else {
            PanelMode::Stock
        }),
        WM_LBUTTONDOWN => Event::Down(h, cursor()),
        WM_MOUSEMOVE => Event::Move(cursor()),
        WM_LBUTTONUP => {
            EVENTS.with(|q| {
                let mut events = q.borrow_mut();
                events.push(Event::Click(h, cursor()));
                events.push(Event::Move(cursor()));
            });
            Event::Up
        }
        WM_CAPTURECHANGED => Event::Up,
        WM_RBUTTONUP => Event::Menu(h),
        WM_CLOSE if GetWindowLongPtrW(h, GWLP_USERDATA) == 1 => Event::Key(h, 27),
        WM_CLOSE | WM_ENDSESSION if msg == WM_CLOSE || wp != 0 => {
            PostQuitMessage(0);
            return 0;
        }
        TRAY if lp as u32 == WM_LBUTTONUP => Event::Show,
        TRAY if lp as u32 == WM_RBUTTONUP => Event::Menu(null_mut()),
        _ if msg != 0 && RESTART.with(|id| *id == msg) => Event::Taskbar,
        _ => return DefWindowProcW(h, msg, wp, lp),
    };
    EVENTS.with(|q| q.borrow_mut().push(event));
    0
}

struct Tray(NOTIFYICONDATAW);
impl Tray {
    fn new(h: HWND) -> Self {
        unsafe {
            let mut entry: NOTIFYICONDATAW = mem::zeroed();
            entry.cbSize = mem::size_of_val(&entry) as u32;
            entry.uID = 1;
            entry.hWnd = h;
            entry.hIcon = icon(&draw::logo());
            entry.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
            entry.uCallbackMessage = TRAY;
            let tip = wide("Neon Tokyo · Показать виджеты");
            entry.szTip[..tip.len()].copy_from_slice(&tip);
            let tray = Self(entry);
            tray.add();
            tray
        }
    }
    fn add(&self) {
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.0);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.0);
            DestroyIcon(self.0.hIcon);
        }
    }
}

fn item(menu: HMENU, id: usize, label: &str, checked: bool) {
    unsafe {
        let flags = if checked { MF_CHECKED } else { 0 } | if id == 0 { MF_GRAYED } else { 0 };
        AppendMenuW(menu, flags, id, wide(label).as_ptr());
    }
}
fn divider(menu: HMENU) {
    unsafe {
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
    }
}
fn popup(
    owner: HWND,
    cfg: &Settings,
    panel: Option<usize>,
    weather: Option<&Forecast>,
    audio: audio::State,
    stats: crate::metrics::Snapshot,
) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        if panel.is_none() {
            item(menu, 20, "Диспетчер задач", false);
            item(menu, 21, "Параметры Windows", false);
            item(menu, 22, "Проводник", false);
            divider(menu);
        }
        item(
            menu,
            17,
            "Панель Neon Tokyo",
            cfg.panel_mode == PanelMode::Custom,
        );
        item(
            menu,
            18,
            "Штатная панель Windows\tCtrl+Alt+F12",
            cfg.panel_mode == PanelMode::Stock,
        );
        item(
            menu,
            19,
            "Панель Windows с обводкой",
            cfg.panel_mode == PanelMode::Classic,
        );
        divider(menu);
        if let Some(i) = panel {
            item(
                menu,
                0,
                [
                    "Часы",
                    "Нагрузка",
                    "Ульяновск · Яндекс Погода",
                    "Яндекс Музыка",
                ][i],
                false,
            );
            divider(menu);
            if i == 1 {
                use crate::metrics::gb;
                if let [Some(a), Some(b)] = stats.dimms {
                    item(
                        menu,
                        0,
                        &format!("AIDA64 · DIMM2 {a} °C · DIMM4 {b} °C"),
                        false,
                    );
                } else {
                    item(menu, 0, "AIDA64 · нет данных DIMM", false);
                }
                if let Some(v) = stats.vram {
                    item(
                        menu,
                        0,
                        &format!("VRAM · занято {} из {} ГБ", gb(v.used), gb(v.total)),
                        false,
                    );
                }
                if let Some(v) = stats.installed {
                    item(menu, 0, &format!("ОЗУ · установлено {} ГБ", gb(v)), false);
                }
                if let Some(v) = stats.ram {
                    item(
                        menu,
                        0,
                        &format!("Windows · занято {} из {} ГБ", gb(v.used), gb(v.total)),
                        false,
                    );
                }
                divider(menu);
            }
            if i == 2 {
                if let Some(f) = weather {
                    item(
                        menu,
                        0,
                        &format!("{} · {}", f.condition, f.at.format("%H:%M")),
                        false,
                    );
                    for (j, d) in f.days.iter().enumerate() {
                        let date = f.at + chrono::Duration::days(j as i64);
                        item(
                            menu,
                            0,
                            &format!(
                                "{}   {}   {}° / {}°",
                                date.format("%d.%m"),
                                d.wet(),
                                d.low,
                                d.high
                            ),
                            false,
                        );
                    }
                }
                item(menu, 3, "Обновить прогноз", false);
                item(menu, 4, "Открыть Яндекс Погоду", false);
                divider(menu);
            }
            if i == 3 {
                item(menu, 8, "Открыть Яндекс Музыку", false);
            }
            item(menu, 1, "Закрепить на месте", cfg.locked[i]);
        } else {
            item(menu, 2, "Показать виджеты на 8 секунд", false);
            divider(menu);
            for (id, name, on) in [
                (10, "Оформление панели задач", cfg.dock),
                (11, "Отдельные блоки приложений и трея", cfg.islands),
                (12, "Подсветка меню «Пуск»", cfg.start),
                (13, "Цвет значка «Пуск»", cfg.logo),
                (14, "Обводка скрытых значков", cfg.overflow),
                (15, "Эквалайзер над панелью", cfg.audio),
                (16, "Только при воспроизведении медиа", cfg.media_only),
            ] {
                if id >= 15 || cfg.panel_mode == PanelMode::Classic {
                    item(menu, id, name, on)
                }
            }
            if cfg.audio {
                let status = match (audio.ready, audio.error) {
                    (true, _) => "Звук · подключён".to_owned(),
                    (_, Some(hr)) => format!("Звук · повтор подключения (0x{hr:08X})"),
                    _ if cfg.media_only => "Звук · ожидание плеера".to_owned(),
                    _ => "Звук · подключение…".to_owned(),
                };
                item(menu, 0, &status, false);
            }
            divider(menu);
        }
        let sizes = CreatePopupMenu();
        for k in SCALES {
            item(sizes, k as usize, &format!("{k} %"), cfg.scale == k)
        }
        AppendMenuW(menu, MF_POPUP, sizes as usize, w!("Масштаб всех виджетов"));
        item(menu, 5, "Выровнять справа", false);
        item(menu, 6, "Сбросить позиции и размер", false);
        divider(menu);
        item(menu, 7, "Закрыть Neon Tokyo", false);
        let p = cursor();
        SetForegroundWindow(owner);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            owner,
            null(),
        );
        PostMessageW(owner, WM_NULL, 0, 0);
        DestroyMenu(menu);
        cmd as usize
    }
}

struct Weather {
    value: Option<Forecast>,
    pending: Option<Receiver<Option<Forecast>>>,
    deadline: Instant,
    offline: bool,
}
impl Weather {
    fn new() -> Self {
        Self {
            value: Forecast::cached(),
            pending: None,
            deadline: Instant::now(),
            offline: true,
        }
    }
    fn tick(&mut self) -> bool {
        let mut changed = false;
        if self.value.as_ref().is_some_and(|f| !f.valid()) {
            self.value = None;
            self.deadline = Instant::now();
            changed = true
        }
        if let Some(receiver) = &self.pending {
            let packet = match receiver.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return changed,
                Err(_) => None,
            };
            self.offline = packet.is_none();
            if packet.is_some() {
                self.value = packet
            }
            self.pending = None;
            changed = true;
            self.deadline =
                Instant::now() + Duration::from_secs(if self.offline { 600 } else { 900 });
        }
        if Instant::now() >= self.deadline {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            if self.value.is_none() {
                self.offline = false;
                changed = true;
            }
            thread::spawn(move || {
                let _ = tx.send(Forecast::fetch());
            });
        }
        changed
    }
}

// Keep text rasterization off the animation path. Only changed cards are blended.
struct Fade {
    start: Instant,
    old: tiny_skia::Pixmap,
    frame: tiny_skia::Pixmap,
    old_usage: [f32; 3],
}
fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
#[test]
fn animation_is_bounded_and_monotonic() {
    assert_eq!(ease(-0.2), 0.);
    assert_eq!(ease(0.5), 0.5);
    assert_eq!(ease(1.1), 1.);
    for frame in 0..100 {
        assert!(ease(frame as f32 / 100.) <= ease((frame + 1) as f32 / 100.));
    }
}
pub(crate) fn animations_enabled() -> bool {
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        );
    }
    enabled != 0
}
struct App {
    images: [Option<tiny_skia::Pixmap>; 4],
    fades: [Option<Fade>; 4],
    usage: [f32; 3],
    tray: Tray,
    widgets: [Layer; 4],
    cfg: Settings,
    metrics: Receiver<crate::metrics::Snapshot>,
    fonts: draw::Fonts,
    weather: Weather,
    music: crate::music::Music,
    shell: Shell,
    dock: crate::dock::Dock,
    audio: audio::Shared,
    stats: crate::metrics::Snapshot,
    drag: Option<(usize, i32, i32)>,
    front: Instant,
    minute: chrono::NaiveDateTime,
    area: Rect,
}
impl App {
    fn new(fonts: draw::Fonts) -> Self {
        let widgets = ["Часы", "Нагрузка", "Погода", "Яндекс Музыка"]
            .map(|s| Layer::new(&format!("Neon Tokyo Rust · {s}"), true));
        let tray = Tray::new(widgets[0].hwnd);
        let area = area();
        let cfg = Settings::load(area);
        let metrics = Metrics::worker();
        let stats = Default::default();
        let audio = audio::start(cfg.audio, cfg.media_only);
        let mut app = Self {
            images: Default::default(),
            fades: Default::default(),
            usage: [0.; 3],
            tray,
            widgets,
            cfg,
            fonts,
            metrics,
            weather: Weather::new(),
            music: crate::music::Music::new(),
            shell: Shell::new(),
            dock: crate::dock::Dock::new(),
            audio,
            stats,
            drag: None,
            front: Instant::now(),
            minute: draw::local(),
            area,
        };
        app.weather.tick();
        app.repaint();
        app
    }
    fn render(&mut self, i: usize) {
        let r = self.cfg.panels[i];
        let image = if i == 3 {
            self.fonts.player(r, &self.music.track)
        } else {
            self.fonts.card_base(
                i,
                r,
                self.stats,
                self.weather.value.as_ref(),
                self.weather.offline,
            )
        };
        let target = self.stats.usage.map(|v| v.unwrap_or_default() as f32);
        if let Some(old) = self.images[i].replace(image) {
            let image = self.images[i].as_ref().unwrap();
            if old.width() == image.width() && old.height() == image.height() {
                if old.data() == image.data() && (i != 1 || self.usage == target) {
                    return;
                }
                if animations_enabled() {
                    self.fades[i] = Some(Fade {
                        start: Instant::now(),
                        old,
                        frame: image.clone(),
                        old_usage: self.usage,
                    });
                    return;
                }
            }
        }
        self.fades[i] = None;
        let image = self.images[i].as_ref().unwrap();
        if i == 1 {
            self.usage = target;
            let mut frame = image.clone();
            draw::meters(&mut frame, target);
            self.widgets[i].upload(r, &frame, 255);
        } else {
            self.widgets[i].upload(r, image, 255);
        }
    }
    fn animate_cards(&mut self) -> bool {
        let now = Instant::now();
        let mut active = false;
        for i in 0..4 {
            let Some(f) = self.fades[i].as_mut() else {
                continue;
            };
            let elapsed = now.duration_since(f.start).as_secs_f32();
            let length = if i == 1 { 0.32 } else { 0.18 };
            let image = self.images[i].as_ref().unwrap();
            let mix = (ease(elapsed / 0.18) * 256.).round() as u16;
            if mix == 256 {
                f.frame.data_mut().copy_from_slice(image.data());
            } else {
                for ((dst, &a), &b) in f
                    .frame
                    .data_mut()
                    .iter_mut()
                    .zip(f.old.data())
                    .zip(image.data())
                {
                    *dst = ((u16::from(a) * (256 - mix) + u16::from(b) * mix + 128) >> 8) as u8;
                }
            }
            if i == 1 {
                let progress = ease(elapsed / length);
                for (j, v) in self.stats.usage.iter().enumerate() {
                    self.usage[j] =
                        f.old_usage[j] + (v.unwrap_or_default() as f32 - f.old_usage[j]) * progress;
                }
                draw::meters(&mut f.frame, self.usage);
            }
            self.widgets[i].upload(self.cfg.panels[i], &f.frame, 255);
            if elapsed >= length {
                self.fades[i] = None
            } else {
                active = true
            }
        }
        active
    }
    fn repaint(&mut self) {
        for i in 0..4 {
            self.render(i)
        }
    }
    fn save(&self) {
        if self.cfg.save().is_err() {
            eprintln!("Не удалось сохранить настройки");
        }
    }
    fn show(&mut self) {
        self.front = Instant::now() + Duration::from_secs(8);
    }
    fn menu(&mut self, h: HWND) {
        let i = self.widgets.iter().position(|w| w.hwnd == h);
        let audio_state = *self.audio.lock().unwrap();
        let cmd = popup(
            self.widgets[0].hwnd,
            &self.cfg,
            i,
            self.weather.value.as_ref(),
            audio_state,
            self.stats,
        );
        let cfg = &mut self.cfg;
        match cmd {
            1 => {
                if let Some(i) = i {
                    cfg.locked[i] = !cfg.locked[i]
                }
            }
            2 => self.show(),
            3 => self.weather.deadline = Instant::now(),
            4 | 8 => unsafe {
                ShellExecuteW(
                    null_mut(),
                    w!("open"),
                    wide(if cmd == 8 {
                        "https://music.yandex.ru/"
                    } else {
                        URL
                    })
                    .as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
            },
            5 => cfg.resize(cfg.scale, self.area, true),
            6 => {
                cfg.locked = [false; 4];
                cfg.resize(100, self.area, true)
            }
            7 => unsafe {
                PostQuitMessage(0);
                return;
            },
            17..=19 => {
                self.mode(match cmd {
                    17 => PanelMode::Custom,
                    18 => PanelMode::Stock,
                    _ => PanelMode::Classic,
                });
                return;
            }
            20..=22 => {
                unsafe {
                    let target = match cmd {
                        20 => w!("taskmgr.exe"),
                        21 => w!("ms-settings:"),
                        _ => w!("explorer.exe"),
                    };
                    ShellExecuteW(
                        null_mut(),
                        w!("open"),
                        target,
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                }
                return;
            }
            10 => cfg.dock = !cfg.dock,
            11 => cfg.islands = !cfg.islands,
            12 => cfg.start = !cfg.start,
            13 => cfg.logo = !cfg.logo,
            14 => cfg.overflow = !cfg.overflow,
            15 => cfg.audio = !cfg.audio,
            16 => cfg.media_only = !cfg.media_only,
            n if SCALES.contains(&(n as i32)) => cfg.resize(n as i32, self.area, false),
            _ => return,
        }
        {
            let mut sound = self.audio.lock().unwrap();
            sound.enabled = self.cfg.audio;
            sound.media = self.cfg.media_only;
        }
        self.save();
        self.repaint();
    }
    fn panel_keys(&self) {
        let owner = self.widgets[0].hwnd;
        unsafe {
            UnregisterHotKey(owner, 41);
            UnregisterHotKey(owner, 42);
            if self.cfg.panel_mode != PanelMode::Stock {
                RegisterHotKey(
                    owner,
                    41,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_F12 as u32,
                );
            }
            if self.cfg.panel_mode == PanelMode::Custom {
                RegisterHotKey(
                    owner,
                    42,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_SPACE as u32,
                );
            }
        }
    }
    fn mode(&mut self, mode: PanelMode) {
        self.cfg.panel_mode = mode;
        self.panel_keys();
        self.dock.hide();
        self.shell.clean(None);
        self.save();
        self.panel_tick();
    }
    fn panel_tick(&mut self) {
        match self.cfg.panel_mode {
            PanelMode::Classic => self.shell.tick(&self.cfg),
            PanelMode::Custom => {
                let card = self.widgets[2].hwnd;
                let shown = visible(card)
                    && bounds(card).is_some_and(|r| unsafe {
                        WindowFromPoint(POINT {
                            x: r.x + r.w / 2,
                            y: r.y + r.h / 2,
                        }) == card
                    });
                let span = self
                    .dock
                    .tick(self.weather.value.as_ref().filter(|_| !shown));
                self.shell.clean(span);
            }
            PanelMode::Stock => self.shell.clean(None),
        }
    }
    fn handle(&mut self, e: Event) {
        match e {
            Event::Click(h, p) => self.dock.click(h, p, &self.fonts),
            Event::Key(h, k) => self.dock.key(h, k),
            Event::Char(h, c) => self.dock.character(h, c),
            Event::Mode(m) => self.mode(m),
            Event::Launcher => {
                if self.cfg.panel_mode == PanelMode::Custom {
                    self.dock.toggle(false, &self.fonts)
                }
            }
            Event::Show => self.show(),
            Event::Taskbar => self.tray.add(),
            Event::Down(h, p) => {
                if let Some(i) = self.widgets.iter().position(|w| w.hwnd == h) {
                    if i == 3 {
                        let r = self.cfg.panels[i];
                        if self
                            .music
                            .press((p.x - r.x) * 412 / r.w, (p.y - r.y) * 154 / r.h)
                        {
                            return;
                        }
                    }
                    if !self.cfg.locked[i] {
                        let r = self.cfg.panels[i];
                        self.drag = Some((i, p.x - r.x, p.y - r.y));
                        unsafe {
                            SetCapture(h);
                        }
                    }
                }
            }
            Event::Up => {
                if self.drag.take().is_some() {
                    unsafe {
                        ReleaseCapture();
                    }
                    self.save();
                }
            }
            Event::Move(p) => {
                if let Some((i, dx, dy)) = self.drag {
                    let r = Rect {
                        x: p.x - dx,
                        y: p.y - dy,
                        ..self.cfg.panels[i]
                    }
                    .fit(self.area);
                    if self.cfg.panels[i] != r {
                        self.cfg.panels[i] = r;
                        self.widgets[i].place(r, HWND_TOP);
                    }
                }
            }
            Event::Menu(h) => {
                if !self.dock.context(h) {
                    self.menu(h)
                }
            }
        }
    }
    fn tick(&mut self) {
        let current = area();
        if self.area != current {
            self.area = current;
            self.cfg.resize(self.cfg.scale, current, false);
            self.repaint();
        }
        let now = draw::local();
        if self.minute != now {
            self.minute = now;
            self.render(0)
        }
        if let Ok(stats) = self.metrics.try_recv() {
            self.stats = stats;
            self.render(1);
        }
        if self.music.tick() {
            self.render(3)
        }
        if self.weather.tick() {
            self.render(2)
        }
        let front = desktop(unsafe { GetForegroundWindow() }) || self.front > Instant::now();
        for (i, w) in self.widgets.iter_mut().enumerate() {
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
pub fn run(fonts: draw::Fonts, smoke: bool) -> bool {
    unsafe {
        if !register(Some(window_proc)) {
            return false;
        }
        let mut app = App::new(fonts);
        let started = Instant::now();
        let mut last = None;
        let mut interval = 45;
        let owner = app.widgets[0].hwnd;
        app.panel_keys();
        if SetTimer(owner, 1, interval, None) == 0 {
            return false;
        }
        app.tick();
        loop {
            let mut msg: MSG = mem::zeroed();
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            for event in EVENTS.with(|q| mem::take(&mut *q.borrow_mut())) {
                app.handle(event)
            }
            if msg.message == START_MOVED && app.cfg.panel_mode == PanelMode::Classic {
                app.shell.tick(&app.cfg);
            }
            if msg.message == WM_TIMER {
                if last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(40)) {
                    app.tick();
                    last = Some(Instant::now());
                } else if app.cfg.panel_mode == PanelMode::Classic && app.shell.tracking() {
                    app.shell.tick(&app.cfg);
                }
                let levels = app.audio.lock().unwrap().levels;
                let active = app.shell.animate(&levels, app.cfg.audio);
                let animating = app.animate_cards() | app.dock.animate(&app.fonts);
                let next = if active || animating || app.shell.tracking() {
                    16
                } else {
                    45
                };
                if next != interval {
                    interval = next;
                    SetTimer(owner, 1, interval, None);
                }
                if smoke && started.elapsed() >= Duration::from_secs(8) {
                    break;
                }
            }
        }
        UnregisterHotKey(owner, 41);
        UnregisterHotKey(owner, 42);
        KillTimer(owner, 1);
        if smoke {
            let ok = app.audio.lock().unwrap().ready && app.widgets.iter().all(|w| visible(w.hwnd));
            drop(app);
            if !ok {
                std::process::exit(2)
            }
        }
        true
    }
}
