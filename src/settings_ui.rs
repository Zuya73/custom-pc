//! One native, keyboard-accessible control surface. Drawing and hit testing use
//! the same row model, so switching panel modes cannot leave invisible targets.
use crate::{
    config::{PanelMode, Rect, Settings, FRAME_RATES, SCALES},
    draw::{
        circle, edge, fill, gradient, line, round, solid, text, Fonts, Ink, ICE, LILAC, PALE, PINK,
        WHITE,
    },
    layer::{area, cursor, Layer},
};
use std::time::Instant;
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const W: i32 = 752;
const H: i32 = 534;
const TABS: [&str; 6] = [
    "Оформление",
    "Панель задач",
    "Виджеты",
    "Эквалайзер",
    "Профили",
    "Восстановление",
];
const HINTS: [&str; 6] = [
    "Цвета, анимация и производительность",
    "Ctrl + Alt + Пробел открывает «Пуск» в режиме Neon",
    "Карточки можно перемещать прямо на рабочем столе",
    "Визуализация звука на рабочем столе",
    "Профиль хранит внешний вид и расположение карточек",
    "Можно вернуть панель Windows и оставить виджеты",
];
const THEMES: [&str; 5] = ["Neon", "Лёд", "Закат", "Обложка", "Обои"];
const STYLES: [&str; 5] = ["Зеркало", "Волна", "Спектр", "Частицы", "Сияние"];

const MUTED: Ink = [184, 170, 208, 255];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Accent,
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
    Music,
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

