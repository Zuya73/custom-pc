//! One native, keyboard-accessible control surface. Drawing and hit testing use
//! the same row model, so switching panel modes cannot leave invisible targets.
use crate::{
    config::{PanelMode, Rect, Settings, FRAME_RATES, SCALES, SCENES},
    draw::{
        circle, edge, fill, gradient, line, round, solid, text, Fonts, Ink, ICE, LILAC, PALE, PINK,
        WHITE,
    },
    layer::{area, cursor, Layer},
    palette::THEMES,
};
use std::time::Instant;
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[path = "city_dialog.rs"]
mod city_dialog;
#[path = "composition.rs"]
mod composition;
#[path = "effect_sample.rs"]
mod effect_sample;
#[path = "inspector.rs"]
mod inspector;
#[path = "journal.rs"]
mod journal;
#[path = "layout_editor.rs"]
mod layout_editor;
#[path = "new_settings.rs"]
mod new_settings;
#[path = "panel_sample.rs"]
mod panel_sample;
#[path = "studio.rs"]
mod studio;
#[path = "theme_file.rs"]
mod theme_file;
#[path = "settings_tools.rs"]
mod tools;
use crate::config::CARD_IDS;
use tools::{ORDER, PER_PAGE};
const W: i32 = 1190;
const H: i32 = 602;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    BindWallpaper,
    BindGame,
    Unbind,
    Bench,
    ClearNow,
    SaveWindows,
    RestoreWindows,
    LockArt,
    FolderThemes,
    CheckUpdates,
    InstallUpdate,
}
pub fn capture_layout(s: &Settings, area: Rect) -> Vec<u8> {
    serde_json::to_vec(&composition::Layout::capture(s, area)).unwrap_or_default()
}
pub fn apply_layout(s: &Settings, area: Rect, bytes: &[u8]) -> Option<Settings> {
    composition::Layout::read(bytes)?.apply(s, area)
}
pub fn choose_game() -> Option<String> {
    theme_file::choose_path(std::ptr::null_mut(), false, true, false, false)
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}
const BASE_ORDER: [usize; 20] = [
    0, 4, 17, 12, 1, 18, 2, 10, 13, 16, 15, 5, 3, 14, 11, 19, 6, 7, 8, 9,
];
const NAV: i32 = 32;
const TABS: [&str; 20] = [
    "Оформление",
    "Панель задач",
    "Виджеты",
    "Эквалайзер",
    "Цвет и форма",
    "Расположение",
    "Диагностика",
    "Профили",
    "Обновления",
    "Восстановление",
    "Ещё виджеты",
    "Управление",
    "Сценарии",
    "Инструменты",
    "Рабочий стол",
    "Редактор",
    "Стиль карточек",
    "Эффекты",
    "Окна и папки",
    "Игры и датчики",
];
const HINTS: [&str; 20] = [
    "Цвета, анимация и производительность",
    "Ctrl + Alt + Пробел открывает «Пуск» в режиме Neon",
    "Карточки можно перемещать прямо на рабочем столе",
    "Визуализация звука на рабочем столе",
    "Параметры темы меняются сразу после выбора",
    "При перемещении виджетов учитывается сетка монитора",
    "Пороги оповещений и состояние источников данных",
    "Профиль хранит внешний вид и расположение карточек",
    concat!(
        "Установлена версия ",
        env!("CARGO_PKG_VERSION"),
        "   ·   GitHub / Zuya73 / custom-pc"
    ),
    "Можно вернуть панель Windows и оставить виджеты",
    "Включите дополнительные карточки рабочего стола",
    "Поведение Neon в играх и при переключении окон",
    "Автосцена действует, пока окно приложения активно",
    "Steam, Discord, быстрые действия и корзина",
    "Системные события и управление ярлыками",
    "Тяните карточку или выберите её и нажмите на пустое место",
    "Индивидуальные параметры для каждой карточки",
    "Подсветка, движение и системные звуки Neon",
    "Сохранённое расположение можно восстановить по команде",
    "Дополнительные карточки и показатели во время игры",
];
const STYLES: [&str; 5] = ["Зеркало", "Волна", "Спектр", "Частицы", "Сияние"];

