//! Stable tab identifiers, typed row declarations and controls.
use super::{new_settings, studio, Command, PanelMode, Settings, CARDS, SCENES, THEMES};

pub(super) const PER_PAGE: usize = 11;
// IDs 23 and 37 are retired. Keep all other routes stable.
const TOTAL: usize = TABS.len() + new_settings::TABS.len() + studio::TABS.len() - 2;
pub(super) const ORDER: [usize; TOTAL] = [
    0, 32, 42, 4, 20, 33, 35, 26, 17, 30, 12, 2, 10, 13, 22, 16, 34, 15, 27, 5, 14, 40, 1, 21, 25,
    36, 18, 11, 3, 24, 38, 29, 28, 19, 41, 6, 31, 7, 39, 8, 9,
];
pub(super) fn tab_name(tab: usize) -> &'static str {
    if tab >= 32 {
        studio::TABS[tab - 32].0
    } else if tab < TABS.len() {
        TABS[tab]
    } else {
        new_settings::TABS[tab - TABS.len()].0
    }
}
pub(super) fn hint(tab: usize) -> &'static str {
    if tab >= 32 {
        studio::TABS[tab - 32].1
    } else if tab < HINTS.len() {
        HINTS[tab]
    } else {
        new_settings::TABS[tab - TABS.len()].1
    }
}

pub(super) const BASE_ORDER: [usize; 20] = [
    0, 4, 17, 12, 1, 18, 2, 10, 13, 16, 15, 5, 3, 14, 11, 19, 6, 7, 8, 9,
];
pub(super) const NAV: i32 = 32;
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
pub(super) const STYLES: [&str; 5] = ["Зеркало", "Волна", "Спектр", "Частицы", "Сияние"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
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
pub(super) enum Control {
    Toggle(bool),
    Step(String),
    Button(&'static str),
}
pub(super) type Row = (&'static str, Action, Control);

#[cfg(test)]
pub(super) fn rows(tab: usize, s: &Settings, slot: usize) -> Vec<Row> {
    rows_for(tab, s, slot, 0)
}
pub(super) fn rows_for(tab: usize, s: &Settings, slot: usize, card: usize) -> Vec<Row> {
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
            (CARDS[10].name, Extra(6), Toggle(s.extra[6])),
            (CARDS[11].name, Extra(7), Toggle(s.extra[7])),
            (CARDS[13].name, Extra(9), Toggle(s.extra[9])),
            (CARDS[15].name, Extra(11), Toggle(s.extra[11])),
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
            ("Карточка", PickCard, Step(CARDS[card].short.into())),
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
            (CARDS[16].name, Extra(12), Toggle(s.extra[12])),
            (CARDS[17].name, Extra(13), Toggle(s.extra[13])),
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
            (CARDS[4].name, Extra(0), Toggle(s.extra[0])),
            (CARDS[5].name, Extra(1), Toggle(s.extra[1])),
            (CARDS[6].name, Extra(2), Toggle(s.extra[2])),
            (CARDS[7].name, Extra(3), Toggle(s.extra[3])),
            (CARDS[8].name, Extra(4), Toggle(s.extra[4])),
            (CARDS[9].name, Extra(5), Toggle(s.extra[5])),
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
