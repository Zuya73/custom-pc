use crate::{
    audio,
    config::{PanelMode, Rect, Settings, SCALES},
    draw,
    layer::*,
    metrics::Metrics,
    shell::{desktop, Shell},
    weather::{Failure, Forecast, URL},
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
pub(crate) const OPEN_CENTER: u32 = WM_APP + 13;
pub(crate) fn set_dock_group(group: usize) {
    if group <= 4 {
        EVENTS.with(|q| q.borrow_mut().push(Event::DockGroup(group as u8)));
    }
}
pub fn open_center() {
    EVENTS.with(|q| q.borrow_mut().push(Event::Center));
}
const TRAY: u32 = WM_APP + 10;
enum Event {
    Shelf(bool),
    DockGroup(u8),
    Switch(usize),
    Files(HWND, POINT, Vec<std::path::PathBuf>),
    Click(HWND, POINT),
    Key(HWND, u32),
    Char(HWND, char),
    Mode(PanelMode),
    Launcher,
    Center,
    Clean,
    Outputs,
    Down(HWND, POINT),
    RightDown(HWND, POINT),
    Up,
    Move(POINT),
    Menu(HWND),
    Show,
    Taskbar,
    Resume,
    Display,
    Devices,
}
thread_local! { static EVENTS:RefCell<Vec<Event>>=const{RefCell::new(Vec::new())};
 static ANIMATIONS:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};
 static SYSTEM_MOTION:std::cell::Cell<Option<bool>>=const{std::cell::Cell::new(None)};
 static BROADCAST_OWNER:std::cell::Cell<HWND>=const{std::cell::Cell::new(null_mut())};
 static RESTART:u32=unsafe{RegisterWindowMessageW(w!("TaskbarCreated"))};
}
fn broadcast(owner: bool, msg: u32, wp: WPARAM, restart: u32) -> Option<Event> {
    if !owner {
        return None;
    }
    match msg {
        WM_DISPLAYCHANGE => Some(Event::Display),
        WM_POWERBROADCAST if wp == PBT_APMRESUMEAUTOMATIC as usize => Some(Event::Resume),
        WM_DEVICECHANGE if matches!(wp, 0x8000 | 0x8004 | 7) => Some(Event::Devices),
        _ if restart != 0 && msg == restart => Some(Event::Taskbar),
        _ => None,
    }
}
#[test]
fn shell_broadcasts_have_one_recipient_per_process() {
    let restart = 0xc123;
    for (msg, wp) in [
        (WM_DISPLAYCHANGE, 0),
        (WM_DEVICECHANGE, 7),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize),
        (restart, 0),
    ] {
        let deliveries = (0..32)
            .filter(|&i| broadcast(i == 3, msg, wp, restart).is_some())
            .count();
        assert_eq!(deliveries, 1);
    }
    assert!(matches!(
        broadcast(true, restart, 0, restart),
        Some(Event::Taskbar)
    ));
    assert!(matches!(
        broadcast(
            true,
            WM_POWERBROADCAST,
            PBT_APMRESUMEAUTOMATIC as usize,
            restart
        ),
        Some(Event::Resume)
    ));
    assert!(broadcast(true, WM_POWERBROADCAST, 0, restart).is_none());
    assert!(broadcast(true, 0, 0, 0).is_none());
}
unsafe extern "system" fn window_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_DRAWITEM | WM_MEASUREITEM)
        && wp == 0
        && crate::context_menu::handle(msg, lp)
    {
        return 1;
    }
    // Explorer, device, power and display broadcasts arrive once per top-level
    // window. Only the permanent tray owner should rebuild shared UI state.
    let owner = h == BROADCAST_OWNER.get();
    let event = match msg {
        WM_SETCURSOR if lp as u16 == HTCLIENT as u16 && crate::palette::set_cursor(h) => return 1,
        crate::winkey::SWITCH => Event::Switch(wp),
        WM_DROPFILES => {
            use std::os::windows::ffi::OsStringExt;
            let hd = wp as HDROP;
            let mut pt = POINT { x: 0, y: 0 };
            let mut files = vec![];
            let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
            if n <= 32
                && DragQueryPoint(hd, &mut pt) != 0
                && windows_sys::Win32::Graphics::Gdi::ClientToScreen(h, &mut pt) != 0
            {
                for i in 0..n {
                    let len = DragQueryFileW(hd, i, null_mut(), 0);
                    if len > 32767 {
                        files.clear();
                        break;
                    }
                    let mut buf = vec![0; len as usize + 1];
                    if DragQueryFileW(hd, i, buf.as_mut_ptr(), len + 1) != len {
                        files.clear();
                        break;
                    }
                    files.push(std::ffi::OsString::from_wide(&buf[..len as usize]).into());
                }
            }
            DragFinish(hd);
            Event::Files(h, pt, files)
        }
        WM_SETTINGCHANGE if owner => {
            SYSTEM_MOTION.set(None);
            return DefWindowProcW(h, msg, wp, lp);
        }
        WM_MOUSEACTIVATE if GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOACTIVATE as isize == 0 => {
            return MA_ACTIVATE as isize
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_KEYDOWN => Event::Key(h, wp as u32),
        WM_CHAR => Event::Char(h, char::from_u32(wp as u32).unwrap_or_default()),
        WM_MOUSEWHEEL => Event::Key(h, if ((wp >> 16) as i16) > 0 { 0x21 } else { 0x22 }),
        OPEN_CENTER => Event::Center,
        crate::winkey::LAUNCH => Event::Launcher,
        WM_HOTKEY if wp == 44 || wp == 45 => Event::Shelf(wp == 44),
        WM_HOTKEY if wp == 46 => Event::Clean,
        WM_HOTKEY if wp == 43 => Event::Center,
        WM_HOTKEY if wp == 41 => Event::Mode(PanelMode::Stock),
        WM_HOTKEY if wp == 42 => Event::Launcher,
        SWITCH_PANEL => Event::Mode(if wp == 1 {
            PanelMode::Custom
        } else {
            PanelMode::Stock
        }),
        WM_LBUTTONDOWN => Event::Down(h, cursor()),
        WM_RBUTTONDOWN => Event::RightDown(h, cursor()),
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
        _ => match broadcast(owner, msg, wp, RESTART.with(|id| *id)) {
            Some(event) => event,
            None => return DefWindowProcW(h, msg, wp, lp),
        },
    };
    EVENTS.with(|q| q.borrow_mut().push(event));
    isize::from(msg == WM_POWERBROADCAST)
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
            Self(entry)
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
    weather: &Weather,
    track: &crate::music::Track,
    audio: audio::State,
    stats: crate::metrics::Snapshot,
) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        item(menu, 23, "Настройки Neon Tokyo\tCtrl+Alt+N", false);
        if panel.is_none() {
            item(menu, 39, "Обновления Neon Tokyo", false);
        }
        if cfg.file_shelf {
            item(menu, 38, "Полка файлов", false);
        }
        divider(menu);
        if panel.is_none() {
            item(menu, 20, "Диспетчер задач", false);
            item(menu, 21, "Параметры Windows", false);
            item(menu, 22, "Проводник", false);
            if cfg.shortcuts {
                item(menu, 36, "Группы ярлыков\tCtrl+Alt+B", false);
            }
            if cfg.clipboard_history {
                item(menu, 37, "История буфера\tCtrl+Alt+V", false);
            }
            let sys = CreatePopupMenu();
            item(sys, 24, "Микшер громкости", false);
            item(sys, 25, "Bluetooth и устройства", false);
            item(sys, 26, "Питание и батарея", false);
            item(sys, 27, "Язык и регион", false);
            item(sys, 32, "Оформление Windows и Проводника", false);
            item(sys, 33, "Автоскрытие панели Windows", false);
            AppendMenuW(menu, MF_POPUP, sys as usize, w!("Система"));
            let power = CreatePopupMenu();
            item(power, 28, "Заблокировать", false);
            item(power, 29, "Перезагрузить…", false);
            item(power, 30, "Завершить работу…", false);
            AppendMenuW(menu, MF_POPUP, power as usize, w!("Питание"));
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
                    item(menu, 0, &format!("DIMM2 {a} °C · DIMM4 {b} °C"), false);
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
            if i == 3 && !track.title.is_empty() {
                item(menu, 34, "Изменить текст трека…", false);
                item(
                    menu,
                    35,
                    if track.lines.is_some() {
                        "Вернуть обложку трека"
                    } else {
                        "Показать текст трека"
                    },
                    false,
                );
                divider(menu);
            }
            if i == 2 {
                if let Some(err) = weather.error {
                    item(menu, 0, &err.label(), false);
                }
                if let Some(f) = &weather.value {
                    item(
                        menu,
                        0,
                        &format!(
                            "{} · {}{}",
                            f.condition,
                            if f.from_cache { "кэш " } else { "" },
                            f.at.format("%H:%M")
                        ),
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
            if i == 0 {
                item(menu, 31, "Редактировать события…", false);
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
        let cmd = if cfg.neon_menus {
            crate::context_menu::track(menu, p, owner)
        } else {
            let command = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                owner,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            command
        };
        PostMessageW(owner, WM_NULL, 0, 0);

        cmd as usize
    }
}

fn weather_enabled(cfg: &Settings) -> bool {
    !cfg.hidden[2] || (cfg.panel_mode == PanelMode::Custom && cfg.show_weather)
}
#[test]
fn weather_only_polls_for_a_consumer() {
    let mut cfg = Settings::new(Rect::new(0, 0, 2560, 1392));
    cfg.hidden[2] = true;
    cfg.panel_mode = PanelMode::Stock;
    assert!(!weather_enabled(&cfg));
    cfg.panel_mode = PanelMode::Custom;
    cfg.show_weather = true;
    assert!(weather_enabled(&cfg));
    cfg.show_weather = false;
    assert!(!weather_enabled(&cfg));
    cfg.hidden[2] = false;
    assert!(weather_enabled(&cfg));
}

struct Weather {
    value: Option<Forecast>,
    pending: Option<Receiver<Result<Forecast, Failure>>>,
    error: Option<Failure>,
    manual: bool,
    deadline: Instant,
    offline: bool,
    failures: usize,
}
impl Weather {
    fn new() -> Self {
        Self {
            value: Forecast::cached(),
            pending: None,
            deadline: Instant::now(),
            offline: true,
            error: None,
            manual: false,
            failures: 0,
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
                Err(_) => Err(Failure::Format),
            };
            self.error = match packet {
                Ok(f) if f.valid() => {
                    self.value = Some(f);
                    None
                }
                Ok(_) => Some(Failure::Format),
                Err(e) => Some(e),
            };
            self.offline = self.error.is_some();
            crate::health::record(crate::health::Event::Weather(!self.offline));
            if let Some(f) = &mut self.value {
                f.from_cache = self.offline;
            }
            self.pending = None;
            changed = true;
            let delay = if std::mem::take(&mut self.manual) && self.offline {
                0
            } else if self.error.is_some_and(Failure::transient) {
                self.failures = 0;
                30
            } else if self.offline {
                const BACKOFF: [u64; 4] = [30, 90, 300, 600];
                let seconds = BACKOFF[self.failures];
                self.failures = (self.failures + 1).min(BACKOFF.len() - 1);
                seconds
            } else {
                self.failures = 0;
                900
            };
            self.deadline = Instant::now() + Duration::from_secs(delay);
        }
        if Instant::now() >= self.deadline {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            if self.value.is_none() {
                self.offline = false;
                changed = true;
            }
            thread::spawn(move || {
                let _ = tx.send(Forecast::update());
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
    crate::motion::fraction(t)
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
    if !ANIMATIONS.get() {
        return false;
    }
    if let Some(value) = SYSTEM_MOTION.get() {
        return value;
    }
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        );
    }
    SYSTEM_MOTION.set(Some(enabled != 0));
    enabled != 0
}
pub(crate) fn audio_outputs() {
    EVENTS.with(|q| q.borrow_mut().push(Event::Outputs));
}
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
    island: crate::island::Island,
    profiles: crate::bindings::Profiles,
    clean: bool,
    safe: bool,
    player_time: Option<Instant>,
    player_auto: bool,
    usb: crate::indicators::Usb,
    schedule: crate::efficiency::Schedule,
    player: crate::player::Expanded,
    edge_tick: Instant,
    workspace: crate::workspace::Workspace,
    files: crate::file_bar::FileBar,
    normal_session: bool,
    refresh_rate: u32,
    customize: Option<mpsc::Receiver<Result<String, String>>>,
    hover: draw::PlayerHover,
    system_cursor: Option<crate::palette::CursorSession>,
    updater: crate::updates::Updater,
    center: crate::settings_ui::Center,
    pressed: Option<(usize, POINT)>,
    paused: bool,
    guard: crate::tray_guard::Guard,
    win: crate::winkey::Binding,
    drives: u32,
    temperatures: [bool; 3],
    toast: crate::notice::Toast,
    wall: Option<[u8; 3]>,
    poll_wall: Instant,
    wall_pending: Option<mpsc::Receiver<Option<[u8; 3]>>>,
    images: [Option<tiny_skia::Pixmap>; 4],
    fades: [Option<Fade>; 4],
    usage: [f32; 3],
    tray: Tray,
    widgets: [Layer; 4],
    extras: crate::extras::Extras,
    cfg: Settings,
    metrics: crate::metrics::Feed,
    fonts: draw::Fonts,
    weather: Weather,
    music: crate::music::Music,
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
        let widgets = ["Часы", "Нагрузка", "Погода", "Яндекс Музыка"]
            .map(|s| Layer::new(&format!("Neon Tokyo Rust · {s}"), true));
        BROADCAST_OWNER.set(widgets[0].hwnd);
        let tray = Tray::new(widgets[0].hwnd);
        let area = area();
        let safe = matches!(
            std::env::args().nth(1).as_deref(),
            Some("--safe-mode" | "--recovered")
        );
        let cfg = if safe {
            recovery_settings(area)
        } else {
            Settings::load_desktop(area)
        };
        ANIMATIONS.set(cfg.animations);
        crate::motion::configure(&cfg);
        crate::palette::select(&cfg, None, None);
        let mut dock = crate::dock::Dock::new();
        if cfg.panel_mode == PanelMode::Custom {
            crate::dock_apps::notifications_enabled(cfg.notifications && cfg.dock_badges);
            dock.prefetch();
        }
        let metrics = Metrics::worker();
        let stats = Default::default();
        let audio = audio::start(cfg.audio, cfg.media_only);
        let mut app = Self {
            island: Default::default(),
            profiles: Default::default(),
            clean: false,
            safe,
            player_time: None,
            player_auto: false,
            usb: Default::default(),
            schedule: Default::default(),
            player: Default::default(),
            edge_tick: Instant::now(),
            workspace: Default::default(),
            files: Default::default(),
            normal_session: false,
            refresh_rate: crate::pacing::desktop_hz(),
            customize: None,
            hover: Default::default(),
            system_cursor: Default::default(),
            center: crate::settings_ui::Center::new(),
            extras: crate::extras::Extras::new(),
            pressed: None,
            paused: false,
            drives: unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() },
            temperatures: [false; 3],
            toast: crate::notice::Toast::new(),
            guard: Default::default(),
            win: Default::default(),
            wall: None,
            poll_wall: Instant::now(),
            wall_pending: None,
            images: Default::default(),
            fades: Default::default(),
            usage: [0.; 3],
            tray,
            widgets,
            cfg,
            fonts: fonts.join().ok()??,
            metrics,
            weather: Weather::new(),
            music: crate::music::Music::new(),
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
        Some(app)
    }
    fn render(&mut self, i: usize) {
        self.draw_card(i, true);
    }
    fn draw_card(&mut self, i: usize, transition: bool) {
        if self.clean || self.extras.hidden(&self.cfg, i) {
            self.widgets[i].hide();
            if i == 3 {
                self.hover = Default::default();
            }
            self.fades[i] = None;
            self.images[i] = None;
            return;
        }
        if self.schedule.covered[i] {
            self.schedule.mark(i);
            return;
        }
        let r = self.cfg.panels[i];
        let image = self.extras.style(&self.cfg, i, &self.fonts, |fonts| {
            if i == 3 {
                fonts.player(r, &self.music.track)
            } else {
                fonts.card_base(
                    i,
                    r,
                    self.stats,
                    self.weather.value.as_ref(),
                    self.weather.offline,
                )
            }
        });
        let target = self.stats.usage.map(|v| v.unwrap_or_default() as f32);
        if let Some(old) = self.images[i].replace(image) {
            let image = self.images[i].as_ref().unwrap();
            if old.width() == image.width() && old.height() == image.height() {
                if old.data() == image.data() && (i != 1 || self.usage == target) {
                    if self.widgets[i].opacity() != draw::alpha(&self.cfg, i) {
                        self.widgets[i].present(r, draw::alpha(&self.cfg, i));
                    }
                    return;
                }
                if transition && animations_enabled() {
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
            draw::meters(&mut frame, target, &self.cfg, self.stats.vram);
            self.widgets[i].upload(r, &frame, draw::alpha(&self.cfg, i));
        } else if i == 3 {
            crate::palette::with_card(&self.cfg, 3, false, || {
                self.hover.upload(
                    image,
                    &mut self.widgets[3],
                    r,
                    self.music.track.mask,
                    draw::alpha(&self.cfg, 3),
                )
            });
        } else {
            self.widgets[i].upload(r, image, draw::alpha(&self.cfg, i));
        }
    }
    fn animate_cards(&mut self) -> bool {
        let now = Instant::now();
        let mut active = false;
        if !self.clean && !self.extras.hidden(&self.cfg, 3) && !self.schedule.covered[3] {
            let r = self.cfg.panels[3];
            let mask = self.music.track.mask;
            let p = cursor();
            let target = if self.drag.is_none()
                && p.x >= r.x
                && p.x < r.right()
                && p.y >= r.y
                && p.y < r.bottom()
                && unsafe { WindowFromPoint(p) } == self.widgets[3].hwnd
            {
                let (x, y) = self.cfg.card_point(3, r, (p.x, p.y));
                draw::PlayerHover::hit(x * 412 / r.w, y * 154 / r.h, mask)
            } else {
                None
            };
            self.hover
                .liked(self.music.track.liked, &self.music.track.key, now);
            if self.hover.update(now, target) && self.fades[3].is_none() {
                if let Some(base) = &self.images[3] {
                    crate::palette::with_card(&self.cfg, 3, false, || {
                        self.hover.upload(
                            base,
                            &mut self.widgets[3],
                            r,
                            mask,
                            draw::alpha(&self.cfg, 3),
                        )
                    });
                }
            }
            active = self.hover.moving();
        }
        for i in 0..4 {
            if self.schedule.covered[i] {
                // The uploaded surface can still contain a partial blend.
                if self.fades[i].take().is_some() {
                    self.images[i] = None;
                    self.schedule.mark(i);
                }
                continue;
            }
            let Some(f) = self.fades[i].as_mut() else {
                continue;
            };
            let elapsed = now.duration_since(f.start).as_secs_f32();
            let length = match i {
                1 => 0.32,
                3 => 0.26,
                _ => 0.18,
            };
            let image = self.images[i].as_ref().unwrap();
            let mix = (ease(elapsed / if i == 3 { length } else { 0.18 }) * 256.).round() as u16;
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
                draw::meters(&mut f.frame, self.usage, &self.cfg, self.stats.vram);
            }
            if i == 3 {
                crate::palette::with_card(&self.cfg, 3, false, || {
                    self.hover.paint(&mut f.frame, self.music.track.mask, false)
                });
            }
            self.widgets[i].upload(self.cfg.panels[i], &f.frame, draw::alpha(&self.cfg, i));
            if ease(elapsed / length) >= 1. {
                self.fades[i] = None
            } else {
                active = true
            }
        }
        active
    }
    fn repaint(&mut self) {
        self.extras.sync(&mut self.cfg, self.area);
        self.extras.repaint();
        for i in 0..4 {
            self.render(i)
        }
    }
    fn save(&self) {
        if !self.safe && self.profiles.persistent(&self.cfg).save().is_err() {
            crate::health::record(crate::health::Event::SaveFailed);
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
            &self.weather,
            &self.music.track,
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
            36 | 37 => {
                self.shelf.show(cmd == 37, &self.fonts);
                return;
            }
            38 => {
                self.files.toggle();
                return;
            }
            34 | 35 => {
                if self.music.text_file(cmd == 34).is_err() {
                    self.notify("Добавьте текст трека через Блокнот");
                }
                self.render(3);
                return;
            }
            2 => self.show(),
            3 => {
                self.weather.manual = self.weather.pending.is_some();
                self.weather.deadline = Instant::now();
            }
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
            5 => {
                cfg.extra_pos.fill(None);
                cfg.resize(cfg.scale, self.area, true)
            }
            6 => {
                cfg.extra_pos.fill(None);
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
            31 => {
                draw::events::edit();
                return;
            }
            39 => {
                self.center
                    .show_updates(&self.cfg, &self.fonts, &self.updater.status);
                return;
            }
            23 => {
                self.center.show(&self.cfg, &self.fonts);
                return;
            }
            24..=27 | 32 | 33 => unsafe {
                let target = match cmd {
                    24 => w!("ms-settings:apps-volume"),
                    25 => w!("ms-settings:bluetooth"),
                    26 => w!("ms-settings:powersleep"),
                    32 => w!("ms-settings:colors"),
                    33 => w!("ms-settings:taskbar"),
                    _ => w!("ms-settings:regionlanguage"),
                };
                ShellExecuteW(
                    null_mut(),
                    w!("open"),
                    target,
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
                return;
            },
            28..=30 => {
                if self.cfg.panel_mode == PanelMode::Custom {
                    self.dock.confirm_power(cmd, &self.fonts);
                } else {
                    power_action(cmd);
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
    fn panel_keys(&mut self) {
        self.shelf.bindings(self.widgets[0].hwnd, &self.cfg);
        let owner = self.widgets[0].hwnd;
        unsafe {
            BROADCAST_OWNER.set(null_mut());
            UnregisterHotKey(owner, 41);
            UnregisterHotKey(owner, 42);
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
        self.schedule.invalidate();
        self.player.invalidate();
        if !self.cfg.notifications {
            self.toast.hide()
        }
        crate::feedback::configure(&self.cfg);
        ANIMATIONS.set(self.cfg.animations);
        crate::motion::configure(&self.cfg);
        crate::palette::select(&self.cfg, self.music.track.accent, self.wall);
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
        self.save();
        self.repaint();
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
                self.win.sync(
                    if span.is_some() {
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
                if !self.cfg.switcher || span.is_none() {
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
    fn handle(&mut self, e: Event) {
        if let Event::Key(h, k @ (0x21 | 0x22)) = e {
            let i = self
                .widgets
                .iter()
                .position(|w| w.hwnd == h)
                .or_else(|| self.extras.index(h));
            if i.is_some_and(|i| self.extras.wheel(&self.cfg, i, k == 0x22)) {
                self.repaint();
                return;
            }
        }
        if let Event::Down(h, p) | Event::RightDown(h, p) = e {
            let right = matches!(e, Event::RightDown(..));
            self.dock.tray_press(h, p, right);
            self.others.each(|d| d.tray_press(h, p, right));
        }
        match e {
            Event::Files(h, _, paths) if self.files.owns(h) => self.files.accept(paths),
            Event::Down(h, p) if self.files.owns(h) => self.files.down(p),
            Event::Click(h, p) if self.files.owns(h) => self.files.click(p, false),
            Event::Menu(h) if self.files.owns(h) => self.files.click(cursor(), true),
            Event::Switch(cmd) => {
                if !self.paused && self.cfg.panel_mode == PanelMode::Custom && self.cfg.switcher {
                    self.switcher.input(cmd, &self.fonts)
                }
            }
            Event::Click(h, p) if self.indicators.owns(h) => {
                if let Some(x) = self.indicators.press(p) {
                    self.music.press(x, 118);
                    self.render(3);
                }
            }
            Event::Down(h, _) | Event::Menu(h) if self.indicators.owns(h) => {}
            Event::Shelf(clip) => {
                if !self.paused
                    && (if clip {
                        self.cfg.clipboard_history
                    } else {
                        self.cfg.shortcuts
                    })
                {
                    self.shelf.show(clip, &self.fonts);
                }
            }
            Event::Click(h, p) if self.shelf.owns(h) => self.shelf.click(p),
            Event::Key(h, k) if self.shelf.owns(h) => self.shelf.key(k),
            Event::Char(h, c) if self.shelf.owns(h) => self.shelf.character(c),
            Event::Down(h, _) | Event::Menu(h) if self.shelf.owns(h) || self.osd.owns(h) => {}
            Event::Click(h, _) if self.osd.owns(h) => {
                self.osd.dismiss();
                self.dock.outputs();
            }
            Event::Click(h, p) if self.extras.click(h, p) => {}
            Event::RightDown(..) => {}
            Event::Files(h, p, f) => self.others.route(h, &mut self.dock).files(h, p, f),
            Event::DockGroup(group) => {
                self.cfg.dock_set = group;
                self.dock.invalidate();
                self.others.each(|d| d.invalidate());
                self.save();
            }
            Event::Outputs => self.dock.outputs(),
            Event::Down(h, _) | Event::Menu(h) if self.island.owns(h) => {}
            Event::Click(h, p) if self.island.owns(h) => self.island.click(p, &mut self.music),
            Event::Clean => self.desktop.toggle_clean(),
            Event::Center => self.center.show(&self.cfg, &self.fonts),
            Event::Char(h, c) if self.center.owns(h) => self.center.character(c as u32),
            Event::Down(h, p) if self.center.owns(h) => self.center.down(p, &self.cfg),
            Event::Click(h, p) if self.center.owns(h) => {
                if self.center.click(p, &mut self.cfg, &self.fonts) {
                    self.apply_settings()
                }
            }
            Event::Key(h, k) if self.center.owns(h) => {
                if self.center.key(k, &mut self.cfg, &self.fonts) {
                    self.apply_settings()
                }
            }
            Event::Menu(h) if self.center.owns(h) => {}
            Event::Down(h, _) if self.player.owns(h) => {}
            Event::Click(h, p) if self.player.owns(h) => {
                if self.player.click(p, &mut self.music, &mut self.cfg) {
                    self.apply_settings();
                }
            }
            Event::Menu(h) if self.player.owns(h) => self.player.hide(),
            Event::Click(h, p) if self.pressed.is_some() => {
                if let Some((i, start)) = self.pressed.take() {
                    if self.widgets[i].hwnd == h
                        && (p.x - start.x).abs() <= 3
                        && (p.y - start.y).abs() <= 3
                    {
                        if i == 3 {
                            self.player_auto = false;
                            self.player_time = None;
                            self.player.toggle(
                                self.cfg.panels[3],
                                &self.fonts,
                                &self.music.track,
                                &self.cfg,
                            );
                            return;
                        }
                        if i == 2 {
                            let r = self.cfg.panels[i];
                            draw::weather_click(
                                self.cfg.card_point(i, r, (p.x, p.y)).0 * 412 / r.w,
                                self.cfg.card_point(i, r, (p.x, p.y)).1 * 154 / r.h,
                                self.weather.value.as_ref(),
                            );
                        } else {
                            if i == 0 {
                                let r = self.cfg.panels[i];
                                draw::clock_click(
                                    self.cfg.card_point(i, r, (p.x, p.y)).0 * 412 / r.w,
                                    self.cfg.card_point(i, r, (p.x, p.y)).1 * 154 / r.h,
                                );
                            } else {
                                draw::cycle_card(i);
                            }
                        }
                        self.render(i);
                    }
                }
            }
            Event::Click(h, p) => self
                .others
                .route(h, &mut self.dock)
                .click(h, p, &self.fonts),
            Event::Key(h, k)
                if h == self.widgets[3].hwnd
                    && self.music.track.lines.is_some()
                    && matches!(k, 0x21 | 0x22) =>
            {
                self.music.scroll_text(k == 0x22);
                self.render(3);
            }
            Event::Key(h, k) => self.others.route(h, &mut self.dock).key(h, k),
            Event::Char(h, c) => self.others.route(h, &mut self.dock).character(h, c),
            Event::Mode(m) => self.mode(m),
            Event::Launcher => {
                if self.cfg.panel_mode == PanelMode::Custom {
                    self.others
                        .each(|d| d.tray_press(null_mut(), cursor(), false));
                    self.dock.toggle(false, &self.fonts)
                }
            }
            Event::Show => self.show(),
            Event::Resume => {
                SYSTEM_MOTION.set(None);
                self.metrics.invalidate();
                self.weather.deadline = Instant::now();
                self.poll_wall = Instant::now();
                self.osd.devices_changed();
                self.guard.sync(null_mut());
                self.handle(Event::Display);
            }
            Event::Display => {
                self.switcher.cancel();
                self.player.hide();
                self.player_time = None;
                self.schedule.invalidate();
                for i in 0..4 {
                    self.schedule.mark(i);
                }
                self.extras.repaint();
                self.center.reposition();
                self.dock.invalidate();
                self.refresh_rate = crate::pacing::desktop_hz();
                self.others.rescan();
            }
            Event::Taskbar => {
                crate::health::record(crate::health::Event::ExplorerRestarted);
                self.others.rescan();
                self.tray.add();
                self.guard.sync(null_mut());
                if !self.paused {
                    self.panel_tick();
                }
            }
            Event::Devices => {
                self.usb.changed();
                self.osd.devices_changed();
                let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
                if mask != 0 {
                    for i in 0..26 {
                        let bit = 1 << i;
                        if (mask ^ self.drives) & bit != 0 {
                            let letter = (b'A' + i as u8) as char;
                            let state = if mask & bit != 0 {
                                "Подключён"
                            } else {
                                "Отключён"
                            };
                            self.notify(&format!("{state} диск {letter}"));
                        }
                    }
                    self.drives = mask;
                }
            }
            Event::Down(h, p) => {
                self.drag_origin = Some(p);
                self.pressed = None;
                self.others.route(h, &mut self.dock).down(h, p);
                if let Some(drag) = self.extras.down(h, p, &self.cfg) {
                    self.drag = Some(drag);
                    unsafe {
                        SetCapture(h);
                    }
                    return;
                }
                if let Some(i) = self.widgets.iter().position(|w| w.hwnd == h) {
                    if i < 3 {
                        self.pressed = Some((i, p));
                    }
                    if i == 3 {
                        let r = self.cfg.panels[i];
                        if self.music.press(
                            self.cfg.card_point(i, r, (p.x, p.y)).0 * 412 / r.w,
                            self.cfg.card_point(i, r, (p.x, p.y)).1 * 154 / r.h,
                        ) {
                            return;
                        }
                    }
                    if i == 3
                        && self.cfg.expand_player
                        && (p.y - self.cfg.panels[i].y) * 154 < self.cfg.panels[i].h * 75
                    {
                        self.pressed = Some((3, p));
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
                self.pressed = None;
                self.others.each(|d| d.up());
                self.dock.up();
                self.guides.hide();
                if let Some((i, _, _)) = self.drag.take() {
                    let moved = self.drag_origin.take().is_none();
                    unsafe {
                        ReleaseCapture();
                    }
                    if moved
                        && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } >= 0
                        && self.cfg.attach(i)
                    {
                        self.repaint();
                    }
                    if moved {
                        self.save();
                    }
                }
            }
            Event::Move(p) => {
                self.others.each(|d| d.drag(p));
                self.dock.drag(p);
                if let Some((_, start)) = self.pressed {
                    if (p.x - start.x).abs() <= 3 && (p.y - start.y).abs() <= 3 {
                        return;
                    }
                    self.pressed = None;
                }
                if let Some((i, dx, dy)) = self.drag {
                    if let Some(start) = self.drag_origin {
                        if (p.x - start.x).abs() <= 3 && (p.y - start.y).abs() <= 3 {
                            return;
                        }
                        let separate =
                            self.cfg.magnetic && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0;
                        if !self.cfg.can_drag(i, separate) {
                            return;
                        }
                        self.drag_origin = None;
                        if self.cfg.detach(i, separate) {
                            self.repaint()
                        }
                    }
                    if i >= 4 {
                        self.extras.drag(i - 4, p, dx, dy, &mut self.cfg);
                        self.extras.place_group(&self.cfg, i, &mut self.widgets);
                        self.guides.update(&self.cfg, i);
                        return;
                    }
                    let r = Rect {
                        x: p.x - dx,
                        y: p.y - dy,
                        ..self.cfg.panels[i]
                    };
                    let r = self.cfg.snap_widget(i, r, work_for(r));
                    if self.cfg.panels[i] != r {
                        self.cfg.panels[i] = r;
                        self.extras.moved(&mut self.cfg, i);
                        self.guides.update(&self.cfg, i);
                        self.extras.place_group(&self.cfg, i, &mut self.widgets);
                    }
                }
            }
            Event::Menu(h) => {
                if !self.others.route(h, &mut self.dock).context(h) {
                    self.menu(h)
                }
            }
        }
    }
    fn customize(&mut self, cmd: crate::settings_ui::Command) {
        use crate::settings_ui::Command::*;
        let message = match cmd {
            CheckUpdates | InstallUpdate => {
                if cmd == CheckUpdates {
                    self.updater.check();
                } else if self.updater.status.can_install {
                    self.save();
                    self.updater.install();
                }
                self.center.update_status(&self.updater.status);
                return;
            }
            ClearNow => {
                self.desktop.toggle_clean();
                return;
            }
            BindArtist | BindGame | BindWallpaper | Unbind => {
                self.profiles
                    .command(cmd, &self.cfg, self.area, &self.music.track);
                return;
            }
            Bench => {
                if self.customize.is_some() {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.customize = Some(rx);
                let cfg = self.cfg.clone();
                thread::spawn(move || {
                    let _ = tx.send(crate::bindings::bench(cfg));
                });
                return;
            }
            SaveWindows => self.workspace.save(),
            RestoreWindows => self.workspace.restore(),
            LockArt | FolderThemes => {
                if self.customize.is_some() {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.customize = Some(rx);
                let colors = [draw::ICE, draw::LILAC, draw::PINK].map(crate::palette::map);
                self.center.hide();
                std::thread::spawn(move || {
                    let out = if matches!(cmd, LockArt) {
                        crate::lock_art::choose(colors)
                    } else {
                        crate::folder_theme::choose(colors)
                    };
                    let _ = tx.send(out);
                });
                return;
            }
        };
        self.toast.show(&self.fonts, &message);
    }
    fn tick(&mut self) {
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
        if self.normal_session
            && self
                .profiles
                .update(&mut self.cfg, self.area, &self.music.track)
        {
            self.apply_settings();
            return;
        }
        self.extras.sync(&mut self.cfg, self.area);
        if !self.profiles.active() && crate::config::auto_scene(&mut self.cfg) {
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
            self.cfg.resize(self.cfg.scale, current, false);
            self.repaint();
        }
        let now = draw::local();
        let weather_changed =
            (weather_enabled(&self.cfg) || self.weather.pending.is_some()) && self.weather.tick();
        self.center.update_status(&self.updater.status);
        self.center.diagnostics(
            [self.stats.cpu_c, self.stats.gpu_c, self.stats.ram_c],
            self.audio.lock().unwrap().ready,
            self.weather.value.is_some() && !self.weather.offline,
            !self.music.track.title.is_empty(),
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
        self.island.tick(
            &self.cfg,
            &self.fonts,
            &self.music.track,
            paused || self.desktop.clean(),
        );
        if self.clean != self.desktop.clean() {
            self.clean = self.desktop.clean();
            self.panel_keys();
            if self.clean {
                self.player.hide();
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
        self.indicators.tick(
            &self.cfg,
            &self.fonts,
            &self.shell,
            &self.music.track,
            paused,
        );
        let suspend = paused && self.extras.game_mode(&self.cfg);
        {
            let mut sound = self.audio.lock().unwrap();
            sound.media = self.cfg.media_only;
            sound.enabled = self.cfg.audio && !suspend && self.cfg.panel_mode != PanelMode::Stock;
        }
        if paused {
            self.extras.hide_details();
            self.player.hide();
            if !suspend || self.extras.game_hud(&self.cfg) {
                if !suspend {
                    let _ = self.music.tick();
                }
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
        let track = self.music.track.key.clone();
        let changed = self.music.tick();
        if changed {
            crate::health::record(crate::health::Event::Player(self.music.track.mask != 0));
        }
        if changed {
            if self.music.track.key != track && !self.music.track.title.is_empty() {
                crate::visualizer::next_track(&self.cfg);
                self.dock
                    .notify(&format!("Музыка · {}", self.music.track.title));
                if self.cfg.notifications && self.cfg.music_pulse && self.music.track.playing {
                    self.toast.track(&self.fonts, &self.music.track);
                }
            }
            if self.music.track.key != track && !self.schedule.covered[3] {
                self.render(3);
            } else {
                self.schedule.mark(3);
            }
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
        if crate::palette::select(&self.cfg, self.music.track.accent, self.wall) {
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
        for i in 0..4 {
            if self.schedule.ready(&self.cfg, i) {
                self.render(i);
            }
        }
        if self.extras.hidden(&self.cfg, 3)
            || (self.drag.is_some() && self.pressed.is_none())
            || !self.cfg.expand_player
        {
            self.player.hide();
        } else {
            if self.cfg.player_hover {
                let h = unsafe { WindowFromPoint(cursor()) };
                let inside = h == self.widgets[3].hwnd || self.player.owns(h);
                let open = self.player.open();
                if (inside && !open) || (!inside && open && self.player_auto) {
                    let start = self.player_time.get_or_insert_with(Instant::now);
                    if start.elapsed() >= Duration::from_millis(if open { 360 } else { 520 }) {
                        self.player_auto = !open;
                        self.player_time = None;
                        self.player.toggle(
                            self.cfg.panels[3],
                            &self.fonts,
                            &self.music.track,
                            &self.cfg,
                        );
                    }
                } else {
                    self.player_time = None
                }
            } else if self.player_auto {
                self.player_auto = false;
                self.player.hide()
            }
            self.player.update(
                self.cfg.panels[3],
                &self.fonts,
                &self.music.track,
                &self.cfg,
            );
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
        let started = Instant::now();
        let mut pending_move = None;
        let mut clock = crate::pacing::Clock::new();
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
        if !smoke && !app.safe {
            crate::updates::healthy();
        }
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
                    if msg.message == START_MOVED && app.cfg.panel_mode == PanelMode::Classic {
                        app.shell.tick(&app.cfg);
                    }
                }
                let events = EVENTS.with(|q| mem::take(&mut *q.borrow_mut()));
                if !events.is_empty() {
                    clock.input();
                }
                for event in events {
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
                    && app.cfg.audio
                    && app.cfg.player_bars
                    && !app.schedule.covered[3]
                    && !app.extras.hidden(&app.cfg, 3)
                    && app.music.track.playing
                    && app.music.track.lines.is_none()
                    && visible(app.widgets[3].hwnd)
                    && app.fades[3].is_none()
                    && draw::player_levels(&levels)
                {
                    app.draw_card(3, false);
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
                ambient.update(&app.cfg, &levels, app.paused || !app.music.track.playing);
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
                            | app.island.animate(&app.fonts, &app.music.track)
                            | app.workspace.animate()
                            | app.player.animate(&levels)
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
                    Some(Duration::from_millis(45))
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
        BROADCAST_OWNER.set(null_mut());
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

pub(crate) fn power_action(action: usize) {
    unsafe {
        let prompt = match action {
            28 => w!("Заблокировать компьютер?"),
            29 => w!("Перезагрузить компьютер? Сохраните открытые документы."),
            30 => w!("Завершить работу компьютера? Сохраните открытые документы."),
            _ => return,
        };
        if MessageBoxW(
            null_mut(),
            prompt,
            w!("Neon Tokyo"),
            MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
        power_confirmed(action)
    }
}
pub(crate) fn power_confirmed(action: usize) {
    if !(28..=30).contains(&action) {
        return;
    }
    unsafe {
        if action == 28 {
            windows_sys::Win32::System::Shutdown::LockWorkStation();
            return;
        }
        let mut system = [0u16; 260];
        let len = windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            system.as_mut_ptr(),
            system.len() as u32,
        ) as usize;
        if len == 0 || len >= system.len() {
            return;
        }
        let path =
            std::path::PathBuf::from(String::from_utf16_lossy(&system[..len])).join("shutdown.exe");
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(path)
            .args([if action == 29 { "/r" } else { "/s" }, "/t", "0"])
            .creation_flags(0x08000000)
            .spawn();
    }
}

#[test]
fn weather_dns_recovers_without_long_backoff() {
    let mut state = Weather::new();
    state.value = None;
    for _ in 0..6 {
        let (tx, rx) = mpsc::channel();
        tx.send(Err(Failure::Network(
            windows_sys::Win32::Networking::WinHttp::ERROR_WINHTTP_NAME_NOT_RESOLVED,
        )))
        .unwrap();
        state.pending = Some(rx);
        let start = Instant::now();
        assert!(state.tick());
        assert!(state.offline);
        assert!(state.error.unwrap().label().contains("DNS"));
        assert!(state.deadline >= start + Duration::from_secs(30));
        assert!(state.deadline <= Instant::now() + Duration::from_secs(30));
    }
}
#[test]
fn weather_backoff_keeps_last_reading() {
    let mut state = Weather::new();
    let day = serde_json::json!({"low":-4,"high":0,"rain":false,"snow":true,"storm":false});
    let forecast:Forecast=serde_json::from_value(serde_json::json!({"at":crate::weather::now(),"temp":-1,"condition":"Snow","night":false,"days":[day,day,day]})).unwrap();
    state.value = Some(forecast.clone());
    let mut expected = -1;
    for secs in [30u64, 90, 300, 600, 600, 900, 30] {
        let (tx, rx) = mpsc::channel();
        let success = secs == 900;
        tx.send(if success {
            let mut f = forecast.clone();
            f.temp = 0;
            expected = 0;
            Ok(f)
        } else {
            Err(Failure::Format)
        })
        .unwrap();
        state.pending = Some(rx);
        let start = Instant::now();
        assert!(state.tick());
        assert_eq!(state.offline, !success);
        assert_eq!(state.value.as_ref().unwrap().temp, expected);
        assert_eq!(state.value.as_ref().unwrap().from_cache, !success);
        assert_eq!(state.error.is_none(), success);
        assert!(
            state.deadline >= start + Duration::from_secs(secs)
                && state.deadline <= Instant::now() + Duration::from_secs(secs)
        );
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