const MUTED: Ink = [184, 170, 208, 255];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    New(usize),
    SyncRefresh,
    PickCard,
    Lock(usize),
    ClockFormat,
    DateFormat,
    City,
    DayNames,
    Weight,
    Glow,
    Alpha,
    Group,
    ResetCard,
    Invoke(Command),
    DockEffects,
    FocusBorder,
    FileShelf,
    SoundFx,
    SoundVolume,
    AudioPulse,
    BassCards,
    Explorer,
    GameHud,
    SaveGame,
    ForgetGame,
    DockWidth,
    DockHeight,
    DockMargin,
    Scene,
    ApplyScene,
    Bind,
    Unbind,
    AutoScenes,
    DesktopToggle,
    DesktopGlow,
    DesktopIcons,
    Shortcuts,
    Clipboard,
    Caps,
    Language,
    EditorCard,
    Accent,
    Color,
    Radius,
    Background,
    Acrylic,
    Export,
    Import,
    Snap,
    Grid,
    StepSize,
    Extra(usize),
    Notes,
    VolumeOsd,
    GameMode,
    Switcher,
    Cursors,
    LiveWallpaper,
    SnapNow,
    Limit(usize),
    Updates,
    Preload,
    Releases,
    Motion,
    Notifications,
    Rate,
    Economy,
    Balanced,
    Mode,
    Weather,
    WinKey,
    Frame,
    Islands,
    Logo,
    Start,
    Tray,
    Scale,
    Card(usize),
    Align,
    Equalizer,
    Media,
    Style,
    Height,
    Opacity,
    Sensitivity,
    Decay,
    Profile,
    Store,
    Recall,
    Undo,
    Stock,
    Reset,
}
enum Control {
    Toggle(bool),
    Step(String),
    Button(&'static str),
}
type Row = (&'static str, Action, Control);

#[cfg(test)]
fn rows(tab: usize, s: &Settings, slot: usize) -> Vec<Row> {
    rows_for(tab, s, slot, 0)
}
fn rows_for(tab: usize, s: &Settings, slot: usize, card: usize) -> Vec<Row> {
    use Action::*;
    use Control::*;
    let mut list = Vec::new();
    if tab >= TABS.len() {
        return new_settings::rows(tab - TABS.len(), s, card);
    }
    match tab {
        0 => list.extend([
            (
                "Цветовая палитра",
                Accent,
                Step(THEMES[s.accent as usize].into()),
            ),
            ("Плавные переходы", Motion, Toggle(s.animations)),
            (
                "Всплывающие уведомления",
                Notifications,
                Toggle(s.notifications),
            ),
            (
                "Предел частоты кадров",
                Rate,
                Step(format!("{} FPS", s.fps)),
            ),
            (
                "Учитывать частоту монитора",
                SyncRefresh,
                Toggle(s.sync_refresh),
            ),
            ("Экономия ресурсов", Economy, Button("30 FPS")),
            ("Сбалансированный режим", Balanced, Button("60 FPS")),
        ]),
        1 => {
            let mode = match s.panel_mode {
                PanelMode::Custom => "Neon",
                PanelMode::Classic => "Классика",
                PanelMode::Stock => "Windows",
            };
            list.push(("Режим панели", Mode, Step(mode.into())));
            match s.panel_mode {
                PanelMode::Classic => list.extend([
                    ("Оформление панели", Frame, Toggle(s.dock)),
                    ("Отдельные блоки", Islands, Toggle(s.islands)),
                    ("Цветной логотип", Logo, Toggle(s.logo)),
                    ("Рамка меню «Пуск»", Start, Toggle(s.start)),
                    ("Рамка трея", Tray, Toggle(s.overflow)),
                ]),
                PanelMode::Custom => list.extend([
                    (
                        "Ширина ячейки",
                        DockWidth,
                        Step(format!("{} px", s.dock_width)),
                    ),
                    (
                        "Высота панели",
                        DockHeight,
                        Step(format!("{} px", s.dock_height)),
                    ),
                    (
                        "Отступ от края",
                        DockMargin,
                        Step(format!("{} px", s.dock_margin)),
                    ),
                    (
                        "Погода на панели без виджета",
                        Weather,
                        Toggle(s.show_weather),
                    ),
                    (
                        "Открывать «Пуск» Neon клавишей Win",
                        WinKey,
                        Toggle(s.win_key),
                    ),
                ]),
                PanelMode::Stock => {}
            }
        }
        2 => {
            list.push((
                "Масштаб всех карточек",
                Scale,
                Step(format!("{} %", s.scale)),
            ));
            for (i, name) in ["Часы", "Системный монитор", "Погода"]
                .into_iter()
                .enumerate()
            {
                list.push((name, Card(i), Toggle(!s.hidden[i])));
            }
            list.push(("Город для погоды", City, Button("Выбрать")));
            list.push(("Расположение", Align, Button("Выровнять справа")));
        }
        3 => list.extend([
            ("Эквалайзер", Equalizer, Toggle(s.audio)),
            ("Только при воспроизведении", Media, Toggle(s.media_only)),
            (
                "Визуализация",
                Style,
                Step(STYLES[s.spectrum_style as usize].into()),
            ),
            ("Высота", Height, Step(format!("{} %", s.spectrum_height))),
            (
                "Непрозрачность",
                Opacity,
                Step(format!("{} %", s.spectrum_opacity)),
            ),
            (
                "Чувствительность",
                Sensitivity,
                Step(format!("{} %", s.sensitivity)),
            ),
            ("Затухание", Decay, Step(format!("{} мс", s.spectrum_decay))),
        ]),
        4 => list.extend([
            (
                "Цветовая палитра",
                Accent,
                Step(THEMES[s.accent as usize].into()),
            ),
            ("Свой цвет", Color, Button("Выбрать цвет")),
            (
                "Скругление карточек",
                Radius,
                Step(format!("{} px", s.radius)),
            ),
            (
                "Непрозрачность фона карточек",
                Background,
                Step(format!("{} %", s.card_opacity)),
            ),
            ("Эффект стекла", Acrylic, Toggle(s.acrylic)),
            ("Тема в формате JSON", Export, Button("Экспорт")),
            ("Применить тему из файла", Import, Button("Импорт")),
        ]),
        5 => list.extend([
            ("Привязка к краям", Snap, Toggle(s.snap)),
            ("Перемещение по сетке", Grid, Toggle(s.grid)),
            ("Шаг сетки", StepSize, Step(format!("{} px", s.grid_step))),
            ("Выровнять по сетке", SnapNow, Button("Применить")),
        ]),
        12 => list.extend([
            ("Сценарий", Scene, Step(SCENES[s.scene as usize].into())),
            ("Применить сейчас", ApplyScene, Button("Применить")),
            ("Автосцены по приложению", AutoScenes, Toggle(s.auto_scenes)),
            ("Привязать к программе", Bind, Button("Выбрать .exe")),
            ("Убрать привязку", Unbind, Button("Отвязать")),
        ]),
        13 => list.extend([
            ("Steam", Extra(6), Toggle(s.extra[6])),
            ("Discord", Extra(7), Toggle(s.extra[7])),
            ("Быстрые действия", Extra(9), Toggle(s.extra[9])),
            ("Корзина", Extra(11), Toggle(s.extra[11])),
        ]),
        14 => list.extend([
            ("Индикация Caps Lock", Caps, Toggle(s.caps_osd)),
            ("Индикация языка ввода", Language, Toggle(s.language_osd)),
            (
                "Скрывать значки по двойному клику",
                DesktopToggle,
                Toggle(s.desktop_toggle),
            ),
            ("Подсветка ярлыков", DesktopGlow, Toggle(s.desktop_glow)),
            ("Оформление значков", DesktopIcons, Toggle(s.desktop_icons)),
            (
                "Группы ярлыков · Ctrl+Alt+B",
                Shortcuts,
                Toggle(s.shortcuts),
            ),
            (
                "Буфер обмена · Ctrl+Alt+V",
                Clipboard,
                Toggle(s.clipboard_history),
            ),
        ]),
        15 => list.push(("Выбранная карточка", EditorCard, Step("—".into()))),
        16 => list.extend([
            (
                "Карточка",
                PickCard,
                Step(layout_editor::LABELS[card].into()),
            ),
            (
                "Начертание",
                Weight,
                Step(["Исходное", "Полужирное", "Тонкое"][s.widget_font[card] as usize].into()),
            ),
            ("Свечение", Glow, Step(format!("{} %", s.widget_glow[card]))),
            (
                "Непрозрачность",
                Alpha,
                Step(format!("{} %", s.widget_alpha[card])),
            ),
            (
                "Стопка виджетов",
                Group,
                Step(if s.stacks[card] == 0 {
                    "Отдельно".into()
                } else {
                    format!("№ {}", s.stacks[card])
                }),
            ),
            ("Стиль этой карточки", ResetCard, Button("Сбросить")),
        ]),
        17 => list.extend([
            ("Эффекты панели", DockEffects, Toggle(s.dock_effects)),
            (
                "Подсветка активного окна",
                FocusBorder,
                Toggle(s.focus_border),
            ),
            ("Пульс в такт звуку", AudioPulse, Toggle(s.music_pulse)),
            ("Карточки реагируют на бас", BassCards, Toggle(s.bass_cards)),
            ("Звуки интерфейса", SoundFx, Toggle(s.sound_fx)),
            (
                "Громкость звуков Neon",
                SoundVolume,
                Step(format!("{} %", s.sound_volume)),
            ),
        ]),
        18 => list.extend([
            (
                "Расположение окон",
                Invoke(Command::SaveWindows),
                Button("Сохранить окна"),
            ),
            (
                "Последний снимок",
                Invoke(Command::RestoreWindows),
                Button("Вернуть окна"),
            ),
            ("Полка для файлов", FileShelf, Toggle(s.file_shelf)),
            (
                "Фон экрана блокировки",
                Invoke(Command::LockArt),
                Button("Обои блокировки"),
            ),
            ("Заголовок Проводника", Explorer, Toggle(s.explorer_style)),
            (
                "Изменить значок папки",
                Invoke(Command::FolderThemes),
                Button("Темы папок"),
            ),
        ]),
        19 => list.extend([
            ("Процессы", Extra(12), Toggle(s.extra[12])),
            ("Охлаждение и питание", Extra(13), Toggle(s.extra[13])),
            ("Игровой режим", GameMode, Toggle(s.game_mode)),
            ("Игровой HUD", GameHud, Toggle(s.game_hud)),
            (
                "Запомнить HUD и режим игры",
                SaveGame,
                Button("Выбрать .exe"),
            ),
            ("Забыть профиль игры", ForgetGame, Button("Выбрать .exe")),
        ]),
        10 => list.extend([
            ("Сеть", Extra(0), Toggle(s.extra[0])),
            ("Диски", Extra(1), Toggle(s.extra[1])),
            ("Заряд устройств", Extra(2), Toggle(s.extra[2])),
            ("Загрузки", Extra(3), Toggle(s.extra[3])),
            ("Игры", Extra(4), Toggle(s.extra[4])),
            ("Заметки", Extra(5), Toggle(s.extra[5])),
            ("Текст заметки", Notes, Button("Изменить")),
        ]),
        11 => list.extend([
            ("Громкость Neon", VolumeOsd, Toggle(s.volume_osd)),
            ("Игровой режим", GameMode, Toggle(s.game_mode)),
            (
                "Курсор Neon",
                Cursors,
                Step(
                    if !s.neon_cursors {
                        "Выкл."
                    } else if s.system_cursors {
                        "Windows"
                    } else {
                        "Только Neon"
                    }
                    .into(),
                ),
            ),
            ("Переключатель Alt + Tab", Switcher, Toggle(s.switcher)),
            (
                "Живая палитра Wallpaper Engine",
                LiveWallpaper,
                Toggle(s.live_wallpaper && s.accent == 4),
            ),
        ]),
        6 => list.extend([
            ("Уведомления", Notifications, Toggle(s.notifications)),
            (
                "Процессор",
                Limit(0),
                Step(format!("{} °C", s.temp_limits[0])),
            ),
            (
                "Видеокарта",
                Limit(1),
                Step(format!("{} °C", s.temp_limits[1])),
            ),
            (
                "Оперативная память",
                Limit(2),
                Step(format!("{} °C", s.temp_limits[2])),
            ),
        ]),
        8 => list.extend([
            (
                "Уведомлять о новых версиях",
                Updates,
                Toggle(s.release_notifications),
            ),
            ("Загружать заранее", Preload, Toggle(s.auto_update)),
            (
                "Проверить обновления",
                Invoke(Command::CheckUpdates),
                Button("Проверить"),
            ),
            (
                "Программа и компоненты",
                Invoke(Command::InstallUpdate),
                Button("Обновить всё"),
            ),
            ("Официальные версии", Releases, Button("GitHub Releases")),
        ]),
        7 => list.extend([
            ("Локальный профиль", Profile, Step(format!("№ {slot}"))),
            ("Записать текущие настройки", Store, Button("Сохранить")),
            ("Загрузить настройки", Recall, Button("Применить")),
        ]),
        _ => list.extend([
            ("До открытия этого окна", Undo, Button("Отменить правки")),
            ("Панель Windows", Stock, Button("Вернуть")),
            ("Все настройки Neon", Reset, Button("Сбросить")),
        ]),
    }
    list
}

fn cycle<T: Copy + PartialEq>(choices: &[T], value: T, dir: i32) -> T {
    let i = choices.iter().position(|v| *v == value).unwrap_or_default();
    choices[(i as i32 + dir).rem_euclid(choices.len() as i32) as usize]
}

struct Session {
    log: journal::Page,
    point: usize,
    city: Option<city_dialog::Editor>,
    server: Option<studio::ServerEdit>,
    redo: Vec<Settings>,
    history: std::collections::VecDeque<Settings>,
    command: Option<Command>,
    card: usize,
    editor: layout_editor::Editor,
    owner: HWND,
    dialog: Option<std::sync::mpsc::Receiver<theme_file::Reply>>,
    before: Settings,
    slot: usize,
    confirm: Option<Action>,
    message: &'static str,
}

impl Session {
    fn new(cfg: &Settings) -> Self {
        Self {
            card: 0,
            log: Default::default(),
            point: 0,
            city: None,
            server: None,
            redo: Vec::new(),
            history: Default::default(),
            command: None,
            editor: Default::default(),
            owner: std::ptr::null_mut(),
            dialog: None,
            before: cfg.clone(),
            slot: 1,
            confirm: None,
            message: "Изменения применяются сразу",
        }
    }
    fn clear(&mut self) {
        self.message = "Изменения применяются сразу";
        self.confirm = None;
    }
    fn change(&mut self, s: &mut Settings, action: Action, dir: i32, area: Rect) -> bool {
        use Action::*;
        if self.dialog.is_some() {
            return false;
        }
        let initial = s.clone();
        let confirmed = self.confirm == Some(action);
        self.clear();
        if matches!(
            action,
            Reset | Store | Recall | New(123) | Invoke(Command::Unbind)
        ) && !confirmed
        {
            self.confirm = Some(action);
            self.message = match action {
                New(123) => "Нажмите ещё раз, чтобы очистить журнал",
                Reset => "Нажмите ещё раз для сброса настроек",
                Invoke(Command::Unbind) => "Повторите для удаления активной или последней привязки",
                Store => "Нажмите ещё раз для перезаписи профиля",
                _ => "Нажмите ещё раз для загрузки профиля",
            };
            return false;
        }
        let step = |n: u8, amount: i32, min: i32, max: i32| {
            (n as i32 + dir * amount).clamp(min, max) as u8
        };
        match action {
            New(id) => new_settings::change(self, s, id, dir, area),
            Invoke(cmd) => self.command = Some(cmd),
            SyncRefresh => s.sync_refresh = !s.sync_refresh,
            DockEffects => s.dock_effects = !s.dock_effects,
            FocusBorder => s.focus_border = !s.focus_border,
            AudioPulse => s.music_pulse = !s.music_pulse,
            BassCards => s.bass_cards = !s.bass_cards,
            FileShelf => s.file_shelf = !s.file_shelf,
            Explorer => s.explorer_style = !s.explorer_style,
            GameHud => s.game_hud = !s.game_hud,
            SoundFx => s.sound_fx = !s.sound_fx,
            SoundVolume => s.sound_volume = step(s.sound_volume, 5, 0, 100),
            Lock(i) if i < 3 => s.locked[i] = !s.locked[i],
            Lock(_) => return false,
            ClockFormat => s.clock_12h = !s.clock_12h,
            DateFormat => s.short_date = !s.short_date,
            City => self.city = Some(city_dialog::Editor::new(&s.weather_city)),
            DayNames => s.relative_days = !s.relative_days,
            PickCard => self.card = cycle(&CARD_IDS, self.card, dir),
            Weight => {
                s.widget_font[self.card] =
                    (s.widget_font[self.card] as i32 + dir).rem_euclid(3) as u8
            }
            Glow => s.widget_glow[self.card] = step(s.widget_glow[self.card], 5, 0, 100),
            Alpha => s.widget_alpha[self.card] = step(s.widget_alpha[self.card], 5, 40, 100),
            Group => {
                s.stacks[self.card] = (s.stacks[self.card] as i32 + dir).rem_euclid(5) as u8;
                if s.stacks[self.card] != 0 {
                    s.column[self.card] = false;
                }
            }
            ResetCard => {
                s.widget_alpha[self.card] = 100;
                s.widget_font[self.card] = 0;
                s.widget_glow[self.card] = 0;
                s.widget_line[self.card] = 14;
                s.widget_blur[self.card] = 0;
                s.widget_zoom[self.card] = 100;
                s.widget_radius[self.card] = None;
                s.widget_accent[self.card] = None;
            }
            DockWidth => s.dock_width = (s.dock_width + dir * 2).clamp(38, 58),
            DockHeight => s.dock_height = (s.dock_height + dir).clamp(40, 48),
            DockMargin => s.dock_margin = (s.dock_margin + dir).clamp(0, 28),
            Caps => s.caps_osd = !s.caps_osd,
            Language => s.language_osd = !s.language_osd,
            DesktopToggle => s.desktop_toggle = !s.desktop_toggle,
            DesktopGlow => s.desktop_glow = !s.desktop_glow,
            DesktopIcons => s.desktop_icons = !s.desktop_icons,
            Shortcuts => s.shortcuts = !s.shortcuts,
            Clipboard => s.clipboard_history = !s.clipboard_history,
            Scene => s.scene = (s.scene as i32 + dir).rem_euclid(6) as u8,
            ApplyScene => {
                s.restore_scene();
                s.preset(s.scene as usize);
                self.message = "Сценарий применён · откат в разделе восстановления";
            }
            AutoScenes => s.auto_scenes = !s.auto_scenes,
            Unbind => {
                s.scene_apps[s.scene as usize].clear();
                self.message = "Привязка удалена";
            }
            SaveGame | ForgetGame => {
                let options = matches!(action, SaveGame).then(|| s.game_defaults());
                self.dialog = Some(theme_file::start(
                    self.owner,
                    theme_file::Request::Game(options),
                    s,
                ));
                self.message = "Выберите .exe игры без запуска";
            }
            Bind => {
                self.dialog = Some(theme_file::start(self.owner, theme_file::Request::Bind, s));
                self.message = "Выберите программу без запуска";
            }
            EditorCard => self.editor.cycle(s, dir),
            Accent => {
                s.gradient.clear();
                s.theme_override = false;
                s.accent = (s.accent as i32 + dir).rem_euclid(THEMES.len() as i32) as u8;
            }
            Notifications => s.notifications = !s.notifications,
            Radius => s.radius = step(s.radius, 1, 0, 32),
            Background => s.card_opacity = step(s.card_opacity, 5, 40, 100),
            Acrylic => s.acrylic = !s.acrylic,
            Snap => s.snap = !s.snap,
            Grid => s.grid = !s.grid,
            StepSize => s.grid_step = (s.grid_step + dir * 2).clamp(4, 48),
            Extra(i) => {
                if CARD_IDS.contains(&(i + 4)) {
                    s.extra[i] = !s.extra[i];
                }
            }
            Notes => crate::extras::edit_notes(),
            VolumeOsd => s.volume_osd = !s.volume_osd,
            GameMode => s.game_mode = !s.game_mode,
            Cursors => {
                let mode = if !s.neon_cursors {
                    0
                } else if s.system_cursors {
                    2
                } else {
                    1
                };
                let next = (mode + dir).rem_euclid(3);
                s.neon_cursors = next != 0;
                s.system_cursors = next == 2;
            }
            Switcher => s.switcher = !s.switcher,
            LiveWallpaper => {
                s.live_wallpaper = !(s.live_wallpaper && s.accent == 4);
                if s.live_wallpaper {
                    s.accent = 4;
                }
            }
            SnapNow => {
                s.align_grid();
                self.message = "Видимые карточки выровнены по сетке";
            }
            Limit(i) => s.temp_limits[i] = (s.temp_limits[i] + dir).clamp(35, 110),
            Updates => {
                s.release_notifications = !s.release_notifications;
                if !s.release_notifications {
                    s.auto_update = false;
                }
            }
            Preload => {
                s.auto_update = !s.auto_update;
                if s.auto_update {
                    s.release_notifications = true;
                }
            }
            Releases => {
                if !theme_file::releases(self.owner) {
                    self.message = "Не удалось открыть GitHub Releases"
                }
            }
            Color | Export | Import => {
                let request = match action {
                    Color => theme_file::Request::Color,
                    Export => theme_file::Request::Export,
                    _ => theme_file::Request::Import,
                };
                self.dialog = Some(theme_file::start(self.owner, request, s));
                self.message = "Выберите параметры в открывшемся окне";
            }
            Motion => s.animations = !s.animations,
            Rate => s.fps = cycle(&FRAME_RATES, s.fps, dir),
            Economy => {
                s.fps = 30;
                s.animations = false;
                s.media_only = true;
            }
            Balanced => {
                s.fps = 60;
                s.animations = true;
                s.media_only = false;
            }
            Mode => {
                s.panel_mode = cycle(
                    &[PanelMode::Custom, PanelMode::Classic, PanelMode::Stock],
                    s.panel_mode,
                    dir,
                )
            }
            WinKey => s.win_key = !s.win_key,
            Weather => s.show_weather = !s.show_weather,
            Frame => s.dock = !s.dock,
            Islands => s.islands = !s.islands,
            Logo => s.logo = !s.logo,
            Start => s.start = !s.start,
            Tray => s.overflow = !s.overflow,
            Scale => {
                let i = SCALES.iter().position(|n| *n == s.scale).unwrap_or(6);
                let next = (i as i32 + dir).clamp(0, SCALES.len() as i32 - 1);
                s.resize(SCALES[next as usize], area, false);
            }
            Card(i) if i < 3 => s.hidden[i] = !s.hidden[i],
            Card(_) => return false,
            Align => {
                s.extra_pos.fill(None);
                s.resize(s.scale, area, true);
            }
            Equalizer => s.audio = !s.audio,
            Media => s.media_only = !s.media_only,
            Style => {
                s.spectrum_style =
                    (s.spectrum_style as i32 + dir).rem_euclid(STYLES.len() as i32) as u8
            }
            Height => s.spectrum_height = step(s.spectrum_height, 5, 30, 100),
            Opacity => s.spectrum_opacity = step(s.spectrum_opacity, 5, 20, 100),
            Sensitivity => s.sensitivity = step(s.sensitivity, 10, 50, 200),
            Decay => s.spectrum_decay = (s.spectrum_decay as i32 + dir * 10).clamp(60, 300) as u16,
            Profile => self.slot = cycle(&[1, 2, 3], self.slot, dir),
            Store => {
                self.message = if s.save_profile(self.slot).is_ok() {
                    "Профиль сохранён"
                } else {
                    "Не удалось сохранить профиль"
                }
            }
            Recall => match Settings::profile(self.slot, area) {
                Some(mut saved) => {
                    saved.auto_update = s.auto_update;
                    saved.release_notifications = s.release_notifications;
                    *s = saved;
                    self.message = "Профиль загружен"
                }
                None => self.message = "Профиль пуст или повреждён",
            },
            Undo => {
                *s = self.before.clone();
                s.resize(s.scale, area, false);
                self.message = "Настройки восстановлены"
            }
            Stock => s.panel_mode = PanelMode::Stock,
            Reset => {
                *s = Settings::new(area);
                self.message = "Настройки сброшены"
            }
        }
        if initial == *s {
            return false;
        }
        self.remember(initial);
        true
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Search,
    Favorites,
    Star(usize),
    History,
    Redo,
    Try,
    Compare,
    Turn(i32),
    Close,
    Tab(usize),
    Row(usize, i32),
    Inspect(usize),
    Page(usize),
}

fn hit(x: i32, y: i32, list: &[Row]) -> Option<Hit> {
    if (W - 55..W - 11).contains(&x) && (13..55).contains(&y) {
        return Some(Hit::Close);
    }
    if (16..193).contains(&x) && (52..78).contains(&y) {
        return Some(if x > 153 { Hit::Favorites } else { Hit::Search });
    }
    if (16..193).contains(&x) && (502..586).contains(&y) {
        return Some(Hit::Turn(i32::from(x >= 105) + 2 * i32::from(y >= 543)));
    }
    if (599..730).contains(&x) && (14..49).contains(&y) {
        return Some(if x < 665 { Hit::History } else { Hit::Redo });
    }
    if (484..593).contains(&x) && (14..49).contains(&y) {
        return Some(Hit::Try);
    }
    if (981..1124).contains(&x) && (14..46).contains(&y) {
        return Some(Hit::Compare);
    }
    if (16..193).contains(&x) && y >= 78 {
        let i = (y - 78) / NAV;
        if i < PER_PAGE as i32 && (y - 78) % NAV < NAV - 1 {
            return Some(Hit::Tab(BASE_ORDER[i as usize]));
        }
    }
    if (225..730).contains(&x) && y >= 90 {
        let i = ((y - 90) / 53) as usize;
        if (y - 90) % 53 < 48 {
            let item = list.get(i)?;
            if (514..542).contains(&x) {
                return Some(Hit::Star(i));
            }
            let start = match item.2 {
                Control::Toggle(_) => 657,
                Control::Button(_) | Control::Step(_) => 543,
            };
            if x < start || (matches!(item.2, Control::Step(_)) && (588..676).contains(&x)) {
                return Some(Hit::Inspect(i));
            }
            return Some(Hit::Row(
                i,
                if matches!(item.2, Control::Step(_)) && x < 588 {
                    -1
                } else {
                    1
                },
            ));
        }
    }
    None
}

fn label(b: &mut Pixmap, f: &Fonts, s: &str, x: i32, y: i32, size: f32, ink: Ink) {
    let width = s
        .chars()
        .map(|c| f.semibold.metrics(c, size).advance_width)
        .sum::<f32>();
    text(
        b,
        &f.semibold,
        s,
        (x as f32 + width * 0.5, y as f32),
        size,
        0.,
        ink,
    )
}
fn tile(b: &mut Pixmap, x: i32, y: i32, w: i32, h: i32, color: Ink) {
    fill(
        b,
        &round(x as f32, y as f32, w as f32, h as f32, 11.),
        &solid(color),
        Transform::identity(),
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Diagnostics {
    temperatures: [Option<i32>; 3],
    audio: bool,
    weather: bool,
}
fn grid_preview(b: &mut Pixmap, f: &Fonts, cfg: &Settings) {
    let t = Transform::identity();
    tile(b, 225, 314, 505, 144, [28, 20, 45, 250]);
    let pitch = 5 + cfg.grid_step / 2;
    for x in (237..719).step_by(pitch as usize) {
        for y in (325..449).step_by(pitch as usize) {
            circle(
                b,
                x as f32,
                y as f32,
                1.,
                if cfg.grid {
                    [176, 156, 244, 125]
                } else {
                    [176, 156, 244, 40]
                },
                t,
            );
        }
    }
    let y = if cfg.grid { 325 + pitch } else { 341 };
    let x = if cfg.grid { 237 + pitch } else { 256 };
    let tile_w = if cfg.grid { (142 / pitch) * pitch } else { 131 };
    let tile_h = if cfg.grid { (68 / pitch) * pitch } else { 61 };
    let panel = round(x as f32, y as f32, tile_w as f32, tile_h as f32, 12.);
    fill(
        b,
        &panel,
        &gradient(
            x as f32,
            y as f32,
            tile_w as f32,
            tile_h as f32,
            &[[40, 22, 57, 236], [16, 11, 30, 242]],
        ),
        t,
    );
    line(b, &panel, &edge(W as f32, H as f32), 1.4, t);
    text(
        b,
        &f.semibold,
        "12:48",
        ((x + tile_w / 2) as f32, (y + tile_h / 2) as f32),
        24.,
        2.,
        WHITE,
    );
    if cfg.snap {
        let guide = tiny_skia::Rect::from_xywh((x + tile_w + 5) as f32, 322., 1., 127.).unwrap();
        b.fill_rect(guide, &solid(PINK), t, None);
    }
    tile(b, 429, 344, 282, 84, [28, 20, 45, 230]);
    label(
        b,
        f,
        if cfg.grid {
            "Сетка включена"
        } else {
            "Свободное перемещение"
        },
        442,
        365,
        15.,
        WHITE,
    );
    label(
        b,
        f,
        if cfg.snap {
            "Привязка в пределах 8 px"
        } else {
            "Привязка выключена"
        },
        442,
        390,
        13.,
        PALE,
    );
    label(
        b,
        f,
        "Закреплённые карточки не сдвигаются",
        442,
        412,
        12.,
        MUTED,
    );
}
struct View {
    search: tools::Search,
    nav: usize,
    compare: Option<i32>,
    split_drag: bool,
    slider: Option<tools::Slider>,
    phase: f32,
    pulse: Instant,
    wake: Instant,
    cache: inspector::Cache,
    usage: layout_editor::Usage,
    diag: Diagnostics,
    update: crate::updates::Status,
    session: Session,
    tab: usize,
    focus: Option<usize>,
    halo: Option<(i32, i32)>,
    halo_time: Instant,
    hover: Option<Hit>,
    selected: usize,
    page: usize,
}
impl View {
    fn new(cfg: &Settings) -> Self {
        Self {
            search: Default::default(),
            nav: 0,
            compare: None,
            split_drag: false,
            slider: None,
            phase: 0.,
            pulse: Instant::now(),
            wake: Instant::now(),
            cache: Default::default(),
            usage: Default::default(),
            diag: Diagnostics::default(),
            update: Default::default(),
            session: Session::new(cfg),
            tab: 0,
            focus: None,
            halo: None,
            halo_time: Instant::now(),
            hover: None,
            selected: 0,
            page: 0,
        }
    }
    fn select(&mut self, tab: usize) {
        self.session.editor.cancel();
        self.slider = None;
        let position = ORDER.iter().position(|t| *t == tab).unwrap_or_default();
        let tab = ORDER[position];
        self.nav = position / PER_PAGE;
        self.tab = tab;
        if tab == 31 {
            self.compare = None;
            self.session.log.page = 0;
        }
        self.selected = usize::from(tab == 2);
        self.page = 0;
        self.hover = None;
        match tab {
            2 => self.session.card = 0,
            10 => self.session.card = 4,
            13 => self.session.card = 10,
            19 => self.session.card = 16,
            _ => {}
        }
        self.focus = None;
        self.session.clear();
    }
    fn draw(&self, cfg: &Settings, f: &Fonts, list: &[Row]) -> Pixmap {
        let mut b = Pixmap::new(W as u32, H as u32).unwrap();
        let base = round(2., 2., (W - 4) as f32, (H - 4) as f32, 21.);
        fill(
            &mut b,
            &base,
            &gradient(
                0.,
                0.,
                690.,
                530.,
                &[[38, 23, 56, 255], [22, 15, 36, 255], [15, 11, 26, 255]],
            ),
            Transform::identity(),
        );
        line(
            &mut b,
            &base,
            &edge(W as f32, H as f32),
            1.5,
            Transform::identity(),
        );
        let brand = gradient(24., 30., 27., 15., &[ICE, LILAC, PINK]);
        for (i, h) in [12, 22, 17, 28, 11].into_iter().enumerate() {
            fill(
                &mut b,
                &round(25. + i as f32 * 6., 39. - h as f32 / 2., 4., h as f32, 2.),
                &brand,
                Transform::identity(),
            );
        }
        label(&mut b, f, "Neon Tokyo", 64, 38, 19., WHITE);
        tile(&mut b, 16, 53, 134, 25, [55, 39, 81, 224]);
        label(&mut b, f, "Поиск    Ctrl+F", 29, 65, 13., PALE);
        tile(&mut b, 155, 53, 38, 25, [65, 45, 91, 225]);
        tools::star(&mut b, 174, 65, true);
        for (position, &i) in ORDER
            .iter()
            .skip(self.nav * PER_PAGE)
            .take(PER_PAGE)
            .enumerate()
        {
            let name = tools::tab_name(i);
            let y = 78 + NAV * position as i32;
            let on = i == self.tab;
            if on || self.hover == Some(Hit::Tab(i)) {
                tile(
                    &mut b,
                    16,
                    y,
                    177,
                    NAV - 1,
                    if on {
                        [75, 48, 105, 230]
                    } else {
                        [57, 38, 82, 220]
                    },
                );
            }
            circle(
                &mut b,
                34.,
                (y + 14) as f32,
                if on { 4. } else { 2.5 },
                if on { PINK } else { MUTED },
                Transform::identity(),
            );
            label(
                &mut b,
                f,
                name,
                49,
                y + 14,
                15.,
                if on { WHITE } else { PALE },
            )
        }
        for (n, (x, name)) in [
            (16, "Стиль"),
            (106, "Виджеты"),
            (16, "Панель"),
            (106, "Система"),
        ]
        .into_iter()
        .enumerate()
        {
            tile(
                &mut b,
                x,
                505 + 41 * (n as i32 / 2),
                87,
                36,
                if n == self.nav {
                    [88, 58, 120, 255]
                } else {
                    [55, 39, 81, 224]
                },
            );
            text(
                &mut b,
                &f.semibold,
                name,
                ((x + 43) as f32, (522 + 41 * (n as i32 / 2)) as f32),
                14.,
                0.,
                if n == self.nav { WHITE } else { MUTED },
            );
        }
        tile(&mut b, 206, 25, 1, H - 50, [170, 130, 220, 53]);
        label(&mut b, f, tools::tab_name(self.tab), 229, 32, 22., WHITE);
        let hint = tools::hint(self.tab);
        let width = hint
            .chars()
            .map(|ch| f.semibold.metrics(ch, 14.).advance_width)
            .sum::<f32>();
        label(
            &mut b,
            f,
            hint,
            230,
            62,
            14. * (495. / width.max(495.)),
            MUTED,
        );
        tile(&mut b, 484, 16, 108, 31, [68, 44, 96, 230]);
        label(&mut b, f, "Примерить", 502, 31, 13., PALE);
        tile(&mut b, 667, 16, 63, 31, [55, 39, 81, 224]);
        label(
            &mut b,
            f,
            "Ctrl+Y",
            678,
            31,
            13.,
            if self.session.redo.is_empty() {
                MUTED
            } else {
                ICE
            },
        );
        tile(&mut b, 599, 16, 63, 31, [55, 39, 81, 224]);
        label(
            &mut b,
            f,
            "Ctrl+Z",
            614,
            31,
            13.,
            if self.session.history.is_empty() {
                MUTED
            } else {
                ICE
            },
        );
        if self.hover == Some(Hit::Close) {
            tile(&mut b, W - 51, 16, 36, 36, [161, 52, 111, 225]);
        }
        text(
            &mut b,
            &f.semibold,
            "×",
            ((W - 33) as f32, 32.),
            23.,
            0.,
            PALE,
        );

        for (i, (name, action, control)) in list.iter().enumerate() {
            let y = 90 + 53 * i as i32;
            let hot = matches!(self.hover,Some(Hit::Row(n,_)|Hit::Inspect(n)|Hit::Star(n)) if n==i)
                || self.focus == Some(i);
            let chosen = self.selected == i && !matches!(self.tab, 7..=9 | 15 | 16);
            let confirm = self.session.confirm == Some(*action);
            let tone = if confirm {
                PINK
            } else if hot {
                WHITE
            } else {
                PALE
            };
            tile(
                &mut b,
                225,
                y,
                505,
                48,
                if hot || chosen {
                    [65, 45, 91, 225]
                } else {
                    [52, 36, 73, 170]
                },
            );
            if chosen {
                tile(&mut b, 225, y + 11, 3, 26, PINK);
            }
            let range = tools::range(*action, cfg, self.session.card);
            let name_w = name
                .chars()
                .map(|ch| f.semibold.metrics(ch, 15.).advance_width)
                .sum::<f32>();
            label(
                &mut b,
                f,
                name,
                240,
                if range.is_some() { y + 15 } else { y + 24 },
                15. * (268. / name_w.max(268.)),
                if chosen { WHITE } else { tone },
            );
            if let Some(bounds) = range {
                tools::track(&mut b, 243, y + 34, 252, bounds);
            }
            if self.hover == Some(Hit::Star(i)) {
                tile(&mut b, 514, y + 10, 28, 28, [116, 72, 148, 220]);
            }
            tools::star_row(&mut b, cfg, *action, y, hot || chosen);
            match action {
                Action::Accent => {
                    for (i, ink) in [ICE, LILAC, PINK].into_iter().enumerate() {
                        circle(
                            &mut b,
                            395. + 19. * i as f32,
                            (y + 24) as f32,
                            8.,
                            ink,
                            Transform::identity(),
                        );
                    }
                    text(
                        &mut b,
                        &f.semibold,
                        &format!("{} / {}", cfg.accent as usize + 1, THEMES.len()),
                        (486., (y + 24) as f32),
                        13.,
                        0.,
                        MUTED,
                    );
                }
                Action::Color => {
                    let [r, g, blue] = cfg.custom_color;
                    let p = tiny_skia::PathBuilder::from_circle(433., (y + 24) as f32, 9.).unwrap();
                    let mut paint = tiny_skia::Paint::default();
                    paint.set_color_rgba8(r, g, blue, 255);
                    fill(&mut b, &p, &paint, Transform::identity());
                    label(
                        &mut b,
                        f,
                        &format!("#{r:02X}{g:02X}{blue:02X}"),
                        451,
                        y + 24,
                        14.,
                        WHITE,
                    );
                }
                Action::Limit(i) => {
                    let val = self.diag.temperatures[*i];
                    let display = val.map_or_else(|| "Нет данных".into(), |v| format!("{v} °C"));
                    label(
                        &mut b,
                        f,
                        &display,
                        422,
                        y + 15,
                        14.,
                        if val.is_some_and(|v| v >= cfg.temp_limits[*i]) {
                            PINK
                        } else {
                            ICE
                        },
                    );
                }
                _ => {}
            }
            match control {
                Control::Toggle(on) => {
                    tile(
                        &mut b,
                        671,
                        y + 13,
                        43,
                        22,
                        if *on { LILAC } else { [97, 81, 121, 255] },
                    );
                    circle(
                        &mut b,
                        if *on { 703. } else { 682. },
                        (y + 24) as f32,
                        8.,
                        if *on { [33, 18, 53, 255] } else { WHITE },
                        Transform::identity(),
                    );
                }
                Control::Step(value) => {
                    let value = if *action == Action::EditorCard {
                        self.session.editor.name(cfg)
                    } else {
                        value.as_str()
                    };
                    for (x, dir, symbol) in [(551, -1, "−"), (684, 1, "+")] {
                        tile(
                            &mut b,
                            x,
                            y + 9,
                            30,
                            30,
                            if self.hover == Some(Hit::Row(i, dir)) {
                                [126, 79, 157, 255]
                            } else {
                                [33, 21, 49, 255]
                            },
                        );
                        text(
                            &mut b,
                            &f.semibold,
                            symbol,
                            ((x + 15) as f32, (y + 23) as f32),
                            18.,
                            0.,
                            tone,
                        );
                    }
                    let width: f32 = value
                        .chars()
                        .map(|c| f.semibold.metrics(c, 14.).advance_width)
                        .sum();
                    text(
                        &mut b,
                        &f.semibold,
                        value,
                        (632., (y + 24) as f32),
                        14. * (92. / width.max(92.)),
                        0.,
                        WHITE,
                    );
                }
                Control::Button(name) => {
                    let city;
                    let name = if *action == Action::City {
                        city = city_dialog::caption(f, &cfg.weather_city);
                        city.as_str()
                    } else {
                        *name
                    };
                    let install = *action == Action::Invoke(Command::InstallUpdate);
                    let disabled = (install && !self.update.can_install)
                        || (*action == Action::Invoke(Command::CheckUpdates) && self.update.busy);
                    tile(
                        &mut b,
                        551,
                        y + 8,
                        163,
                        32,
                        if install && !disabled {
                            [109, 53, 152, 255]
                        } else {
                            [33, 22, 50, 245]
                        },
                    );
                    text(
                        &mut b,
                        &f.semibold,
                        if confirm {
                            "Подтвердить"
                        } else {
                            name
                        },
                        (632., (y + 24) as f32),
                        14.,
                        0.,
                        if disabled {
                            MUTED
                        } else if install {
                            WHITE
                        } else if confirm {
                            PINK
                        } else {
                            ICE
                        },
                    );
                }
            }
        }
        self.draw_inspector(&mut b, f, cfg, list);
        studio::paint(self, &mut b, f, cfg);
        if self.tab == 20 {
            let colors = [
                cfg.theme_colors[0],
                cfg.theme_colors[1],
                cfg.theme_colors[2],
                cfg.theme_surface,
                cfg.theme_text,
            ];
            for (i, color) in colors.iter().enumerate() {
                let x = 236. + (i as f32) * 98.;
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(color[0], color[1], color[2], 255);
                let swatch = round(x, 466., 84., 31., 6.);
                fill(&mut b, &swatch, &paint, Transform::identity());
                if i == cfg.theme_target as usize {
                    line(&mut b, &swatch, &solid(WHITE), 2., Transform::identity());
                }
                text(
                    &mut b,
                    &f.semibold,
                    ["Акцент 1", "Акцент 2", "Акцент 3", "Фон", "Текст"][i],
                    (x + 42., 514.),
                    13.,
                    0.,
                    PALE,
                );
            }
        }
        if self.tab == 15 {
            self.session.editor.draw(&mut b, f, cfg);
        }
        if self.tab == 5 {
            grid_preview(&mut b, f, cfg);
        }
        if self.tab == 12 {
            layout_editor::scenario(&mut b, f, cfg);
        }
        if matches!(self.tab, 2 | 10 | 13 | 19) {
            label(
                &mut b,
                f,
                "Нажмите на название, чтобы настроить карточку.",
                230,
                499,
                14.,
                MUTED,
            );
        }
        let info = match self.tab {
            11 => Some((
                "Wallpaper Engine",
                "Для палитры «Обои» Neon берёт цвета видимого рабочего стола.",
                "Живой режим обновляет их каждые 5 секунд, обычный — каждые 30.",
            )),
            0 => Some((
                "Быстрые режимы",
                "Экономия отключает переходы и оставляет спектр для медиа.",
                "Сбалансированный режим включает переходы и весь звук.",
            )),
            1 if cfg.panel_mode == PanelMode::Stock => Some((
                "Режимы панели",
                "Neon включает своё меню, док и правый блок.",
                "Классика добавляет цветные рамки к панели Windows.",
            )),
            8 => Some((
                if self.update.message.is_empty() {
                    "Neon Tokyo · GitHub Releases"
                } else {
                    self.update.message.as_str()
                },
                if cfg.release_notifications {
                    "Автопроверка при запуске и раз в 6 часов. Установка по кнопке."
                } else {
                    "Автопроверка выключена. Используйте кнопку «Проверить»."
                },
                if self.update.can_install {
                    "После установки обновления Neon перезапустится."
                } else {
                    "Здесь появляются стабильные версии программы и компонентов."
                },
            )),
            7 => Some((
                "Три независимых профиля",
                "Переключение номера выбирает место для записи.",
                "Чтобы использовать сохранённые настройки, нажмите «Применить».",
            )),
            9 => Some((
                "Что сохраняется",
                "Возврат к Windows сохраняет виджеты и их положение.",
                "Сброс не удаляет ваши профили и не меняет обои.",
            )),
            _ => None,
        };
        if self.tab == 6 {
            for (i, (name, state)) in [
                ("Аудиовыход", self.diag.audio),
                ("Погода", self.diag.weather),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 225 + i as i32 * 255;
                tile(&mut b, x, 319, 250, 73, [46, 34, 65, 136]);
                label(&mut b, f, name, x + 13, 339, 14., PALE);
                label(
                    &mut b,
                    f,
                    if state {
                        "Есть данные"
                    } else {
                        "Нет данных"
                    },
                    x + 13,
                    370,
                    14.,
                    if state { ICE } else { MUTED },
                );
            }
            label(
                &mut b,
                f,
                "В центре показаны текущие температуры, справа — пороги.",
                230,
                419,
                13.,
                MUTED,
            );
            label(&mut b, f, &self.usage.caption, 230, 444, 13., MUTED);
        }
        if self.tab == 30 {
            tile(&mut b, 225, 323, 505, 125, [46, 34, 65, 136]);
            label(
                &mut b,
                f,
                "Что сохраняется в файле JSON",
                240,
                346,
                15.,
                LILAC,
            );
            label(
                &mut b,
                f,
                "Тема включает цвета, форму и оформление эквалайзера.",
                240,
                374,
                14.,
                WHITE,
            );
            label(
                &mut b,
                f,
                "Композиция добавляет карточки, панель и эффекты.",
                240,
                397,
                14.,
                WHITE,
            );
            label(
                &mut b,
                f,
                "Приложения и пути остаются на этом ПК. Отмена — Ctrl+Z.",
                240,
                423,
                13.,
                MUTED,
            );
        }
        if let Some((head, a, bottom)) = info {
            if self.tab == 0 {
                label(&mut b, f, a, 230, 486, 13., MUTED);
                label(&mut b, f, bottom, 230, 511, 13., MUTED);
            } else {
                tile(&mut b, 225, 360, 505, 98, [46, 34, 65, 136]);
                label(&mut b, f, head, 240, 381, 15., LILAC);
                label(&mut b, f, a, 240, 410, 13., PALE);
                label(&mut b, f, bottom, 240, 432, 13., PALE);
            }
        }
        tile(&mut b, 226, 540, 502, 1, [178, 132, 211, 65]);
        label(
            &mut b,
            f,
            match self.tab {
                14 => "Текст из истории Windows читается при открытии",
                4 if cfg.accent == 22 && self.session.dialog.is_none() => {
                    "06 Сакура   ·   10 Лёд   ·   17 Закат   ·   21 Obsidian"
                }
                31 if self.session.confirm.is_none() => "Журнал очищается при выходе из Neon",
                _ => self.session.message,
            },
            231,
            566,
            13.,
            if self.session.confirm.is_some() {
                PINK
            } else {
                MUTED
            },
        );
        label(&mut b, f, "Esc   Закрыть", 638, 566, 13., PALE);
        if let Some((x, y)) = self.halo.filter(|_| !self.search.open && cfg.halo > 0) {
            tools::halo(&mut b, x, y, cfg.halo);
        }
        if let Some(city) = &self.session.city {
            city.paint(&mut b, f);
        }
        if let Some(server) = &self.session.server {
            server.paint(&mut b, f);
        }
        if self.search.open {
            self.paint_search(&mut b, f, cfg);
        }
        b
    }
}
// Use a single logical coordinate space for painting, dragging, and hit tests.
fn bounds(a: Rect) -> Rect {
    let k = (a.w as f32 / W as f32).min(a.h as f32 / H as f32).min(1.);
    let w = (W as f32 * k).round().max(1.) as i32;
    let h = (H as f32 * k).round().max(1.) as i32;
    Rect::new(a.x + (a.w - w) / 2, a.y + (a.h - h) / 2, w, h)
}
fn refit(current: Rect, work: Rect) -> Rect {
    let size = bounds(work);
    Rect::new(current.x, current.y, size.w, size.h).fit(work)
}
#[test]
fn settings_remain_accessible_after_monitor_change() {
    let first = bounds(Rect::new(0, 0, 2560, 1392));
    let small = Rect::new(0, 0, 800, 550);
    let r = refit(first, small);
    assert_eq!(r, r.fit(small));
    assert!(r.w <= small.w && r.h <= small.h);
    assert_eq!(
        local(
            r,
            POINT {
                x: r.x + r.w / 2,
                y: r.y + r.h / 2
            }
        )
        .0,
        W / 2
    );
    assert_eq!(refit(r, Rect::new(0, 0, 2560, 1392)).w, W);
}
fn local(r: Rect, p: POINT) -> (i32, i32) {
    (
        ((p.x - r.x) * W).div_euclid(r.w.max(1)),
        ((p.y - r.y) * H).div_euclid(r.h.max(1)),
    )
}
fn fit_image(img: Pixmap, r: Rect) -> Pixmap {
    if (r.w, r.h) == (W, H) {
        return img;
    }
    let mut dst = Pixmap::new(r.w as u32, r.h as u32).unwrap();
    dst.draw_pixmap(
        0,
        0,
        img.as_ref(),
        &tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        },
        Transform::from_scale(r.w as f32 / W as f32, r.h as f32 / H as f32),
        None,
    );
    dst
}
pub struct Center {
    trying: bool,
    frames: layout_editor::Frames,
    window: Layer,
    rect: Rect,
    view: Option<View>,
    last: Option<Settings>,
    displayed: Vec<Row>,
    opened: Instant,
    opening: bool,
    alpha: u8,
    drag: Option<(i32, i32)>,
}
impl Center {
    pub fn new() -> Self {
        let window = Layer::new("Neon Tokyo · Настройки", true);
        unsafe {
            SetWindowLongPtrW(window.hwnd, GWLP_USERDATA, 1);
            let style = GetWindowLongPtrW(window.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                window.hwnd,
                GWL_EXSTYLE,
                (style & !((WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize))
                    | WS_EX_APPWINDOW as isize,
            );
        }
        Self {
            window,
            trying: false,
            frames: Default::default(),
            rect: Rect::default(),
            view: None,
            last: None,
            displayed: Vec::new(),
            opened: Instant::now(),
            opening: false,
            alpha: 255,
            drag: None,
        }
    }
    pub fn character(&mut self, code: u32) {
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
    pub fn down(&mut self, p: POINT, cfg: &Settings) {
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
    pub fn invalidate(&mut self) {
        self.last = None;
    }
    pub fn update_status(&mut self, status: &crate::updates::Status) {
        if let Some(v) = self.view.as_mut() {
            if v.update != *status {
                v.update.clone_from(status);
                if v.tab == 8 {
                    self.last = None;
                }
            }
        }
    }
    pub fn show_weather(&mut self, cfg: &Settings, f: &Fonts) {
        self.show(cfg, f);
        if let Some(v) = self.view.as_mut() {
            if v.session.dialog.is_some() {
                return;
            }
            v.search.open = false;
            v.session.server = None;
            v.select(2);
            v.session.card = 2;
            let list = rows_for(2, cfg, v.session.slot, 2);
            if let Some(i) = list.iter().position(|row| row.1 == Action::City) {
                v.inspect(&list, i);
            }
            v.session.city = Some(city_dialog::Editor::new(&cfg.weather_city));
            self.last = None;
        }
        self.redraw(cfg, f);
    }
    pub fn show_updates(&mut self, cfg: &Settings, f: &Fonts, status: &crate::updates::Status) {
        self.show(cfg, f);
        if let Some(v) = self.view.as_mut() {
            v.select(8);
            v.update.clone_from(status);
        }
        self.redraw(cfg, f);
    }
    pub fn diagnostics(&mut self, temperatures: [Option<i32>; 3], audio: bool, weather: bool) {
        if let Some(v) = self.view.as_mut() {
            let diag = Diagnostics {
                temperatures,
                audio,
                weather,
            };
            if v.diag != diag && v.tab == 6 {
                self.last = None;
            }
            v.diag = diag;
        }
    }
    pub fn take_command(&mut self) -> Option<Command> {
        self.view.as_mut()?.session.command.take()
    }
    pub fn frame(&mut self, ms: f32) {
        self.frames.sample(ms);
    }
    pub fn poll(&mut self, cfg: &mut Settings) -> bool {
        use theme_file::Reply;
        let Some(v) = self.view.as_mut() else {
            return false;
        };
        if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } >= 0 {
            v.split_drag = false;
            if let Some(drag) = v.slider.take() {
                self.last = None;
                if drag.draft != *cfg {
                    v.session.remember(std::mem::replace(cfg, drag.draft));
                    return true;
                }
            }
        }
        if v.tab == 6 && !v.search.open && v.usage.update() {
            self.last = None;
        }
        if v.tab == 15
            && v.session.editor.dragging()
            && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } >= 0
        {
            self.last = None;
            let (x, y) = local(self.rect, cursor());
            let old = cfg.clone();
            let changed = v.session.editor.finish(cfg, x, y);
            if changed {
                v.session.remember(old);
            }
            return changed;
        }
        let Some(dialog) = v.session.dialog.as_ref() else {
            return false;
        };
        let reply = match dialog.try_recv() {
            Ok(reply) => reply,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => Reply::Status("Диалог недоступен"),
        };
        v.session.dialog = None;
        self.last = None;
        let previous = cfg.clone();
        let changed = match reply {
            Reply::Font(path) => {
                cfg.font_file = path;
                v.session.message = "Локальный шрифт выбран";
                true
            }
            Reply::Paint(6, rgb) => {
                studio::recolor(cfg, v.session.point, rgb);
                true
            }
            Reply::Paint(7, rgb) => {
                cfg.widget_accent[v.session.card] = Some(rgb);
                true
            }
            Reply::Paint(target, rgb) => new_settings::paint_color(cfg, target, rgb),
            Reply::Status(msg) => {
                v.session.message = msg;
                false
            }
            Reply::Game(path, options) => {
                let changed = cfg.set_game(&path, options);
                v.session.message = match (changed, options.is_some()) {
                    (true, true) => "HUD и режим сохранены для выбранной игры",
                    (true, false) => "Профиль игры удалён",
                    (false, true) => "Не удалось сохранить профиль",
                    (false, false) => "Для этой игры профиль не найден",
                };
                changed
            }
            Reply::Bind(path) => {
                cfg.bind_scene(path);
                v.session.message = "Приложение привязано · автосцены включены";
                true
            }
            Reply::Color(rgb) => {
                cfg.gradient.clear();
                cfg.theme_override = false;
                cfg.custom_color = rgb;
                cfg.accent = 5;
                v.session.message = "Цвет применён";
                true
            }
            Reply::Layout(layout) => {
                if let Some(next) = layout.apply(cfg, area()) {
                    *cfg = next;
                    v.session.message = "Композиция применена · Ctrl+Z для отмены";
                    true
                } else {
                    v.session.message = "Неверный формат композиции";
                    false
                }
            }
            Reply::Import(theme) => {
                theme.apply(cfg);
                v.session.message = "Тема применена";
                true
            }
        };
        if changed {
            v.session.remember(previous);
        }
        changed
    }
    pub fn owns(&self, h: HWND) -> bool {
        h == self.window.hwnd
    }
    pub fn hide(&mut self) {
        self.trying = false;
        self.window.hide();
        self.view = None;
        self.last = None;
        self.drag = None;
    }
    pub fn reposition(&mut self) {
        if let Some(view) = self.view.as_mut() {
            // Cancel drafts in the old coordinate space, retain the current page.
            self.drag = None;
            view.slider = None;
            view.split_drag = false;
            view.session.editor.cancel();
            self.rect = refit(self.rect, area());
            self.last = None;
        }
    }
    pub fn show(&mut self, cfg: &Settings, f: &Fonts) {
        if self.view.is_none() {
            let a = area();
            self.rect = bounds(a);
            let mut view = View::new(cfg);
            view.session.owner = self.window.hwnd;
            self.view = Some(view);
            self.opened = Instant::now();
            self.opening = cfg.animations && crate::ui::animations_enabled();
            self.alpha = if self.opening { 64 } else { 255 };
        }
        self.redraw(cfg, f);
        self.window.place(self.rect, HWND_NOTOPMOST);
        unsafe {
            SetForegroundWindow(self.window.hwnd);
            SetFocus(self.window.hwnd);
        }
    }
    fn redraw(&mut self, cfg: &Settings, f: &Fonts) {
        if let Some(view) = self.view.as_ref() {
            let show = view.slider.as_ref().map_or(cfg, |d| &d.draft);
            self.displayed = rows_for(view.tab, show, view.session.slot, view.session.card);
            if view.tab == 33 {
                let n = if show.gradient.is_empty() {
                    3
                } else {
                    show.gradient.len()
                };
                self.displayed[0].2 =
                    Control::Step(format!("{} / {}", (view.session.point + 1).min(n), n));
            }
            let mut img = if view.slider.is_some() {
                crate::palette::preview(show, || view.draw(show, f, &self.displayed))
            } else {
                view.draw(cfg, f, &self.displayed)
            };
            if view.tab == 6 && !view.search.open {
                self.frames.draw(&mut img, f, cfg.fps);
            }
            let img = fit_image(img, self.rect);
            self.window.upload(self.rect, &img, self.alpha);
            self.last = Some(cfg.clone());
        }
    }
    pub fn click(&mut self, p: POINT, cfg: &mut Settings, f: &Fonts) -> bool {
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
    pub fn key(&mut self, key: u32, cfg: &mut Settings, f: &Fonts) -> bool {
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
    pub fn tick(&mut self, cfg: &Settings, f: &Fonts) -> bool {
        let Some(v) = self.view.as_mut() else {
            return false;
        };
        if self.trying {
            if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0 {
                return true;
            }
            self.trying = false;
            self.window.present(self.rect, self.alpha);
            self.last = None;
        }
        if v.tab == 31 && v.session.log.refresh() {
            self.last = None;
        }
        if v.tab == 15 && crate::backdrop::poll(cfg.wallpaper_preview) {
            self.last = None;
        }
        let p = cursor();
        let (x, y) = local(self.rect, p);
        if v.session.city.is_none()
            && v.session.server.is_none()
            && !v.search.open
            && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0
        {
            if let Some(drag) = v.slider.as_mut() {
                if drag.motion(cfg, x, area()) || self.last.is_none() {
                    self.redraw(cfg, f);
                }
                return true;
            }
            if v.split_drag {
                let next = Some((x - 756).clamp(0, 412));
                if v.compare != next || self.last.is_none() {
                    v.compare = next;
                    self.redraw(cfg, f);
                }
                return true;
            }
            if v.tab == 15
                && (v.session.editor.dragging()
                    || (layout_editor::contains(x, y)
                        && unsafe { WindowFromPoint(p) } == self.window.hwnd))
            {
                if v.session.editor.motion(cfg, x, y) {
                    self.redraw(cfg, f);
                }
                return true;
            }
            if let Some((x, y)) = self.drag {
                if (p.x - x, p.y - y) != (self.rect.x, self.rect.y) {
                    let next = Rect::new(p.x - x, p.y - y, self.rect.w, self.rect.h).fit(area());
                    if next != self.rect {
                        self.rect = next;
                        self.alpha = 255;
                        self.window.present(next, self.alpha);
                        self.opening = false;
                    }
                }
                return true;
            }
            if (0..W - 55).contains(&x)
                && (0..74).contains(&y)
                && hit(x, y, &[]).is_none()
                && unsafe { WindowFromPoint(p) } == self.window.hwnd
            {
                self.drag = Some((p.x - self.rect.x, p.y - self.rect.y));
                return true;
            }
        } else {
            self.drag = None
        }
        let hot = if v.session.city.is_some()
            || v.search.open
            || unsafe { GetForegroundWindow() } != self.window.hwnd
        {
            None
        } else {
            v.pick(cfg, &self.displayed, x, y)
        };
        if v.halo_time.elapsed().as_millis() >= 33 {
            let point = (cfg.halo > 0
                && cfg.animations
                && !v.search.open
                && (0..W).contains(&x)
                && (0..H).contains(&y)
                && unsafe { GetForegroundWindow() } == self.window.hwnd
                && crate::ui::animations_enabled())
            .then_some((x, y));
            if point != v.halo {
                v.halo = point;
                self.last = None;
            }
            v.halo_time = Instant::now();
        }
        if hot != v.hover {
            v.wake = Instant::now();
        }
        if v.session.city.is_none()
            && !v.search.open
            && cfg.animations
            && v.wake.elapsed().as_secs() < 8
            && v.pulse.elapsed().as_millis() >= 55
            && unsafe { GetForegroundWindow() } == self.window.hwnd
            && v.animates(cfg, &self.displayed)
            && crate::ui::animations_enabled()
        {
            v.phase += v.pulse.elapsed().as_secs_f32().min(0.10);
            v.pulse = Instant::now();
            self.last = None;
        }
        if hot != v.hover || self.last.as_ref() != Some(cfg) {
            v.hover = hot;
            self.redraw(cfg, f);
        }
        if self.opening {
            let t = crate::motion::fraction(self.opened.elapsed().as_secs_f32() / 0.16);
            let alpha = 255 - (191. * (1. - t)) as u8;
            if self.alpha != alpha {
                self.alpha = alpha;
                self.window.present(self.rect, alpha);
            }
            self.opening = alpha < 255;
        }
        self.opening
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_style_is_independent_and_commands_are_queued() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(a);
        let mut v = Session::new(&s);
        assert!(!v.change(&mut s, Action::PickCard, -1, a));
        assert_eq!(v.card, 17);
        for (action, dir) in [
            (Action::Weight, 1),
            (Action::Group, -1),
            (Action::Alpha, -1),
            (Action::Glow, 1),
        ] {
            assert!(v.change(&mut s, action, dir, a));
        }
        assert_eq!(
            (
                s.widget_font[17],
                s.stacks[17],
                s.widget_alpha[17],
                s.widget_glow[17]
            ),
            (1, 4, 95, 5)
        );
        assert_eq!(
            (
                s.widget_font[0],
                s.stacks[0],
                s.widget_alpha[0],
                s.widget_glow[0]
            ),
            (0, 0, 100, 0)
        );
        assert!(v.change(&mut s, Action::ResetCard, 1, a));
        assert_eq!(
            (
                s.widget_font[17],
                s.stacks[17],
                s.widget_alpha[17],
                s.widget_glow[17]
            ),
            (0, 4, 100, 0)
        );
        for cmd in [
            Command::SaveWindows,
            Command::RestoreWindows,
            Command::LockArt,
            Command::FolderThemes,
        ] {
            assert!(!v.change(&mut s, Action::Invoke(cmd), 1, a));
            assert_eq!(v.command.take(), Some(cmd));
        }
    }
    #[test]
    fn cursor_scope_roundtrip() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(a);
        let mut v = View::new(&s);
        for (dir, local, system) in [
            (1, true, false),
            (1, true, true),
            (1, false, false),
            (-1, true, true),
            (-1, true, false),
        ] {
            assert!(v.session.change(&mut s, Action::Cursors, dir, a));
            assert_eq!((s.neon_cursors, s.system_cursors), (local, system));
        }
    }
    #[test]
    fn frame_rate_picker_wraps_high_refresh() {
        let a = Rect::new(0, 0, 2560, 1440);
        let mut cfg = Settings::new(a);
        let mut view = View::new(&cfg);
        cfg.fps = 90;
        for rate in [120, 144, 165, 30] {
            assert!(view.session.change(&mut cfg, Action::Rate, 1, a));
            assert_eq!(cfg.fps, rate);
        }
    }
    #[test]
    fn sidebar_routes_every_page() {
        for (i, &id) in ORDER.iter().enumerate() {
            assert_eq!(ORDER.iter().filter(|&&other| other == id).count(), 1);
            let mut v = View::new(&Settings::new(Rect::new(0, 0, 1920, 1080)));
            v.select(id);
            let cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
            assert_eq!(
                v.pick(
                    &cfg,
                    &rows(id, &cfg, 1),
                    30,
                    92 + NAV * (i % PER_PAGE) as i32
                ),
                Some(Hit::Tab(id))
            );
        }
    }
    #[test]
    fn update_settings_migrate_and_respect_opt_out() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut old = serde_json::to_value(Settings::new(a)).unwrap();
        old.as_object_mut().unwrap().remove("release_notifications");
        let mut s: Settings = serde_json::from_value(old).unwrap();
        assert!(s.release_notifications && !s.auto_update);
        let mut v = Session::new(&s);
        assert!(v.change(&mut s, Action::Preload, 1, a));
        assert!(s.auto_update && s.release_notifications);
        assert!(v.change(&mut s, Action::Updates, 1, a));
        let s: Settings = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        assert!(!s.auto_update && !s.release_notifications);
    }
    #[test]
    fn controls_match_all_modes() {
        let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
        for mode in [PanelMode::Classic, PanelMode::Custom, PanelMode::Stock] {
            s.panel_mode = mode;
            for tab in ORDER {
                let list = rows(tab, &s, 1);
                assert!(!list.is_empty() && list.len() <= 7);
                for (n, item) in list.iter().enumerate() {
                    let y = 90 + 53 * n as i32 + 24;
                    assert!(hit(700, y, &list) == Some(Hit::Row(n, 1)));
                    if matches!(item.2, Control::Step(_)) {
                        assert!(hit(562, y, &list) == Some(Hit::Row(n, -1)));
                    }
                    assert!(hit(562, y + 26, &list).is_none());
                }
            }
        }
    }
    #[test]
    fn accent_picker_visits_every_theme() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut cfg = Settings::new(area);
        let mut session = Session::new(&cfg);
        for (i, title) in THEMES.iter().enumerate() {
            assert_eq!(cfg.accent as usize, i);
            for tab in [0, 4] {
                let list = rows(tab, &cfg, 1);
                assert!(matches!(&list[0].2, Control::Step(s) if s.as_str() == *title));
            }
            assert!(session.change(&mut cfg, Action::Accent, 1, area));
        }
        assert_eq!(cfg.accent, 0);
    }
    #[test]
    fn reset_needs_confirmation_and_is_reversible() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(a);
        s.hidden[2] = true;
        let mut session = Session::new(&s);
        assert!(session.change(&mut s, Action::Accent, -1, a));
        assert_eq!(s.accent as usize, THEMES.len() - 1);
        assert!(!session.change(&mut s, Action::Reset, 1, a));
        assert_eq!(s.accent as usize, THEMES.len() - 1);
        assert!(session.change(&mut s, Action::Reset, 1, a));
        assert_eq!(s.accent, 0);
        assert!(!s.hidden[2]);
        assert!(session.change(&mut s, Action::Undo, 1, a));
        assert!(s.hidden[2]);
    }
    #[test]
    #[ignore = "requires local Windows fonts"]
    fn preview_center() {
        let a = Rect::new(0, 0, 1920, 1080);
        let s = Settings::new(a);
        let f = Fonts::load().unwrap();
        let mut v = View::new(&s);
        for tab in ORDER {
            v.select(tab);
            if tab == 34 {
                v.session.card = 16; // process list preview with synthetic data
            }
            if tab == 6 {
                v.usage.update();
            }
            let mut image = v.draw(&s, &f, &rows_for(v.tab, &s, v.session.slot, v.session.card));
            if tab == 6 {
                let mut frames = layout_editor::Frames::default();
                for i in 0..120 {
                    frames.sample(8. + (i % 17) as f32);
                }
                frames.draw(&mut image, &f, s.fps);
            }
            assert_eq!(image.width(), W as u32);
            if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
                image
                    .save_png(std::path::PathBuf::from(dir).join(format!("center-{tab}.png")))
                    .unwrap();
            }
        }
    }
}
