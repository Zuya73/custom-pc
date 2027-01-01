use super::*;
use crate::events::{BroadcastOwner, TRAY};

// TrackPopupMenu owns a nested message loop. While setup is measuring the
// main loop, retain at most one request and never replay a stale click.
#[derive(Default)]
pub(super) struct StartupMenu(Option<(HWND, POINT, HWND, Instant)>);

impl StartupMenu {
    pub(super) fn intercept(&mut self, event: &Event, focus: HWND, now: Instant) -> bool {
        match *event {
            Event::Menu(h, p) => {
                self.0 = Some((h, p, focus, now));
                return true;
            }
            Event::Move(p) if self.0.is_some_and(|(_, at, _, _)| same_point(at, p)) => {}
            _ => self.0 = None,
        }
        false
    }

    pub(super) fn take(
        &mut self,
        focus: HWND,
        p: POINT,
        now: Instant,
        hit: impl FnOnce(POINT) -> HWND,
    ) -> Option<Event> {
        let (h, at, original_focus, since) = self.0.take()?;
        (focus == original_focus
            && same_point(at, p)
            && now.saturating_duration_since(since) <= Duration::from_secs(4)
            && (h.is_null() || hit(at) == h))
            .then_some(Event::Menu(h, at))
    }
}

fn same_point(a: POINT, b: POINT) -> bool {
    a.x.abs_diff(b.x) <= 3 && a.y.abs_diff(b.y) <= 3
}

#[test]
fn update_defers_only_an_unchanged_context_request() {
    let mut menu = StartupMenu::default();
    let h = 1usize as HWND;
    let p = POINT { x: -124, y: 680 };
    let begin = Instant::now();
    let ready = begin + Duration::from_secs(3);
    let ask = Event::Menu(h, p);
    assert!(menu.intercept(&ask, h, begin));
    assert!(!menu.intercept(&Event::Move(p), h, begin));
    assert!(matches!(
        menu.take(h, p, ready, |_| h),
        Some(Event::Menu(..))
    ));
    assert!(menu.take(h, p, ready, |_| h).is_none());
    for event in [
        Event::Down(h, p),
        Event::Key(h, 27, None),
        Event::Display,
        Event::Move(POINT { x: 0, y: 0 }),
    ] {
        assert!(menu.intercept(&ask, h, begin));
        assert!(!menu.intercept(&event, h, begin));
        assert!(menu.take(h, p, ready, |_| h).is_none());
    }
    menu.intercept(&ask, h, begin);
    assert!(menu.take(h, p, ready, |_| null_mut()).is_none());
    menu.intercept(&ask, h, begin);
    assert!(menu.take(null_mut(), p, ready, |_| h).is_none());
    menu.intercept(&ask, h, begin);
    assert!(menu
        .take(h, p, ready + Duration::from_secs(2), |_| h)
        .is_none());
    menu.intercept(&Event::Menu(null_mut(), p), h, begin);
    assert!(menu
        .take(h, p, ready, |_| panic!("tray has no HWND"))
        .is_some());
}

pub(super) struct Tray {
    entry: NOTIFYICONDATAW,
    _owner: BroadcastOwner,
}
impl Tray {
    pub(super) fn new(h: HWND) -> Self {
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
            Self {
                entry,
                _owner: BroadcastOwner::bind(h),
            }
        }
    }
    pub(super) fn add(&self) {
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.entry);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.entry);
            DestroyIcon(self.entry.hIcon);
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
    p: POINT,
    cfg: &Settings,
    panel: Option<usize>,
    weather: &Weather,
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
                    &weather
                        .value
                        .as_ref()
                        .map(|f| format!("{} · Яндекс Погода", f.city))
                        .unwrap_or_else(|| "Яндекс Погода".into()),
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
                item(menu, 40, "Выбрать город…", false);
                item(menu, 3, "Обновить прогноз", false);
                item(menu, 4, "Открыть Яндекс Погоду", false);
                divider(menu);
            }
            if i == 0 {
                item(menu, 31, "Редактировать события…", false);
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

impl App {
    pub(super) fn menu(&mut self, h: HWND, p: POINT) {
        let i = self.widgets.iter().position(|w| w.hwnd == h);
        let audio_state = *self.audio.lock().unwrap();
        let cmd = popup(
            self.widgets[0].hwnd,
            p,
            &self.cfg,
            i,
            &self.weather,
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
            2 => self.show(),
            3 => {
                self.weather.refresh();
            }
            4 => {
                let url = self
                    .weather
                    .value
                    .as_ref()
                    .map(Forecast::url)
                    .unwrap_or_else(|| URL.to_string());
                crate::launch::open(std::path::Path::new(&url));
                return;
            }
            5 => {
                cfg.extra_pos.fill(None);
                cfg.resize(cfg.scale, self.area, true, crate::layer::work_for)
            }
            6 => {
                cfg.extra_pos.fill(None);
                cfg.locked = [false; 4];
                cfg.resize(100, self.area, true, crate::layer::work_for)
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
            20..=22 | 24..=27 | 32 | 33 => {
                let target = match cmd {
                    20 => "taskmgr.exe",
                    21 => "ms-settings:",
                    22 => "explorer.exe",
                    24 => "ms-settings:apps-volume",
                    25 => "ms-settings:bluetooth",
                    26 => "ms-settings:powersleep",
                    32 => "ms-settings:colors",
                    33 => "ms-settings:taskbar",
                    _ => "ms-settings:regionlanguage",
                };
                crate::launch::open(std::path::Path::new(target));
                return;
            }
            31 => {
                draw::events::edit();
                return;
            }
            40 => {
                self.center.show_weather(&self.cfg, &self.fonts);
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
            28..=30 => {
                if self.cfg.panel_mode == PanelMode::Custom {
                    self.dock.confirm_power(cmd, &self.fonts);
                } else {
                    crate::power::power_action(cmd);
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
            n if SCALES.contains(&(n as i32)) => {
                cfg.resize(n as i32, self.area, false, crate::layer::work_for)
            }
            _ => return,
        }
        {
            let mut sound = self.audio.lock().unwrap();
            sound.enabled = self.cfg.audio;
            sound.media = self.cfg.media_only;
        }
        self.repaint();
        self.save();
    }
}