fn rows(tab: usize, s: &Settings, slot: usize) -> Vec<Row> {
    use Action::*;
    use Control::*;
    let mut list = Vec::new();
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
            ("Частота обновления", Rate, Step(format!("{} FPS", s.fps))),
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
                        "Погода при перекрытии виджета",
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
            for (i, name) in ["Часы", "Системный монитор", "Погода", "Яндекс Музыка"]
                .into_iter()
                .enumerate()
            {
                list.push((name, Card(i), Toggle(!s.hidden[i])));
            }
            list.push(("Расположение", Align, Button("Выровнять справа")));
        }
        3 => list.extend([
            ("Эквалайзер", Music, Toggle(s.audio)),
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
    before: Settings,
    slot: usize,
    confirm: Option<Action>,
    message: &'static str,
}

impl Session {
    fn new(cfg: &Settings) -> Self {
        Self {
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
        let initial = s.clone();
        let confirmed = self.confirm == Some(action);
        self.clear();
        if matches!(action, Reset | Store | Recall) && !confirmed {
            self.confirm = Some(action);
            self.message = match action {
                Reset => "Нажмите ещё раз для сброса настроек",
                Store => "Нажмите ещё раз для перезаписи профиля",
                _ => "Нажмите ещё раз для загрузки профиля",
            };
            return false;
        }
        let step = |n: u8, amount: i32, min: i32, max: i32| {
            (n as i32 + dir * amount).clamp(min, max) as u8
        };
        match action {
            Accent => s.accent = (s.accent as i32 + dir).rem_euclid(THEMES.len() as i32) as u8,
            Notifications => s.notifications = !s.notifications,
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
            Card(i) => s.hidden[i] = !s.hidden[i],
            Align => s.resize(s.scale, area, true),
            Music => s.audio = !s.audio,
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
                Some(saved) => {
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
        initial != *s
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Close,
    Tab(usize),
    Row(usize, i32),
}

fn hit(x: i32, y: i32, list: &[Row]) -> Option<Hit> {
    if (698..740).contains(&x) && (13..55).contains(&y) {
        return Some(Hit::Close);
    }
    if (16..193).contains(&x) && y >= 92 {
        let i = (y - 92) / 48;
        if i < TABS.len() as i32 && (y - 92) % 48 < 42 {
            return Some(Hit::Tab(i as usize));
        }
    }
    if (225..730).contains(&x) && y >= 90 {
        let i = ((y - 90) / 53) as usize;
        if (y - 90) % 53 < 48 {
            let item = list.get(i)?;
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

struct View {
    session: Session,
    tab: usize,
    focus: Option<usize>,
    hover: Option<Hit>,
}
impl View {
    fn new(cfg: &Settings) -> Self {
        Self {
            session: Session::new(cfg),
            tab: 0,
            focus: None,
            hover: None,
        }
    }
    fn select(&mut self, tab: usize) {
        self.tab = tab;
        self.focus = None;
        self.session.clear();
    }
    fn draw(&self, cfg: &Settings, f: &Fonts) -> Pixmap {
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
        label(&mut b, f, "НАСТРОЙКИ", 29, 72, 11., LILAC);
        for (i, name) in TABS.iter().enumerate() {
            let y = 92 + 48 * i as i32;
            let on = i == self.tab;
            if on || self.hover == Some(Hit::Tab(i)) {
                tile(
                    &mut b,
                    16,
                    y,
                    177,
                    42,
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
                (y + 21) as f32,
                if on { 4. } else { 2.5 },
                if on { PINK } else { MUTED },
                Transform::identity(),
            );
            label(
                &mut b,
                f,
                name,
                49,
                y + 21,
                15.,
                if on { WHITE } else { PALE },
            )
        }
        let sample = crate::visualizer::spectrum(
            156,
            &[0.2, 0.6, 0.3, 0.4, 0.9, 0.1, 0.2, 0.75, 0.5, 0.3, 0.05],
            cfg,
            0.,
        );
        b.draw_pixmap(
            24,
            386,
            sample.as_ref(),
            &tiny_skia::PixmapPaint {
                opacity: cfg.spectrum_opacity as f32 / 100.,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
        if cfg.panel_mode == PanelMode::Stock {
            label(&mut b, f, "Панель Windows", 28, 468, 13., MUTED);
            label(&mut b, f, "Активна", 28, 492, 15., ICE);
        } else {
            label(&mut b, f, "Панель Windows", 28, 468, 13., MUTED);
            label(&mut b, f, "Ctrl + Alt + F12", 28, 492, 15., ICE);
        }
        tile(&mut b, 206, 25, 1, H - 50, [170, 130, 220, 53]);
        label(&mut b, f, TABS[self.tab], 229, 32, 23., WHITE);
        label(&mut b, f, HINTS[self.tab], 230, 62, 14., MUTED);
        if self.hover == Some(Hit::Close) {
            tile(&mut b, 701, 16, 36, 36, [161, 52, 111, 225]);
        }
        text(&mut b, &f.semibold, "×", (719., 32.), 23., 0., PALE);
        let list = rows(self.tab, cfg, self.session.slot);
        for (i, (name, action, control)) in list.iter().enumerate() {
            let y = 90 + 53 * i as i32;
            let hot = matches!(self.hover,Some(Hit::Row(n,_)) if n==i) || self.focus == Some(i);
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
                if hot {
                    [65, 45, 91, 225]
                } else {
                    [52, 36, 73, 170]
                },
            );
            label(&mut b, f, name, 240, y + 24, 15., tone);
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
                    text(
                        &mut b,
                        &f.semibold,
                        value,
                        (632., (y + 24) as f32),
                        14.,
                        0.,
                        WHITE,
                    );
                }
                Control::Button(name) => {
                    tile(&mut b, 551, y + 8, 163, 32, [33, 22, 50, 245]);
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
                        if confirm { PINK } else { ICE },
                    );
                }
            }
        }
        let info = match self.tab {
            0 => Some((
                "Быстрые режимы",
                "Экономия отключает переходы и оставляет спектр для медиа.",
                "Сбалансированный режим включает переходы и весь звук.",
            )),
            1 if cfg.panel_mode != PanelMode::Classic => Some((
                "Режимы панели",
                "Neon включает своё меню, док и правый блок.",
                "Классика добавляет цветные рамки к панели Windows.",
            )),
            4 => Some((
                "Три независимых профиля",
                "Переключение номера выбирает место для записи.",
                "Чтобы использовать сохранённые настройки, нажмите «Применить».",
            )),
            5 => Some((
                "Что сохраняется",
                "Возврат к Windows сохраняет виджеты и их положение.",
                "Сброс не удаляет ваши профили и не меняет обои.",
            )),
            _ => None,
        };
        if let Some((head, a, bottom)) = info {
            if self.tab == 0 {
                label(&mut b, f, a, 230, 422, 13., MUTED);
                label(&mut b, f, bottom, 230, 444, 13., MUTED);
            } else {
                tile(&mut b, 225, 360, 505, 98, [46, 34, 65, 136]);
                label(&mut b, f, head, 240, 381, 15., LILAC);
                label(&mut b, f, a, 240, 410, 13., PALE);
                label(&mut b, f, bottom, 240, 432, 13., PALE);
            }
        }
        tile(&mut b, 226, 472, 502, 1, [178, 132, 211, 65]);
        label(
            &mut b,
            f,
            self.session.message,
            231,
            498,
            13.,
            if self.session.confirm.is_some() {
                PINK
            } else {
                MUTED
            },
        );
        label(&mut b, f, "Esc   Закрыть", 638, 498, 13., PALE);
        b
    }
}
pub struct Center {
    window: Layer,
    rect: Rect,
    view: Option<View>,
    last: Option<Settings>,
    opened: Instant,
    opening: bool,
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
            rect: Rect::default(),
            view: None,
            last: None,
            opened: Instant::now(),
            opening: false,
            drag: None,
        }
    }
    pub fn owns(&self, h: HWND) -> bool {
        h == self.window.hwnd
    }
    pub fn hide(&mut self) {
        self.window.hide();
        self.view = None;
        self.last = None;
        self.drag = None;
    }
    pub fn show(&mut self, cfg: &Settings, f: &Fonts) {
        if self.view.is_none() {
            let a = area();
            self.rect = Rect::new(a.x + (a.w - W) / 2, a.y + (a.h - H) / 2, W, H).fit(a);
            self.view = Some(View::new(cfg));
            self.opened = Instant::now();
            self.opening = cfg.animations && crate::ui::animations_enabled();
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
            let img = view.draw(cfg, f);
            self.window
                .upload(self.rect, &img, if self.opening { 64 } else { 255 });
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
        let list = rows(v.tab, cfg, v.session.slot);
        let changed = match hit(p.x - self.rect.x, p.y - self.rect.y, &list) {
            Some(Hit::Close) => {
                self.hide();
                return false;
            }
            Some(Hit::Tab(tab)) => {
                v.select(tab);
                false
            }
            Some(Hit::Row(i, dir)) => {
                v.focus = None;
                v.session.change(cfg, list[i].1, dir, area())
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
        let list = rows(v.tab, cfg, v.session.slot);
        let mut changed = false;
        match key as u16 {
            VK_ESCAPE => {
                self.hide();
                return false;
            }
            VK_TAB | VK_NEXT | VK_PRIOR => {
                let backwards = key == VK_PRIOR as u32
                    || (key == VK_TAB as u32 && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0);
                v.select((v.tab + if backwards { TABS.len() - 1 } else { 1 }) % TABS.len());
            }
            VK_DOWN | VK_UP => {
                let down = key == VK_DOWN as u32;
                v.focus = Some(match v.focus {
                    None if down => 0,
                    None => list.len() - 1,
                    Some(i) => (i + if down { 1 } else { list.len() - 1 }) % list.len(),
                });
            }
            VK_LEFT | VK_RIGHT | VK_RETURN | VK_SPACE => {
                let i = v.focus.unwrap_or(0).min(list.len() - 1);
                v.focus = Some(i);
                if matches!(list[i].2, Control::Step(_))
                    || matches!(key as u16, VK_RETURN | VK_SPACE)
                {
                    changed = v.session.change(
                        cfg,
                        list[i].1,
                        if key == VK_LEFT as u32 { -1 } else { 1 },
                        area(),
                    );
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
        let p = cursor();
        if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0 {
            if let Some((x, y)) = self.drag {
                self.rect = Rect::new(p.x - x, p.y - y, W, H).fit(area());
                self.window.present(self.rect, 255);
                return true;
            }
            if (0..698).contains(&(p.x - self.rect.x))
                && (0..74).contains(&(p.y - self.rect.y))
                && unsafe { WindowFromPoint(p) } == self.window.hwnd
            {
                self.drag = Some((p.x - self.rect.x, p.y - self.rect.y));
                return true;
            }
        } else {
            self.drag = None
        }
        let hot = hit(
            p.x - self.rect.x,
            p.y - self.rect.y,
            &rows(v.tab, cfg, v.session.slot),
        );
        if hot != v.hover || self.last.as_ref() != Some(cfg) {
            v.hover = hot;
            self.redraw(cfg, f);
        }
        if self.opening {
            let t = (self.opened.elapsed().as_secs_f32() / 0.16).min(1.);
            self.window
                .present(self.rect, 255 - (191. * (1. - t).powi(3)) as u8);
            self.opening = t < 1.;
        }
        self.opening
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn controls_match_all_modes() {
        let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
        for mode in [PanelMode::Classic, PanelMode::Custom, PanelMode::Stock] {
            s.panel_mode = mode;
            for tab in 0..TABS.len() {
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
    fn reset_needs_confirmation_and_is_reversible() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(a);
        s.hidden[2] = true;
        let mut session = Session::new(&s);
        assert!(session.change(&mut s, Action::Accent, -1, a));
        assert_eq!(s.accent, 4);
        assert!(!session.change(&mut s, Action::Reset, 1, a));
        assert_eq!(s.accent, 4);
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
        for tab in 0..TABS.len() {
            v.select(tab);
            let image = v.draw(&s, &f);
            assert_eq!(image.width(), W as u32);
            if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
                image
                    .save_png(std::path::PathBuf::from(dir).join(format!("center-{tab}.png")))
                    .unwrap();
            }
        }
    }
}
