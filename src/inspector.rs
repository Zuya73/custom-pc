//! Context-sensitive inspector. Selection changes the example only. Controls
//! reuse the same actions, bounds and persistence as their source pages.
use super::*;
const X: i32 = 756;
const Y: i32 = 292;
const PITCH: i32 = 48;
const NAMES: [&str; 19] = [
    "Часы",
    "Системный монитор",
    "Погода",
    "Яндекс Музыка",
    "Сеть",
    "Диски",
    "Заряд устройств",
    "Загрузки",
    "Игры",
    "Заметки",
    "Steam",
    "Discord",
    "Pomodoro",
    "Быстрые действия",
    "История музыки",
    "Корзина",
    "Процессы",
    "Охлаждение и питание",
    "Игровой отчёт",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sample {
    Widget(usize),
    Panel(usize),
    Effect(usize),
    Lock,
    Scene,
    Current,
}
impl Sample {
    fn title(self) -> &'static str {
        match self {
            Self::Widget(i) => NAMES[i],
            Self::Panel(i) => [
                "Панель задач",
                "Меню «Пуск»",
                "Системный трей",
                "Alt + Tab",
                "Громкость",
                "Галерея окон",
            ][i],
            Self::Effect(i) => [
                "Эквалайзер",
                "Указатели мыши",
                "Цвета и форма",
                "Окна и папки",
                "Полка файлов",
                "Игровой HUD",
                "Клавиатура",
                "Быстрый доступ",
                "Значки рабочего стола",
                "Звуки интерфейса",
                "Движение и свет",
                "Расположение карточек",
                "Окна и события",
                "Плеер",
                "Баланс частот",
                "Композиция",
                "Капсула",
                "Эквалайзер",
                "Автокомпозиции",
                "Ярлыки и папки",
                "Игровые серверы",
            ][i],
            Self::Lock => "Экран блокировки",
            Self::Scene => "Выбранный сценарий",
            Self::Current => "Текущее оформление",
        }
    }
    fn image(self, f: &Fonts, cfg: &Settings) -> Pixmap {
        match self {
            Self::Widget(i) => crate::extras::card_sample(f, cfg, i),
            Self::Panel(i) => panel_sample::paint(f, cfg, i),
            Self::Effect(i) => effect_sample::paint(f, cfg, i),
            Self::Lock => crate::lock_art::sample(f),
            Self::Current => effect_sample::paint(f, cfg, 2),
            Self::Scene => {
                let mut example = cfg.clone();
                example.preset(cfg.scene as usize);
                crate::palette::preview(&example, || effect_sample::paint(f, &example, 2))
            }
        }
    }
}
fn visibility(i: usize, cfg: &Settings) -> Row {
    if i < 4 {
        (
            "Показать на рабочем столе",
            Action::Card(i),
            Control::Toggle(!cfg.hidden[i]),
        )
    } else {
        (
            "Показать на рабочем столе",
            Action::Extra(i - 4),
            Control::Toggle(cfg.extra[i - 4]),
        )
    }
}

// Background mouse movement must not resample every text glyph and icon.
// Keep only the image for the open page. It dies with the settings window.
type Frame = (Sample, Settings, [Ink; 3], Pixmap);
#[derive(Default)]
pub(super) struct Cache(std::cell::RefCell<Option<Frame>>);
impl Cache {
    fn draw(&self, b: &mut Pixmap, sample: Sample, f: &Fonts, s: &Settings) {
        let colors = [ICE, LILAC, PINK].map(crate::palette::map);
        let mut slot = self.0.borrow_mut();
        if !matches!(slot.as_ref(),Some((old,cfg,ink,_)) if *old==sample && cfg==s && *ink==colors)
        {
            *slot = Some((sample, s.clone(), colors, sample.image(f, s)));
        }
        let image = &slot.as_ref().unwrap().3;
        b.draw_pixmap(
            X,
            86,
            image.as_ref(),
            &Default::default(),
            Transform::identity(),
            None,
        );
    }
}
impl View {
    pub(super) fn inspect(&mut self, list: &[Row], i: usize) {
        use Action::*;
        let Some((_, a, _)) = list.get(i) else { return };
        if self.selected != i {
            self.session.clear();
            self.page = 0;
        }
        self.selected = i;
        match *a {
            Card(i) => self.session.card = i,
            Extra(i) => self.session.card = i + 4,
            Notes => self.session.card = 9,
            WinKey | Start => self.page = 1,
            Tray => self.page = 2,
            Mode | DockWidth | DockHeight | DockMargin | Weather | Logo | Frame | Islands => {
                self.page = 0
            }
            _ => {}
        }
    }
    fn sample(&self, s: &Settings, list: &[Row]) -> Sample {
        use Action::*;
        use Sample::*;
        let a = list[self.selected.min(list.len() - 1)].1;
        if let New(id) = a {
            return match new_settings::sample(id, self.session.card) {
                n @ 100..=105 => Panel(n - 100),
                n @ 200..=218 => Widget(n - 200),
                n @ 0..=20 => Effect(n),
                _ => Current,
            };
        }
        match self.tab {
            26 => Effect(10),
            34 => Widget(self.session.card),
            35 => Widget(0),
            39 => Effect(18),
            40 => Effect(19),
            41 => Effect(20),
            22 => Widget(self.session.card),
            23 => Widget(3),
            1 => Panel([0, 1, 2, 5][self.page.min(3)]),
            2 | 10 | 13 | 16 => Widget(self.session.card),
            3 => Effect(0),
            5 => Widget(self.session.card),
            6 => Widget(1),
            7..=9 => Current,
            11 => match a {
                VolumeOsd => Panel(4),
                Switcher => Panel(3),
                Cursors => Effect(1),
                GameMode => Effect(5),
                _ => Effect(2),
            },
            12 => Sample::Scene,
            14 => match a {
                Caps | Language => Effect(6),
                Clipboard | Shortcuts => Effect(7),
                _ => Effect(8),
            },
            15 => self
                .session
                .editor
                .selected(s)
                .map(Widget)
                .unwrap_or(Current),
            17 => match a {
                FocusBorder => Effect(3),
                MusicPulse | BassCards => Effect(0),
                SoundFx | SoundVolume => Effect(9),
                _ => Panel(0),
            },
            18 => match a {
                FileShelf => Effect(4),
                Invoke(Command::LockArt) => Sample::Lock,
                _ => Effect(3),
            },
            19 if matches!(a, Extra(_)) => Widget(self.session.card),
            19 => Effect(5),
            _ => Effect(2),
        }
    }

    fn pages(&self, sample: Sample) -> &'static [&'static str] {
        match sample {
            Sample::Widget(_) if !matches!(self.tab, 16 | 6) => &["Стиль", "Параметры", "Размер"],
            Sample::Widget(_) => &["Параметры", "Размер"],
            Sample::Panel(_) if self.tab == 1 => &["Панель", "Пуск", "Трей", "Окна"],
            _ => &[],
        }
    }

    pub(super) fn details(&self, s: &Settings, list: &[Row]) -> Vec<Row> {
        use Action::*;
        use Control::*;
        if self.tab == 31 {
            return Vec::new();
        }
        let source = |tab| rows_for(tab, s, self.session.slot, self.session.card);
        let sample = self.sample(s, list);
        let mut out = Vec::new();
        if let Sample::Widget(i) = sample {
            if self.page == self.pages(sample).len() - 1 {
                if self.tab >= 20 && !list.iter().any(|r| r.1 == PickCard) {
                    out.push(("Карточка", PickCard, Step(layout_editor::LABELS[i].into())));
                }
                out.extend(new_settings::card_rows(s, i));
                return out;
            }
            if self.page == 0 && !matches!(self.tab, 16 | 6) {
                let allow = self.tab >= 20 && !list.iter().any(|r| r.1 == PickCard);
                return rows_for(16, s, self.session.slot, i)
                    .into_iter()
                    .skip(usize::from(!allow))
                    .take(5)
                    .collect();
            }
            if self.tab != 15 {
                out.push(visibility(i, s));
            }
            if i < 4 {
                out.push(("Закрепить на месте", Lock(i), Toggle(s.locked[i])));
            }
            match i {
                0 => out.extend([
                    ("12-часовой формат", ClockFormat, Toggle(s.clock_12h)),
                    ("Короткая дата с годом", DateFormat, Toggle(s.short_date)),
                ]),
                1 if self.tab != 6 => out.extend(source(6).into_iter().skip(1)),
                2 => out.extend([
                    (
                        "Подписи «Сегодня» и «Завтра»",
                        DayNames,
                        Toggle(s.relative_days),
                    ),
                    ("Погода на панели", Weather, Toggle(s.show_weather)),
                ]),
                3 | 14 => out.extend([
                    ("Эквалайзер", Music, Toggle(s.audio)),
                    ("Пульс в такт музыке", MusicPulse, Toggle(s.music_pulse)),
                ]),
                8 | 18 => out.push(("Игровой HUD", GameHud, Toggle(s.game_hud))),
                9 => out.push(("Текст заметки", Notes, Button("Изменить"))),
                _ => {}
            }
            if i == 3 {
                out.push(("Обложка трека", Cover, Toggle(!s.hide_cover)));
            }
            if out.len() < 5 && self.tab != 2 {
                out.push((
                    "Масштаб всех карточек",
                    Scale,
                    Step(format!("{} %", s.scale)),
                ));
            }
            out.retain(|r| !list.iter().any(|m| m.1 == r.1) || self.tab < 20);
            out.truncate(5);
            return out;
        }
        // Related controls are always live. Don't mirror the same toggle twice.
        let mut related = |tab, actions: &[Action]| {
            out.extend(
                source(tab)
                    .into_iter()
                    .filter(|(_, a, _)| actions.contains(a) && !list.iter().any(|r| r.1 == *a)),
            );
        };
        match sample {
            Sample::Panel(2) => {
                related(0, &[Notifications]);
                related(14, &[Caps, Language]);
                related(11, &[VolumeOsd]);
                related(4, &[Acrylic]);
            }
            Sample::Panel(0 | 1 | 5) => {
                related(17, &[DockEffects]);
                related(0, &[Motion]);
                related(4, &[Acrylic]);
                if sample == Sample::Panel(0) {
                    related(3, &[Music, Style]);
                } else {
                    related(11, &[VolumeOsd, Switcher]);
                }
            }
            Sample::Panel(_) => {
                related(0, &[Motion]);
                related(17, &[DockEffects, SoundFx]);
            }
            Sample::Effect(0) => {
                related(3, &[Music, Media, Style]);
                related(17, &[MusicPulse, BassCards]);
                related(0, &[Motion]);
            }
            Sample::Effect(1) => {
                related(0, &[Accent]);
                related(17, &[FocusBorder]);
            }
            Sample::Effect(2) => {
                related(0, &[Accent, Motion]);
                related(4, &[Radius, Background, Acrylic]);
                related(11, &[LiveWallpaper]);
            }
            Sample::Effect(3 | 4 | 8) => {
                related(17, &[FocusBorder]);
                related(18, &[Explorer, FileShelf]);
                related(14, &[Shortcuts, DesktopGlow]);
            }
            Sample::Effect(5) => {
                related(19, &[GameHud, GameMode, Extra(14), Extra(13), Extra(12)]);
            }
            Sample::Effect(16) => {
                related(23, &[New(30), New(31), New(32), Cover]);
            }
            Sample::Effect(17) => {
                related(3, &[Music, Media, Style, Height, Opacity]);
            }
            Sample::Effect(18) => {
                related(0, &[Accent, Motion]);
            }
            Sample::Effect(19) => {
                related(14, &[DesktopGlow, DesktopIcons]);
            }
            Sample::Effect(20) => {
                related(19, &[GameHud, GameMode]);
            }
            Sample::Effect(10) => {
                related(17, &[FocusBorder, DockEffects]);
                related(4, &[Radius, Background]);
            }
            Sample::Effect(11 | 15) => {
                related(5, &[Grid, Snap]);
                related(0, &[Accent]);
                related(4, &[Radius, Background]);
            }
            Sample::Effect(13 | 14) => {
                related(23, &[New(30), New(31), New(32)]);
                related(3, &[Music, Style]);
            }
            Sample::Effect(6 | 7 | 9 | 12) => {
                related(0, &[Notifications, Motion]);
                related(17, &[SoundFx, SoundVolume]);
                related(11, &[VolumeOsd]);
            }
            Sample::Lock => {
                related(0, &[Accent]);
            }
            _ => {}
        }
        out.truncate(5);
        out
    }

    pub(super) fn next_page(&mut self, cfg: &Settings, list: &[Row]) {
        let n = self.pages(self.sample(cfg, list)).len();
        self.page = (self.page + 1) % n.max(1);
    }
    pub(super) fn pick(&self, s: &Settings, list: &[Row], x: i32, y: i32) -> Option<Hit> {
        if let Some(h) = hit(x, y, list) {
            if self.tab == 31 && h == Hit::Compare {
                return None;
            }
            if let Hit::Tab(id) = h {
                let base = BASE_ORDER.iter().position(|v| *v == id)?;
                return ORDER.get(self.nav * PER_PAGE + base).copied().map(Hit::Tab);
            }
            return Some(h);
        }
        if !(X..X + 412).contains(&x) {
            return None;
        }
        let pages = self.pages(self.sample(s, list));
        if (247..282).contains(&y) && !pages.is_empty() {
            return Some(Hit::Page((x - X) as usize * pages.len() / 412));
        }
        if y < Y || (y - Y) % PITCH >= 43 {
            return None;
        }
        let n = ((y - Y) / PITCH) as usize;
        let details = self.details(s, list);
        let row = details.get(n)?;
        let dir = match row.2 {
            Control::Step(_) if (X + 241..X + 279).contains(&x) => -1,
            Control::Step(_) if x < X + 369 => return None,
            Control::Button(_) if x < X + 242 => return None,
            _ => 1,
        };
        Some(Hit::Row(n + list.len(), dir))
    }

    pub(super) fn activate(
        &mut self,
        cfg: &mut Settings,
        list: &[Row],
        i: usize,
        dir: i32,
        area: Rect,
    ) -> bool {
        if let Some(row) = list.get(i) {
            self.inspect(list, i);
            let changed = self.session.change(cfg, row.1, dir, area);
            if row.1 == Action::Mode {
                self.selected = 0;
                self.focus = None;
            }
            return changed;
        }
        let Some(row) = self.details(cfg, list).into_iter().nth(i - list.len()) else {
            return false;
        };
        if let Sample::Widget(card) = self.sample(cfg, list) {
            self.session.card = card;
            if row.1 == Action::PickCard && matches!(self.tab, 23 | 27 | 35) {
                self.select(22);
            }
        }
        self.session.change(cfg, row.1, dir, area)
    }

    pub(super) fn draw_inspector(&self, b: &mut Pixmap, f: &Fonts, s: &Settings, list: &[Row]) {
        if self.tab == 31 {
            self.session.log.draw(b, f, s);
            return;
        }
        let sample = self.sample(s, list);
        let pages = self.pages(sample);
        tile(b, 742, 25, 1, H - 50, [170, 130, 220, 53]);
        label(
            b,
            f,
            if self.compare.is_some() {
                "СЛЕВА ДО   /   СПРАВА ПОСЛЕ"
            } else {
                "ПРЕДПРОСМОТР"
            },
            X + 5,
            31,
            12.,
            LILAC,
        );
        label(b, f, sample.title(), X + 5, 61, 19., WHITE);
        if let Sample::Widget(i) = sample {
            let on = if i < 4 { !s.hidden[i] } else { s.extra[i - 4] };
            label(
                b,
                f,
                if on {
                    "Включён"
                } else {
                    "Выключен"
                },
                X + 327,
                61,
                13.,
                if on { ICE } else { MUTED },
            );
        }
        tile(
            b,
            981,
            15,
            142,
            30,
            if self.compare.is_some() {
                [86, 55, 115, 255]
            } else {
                [53, 34, 76, 255]
            },
        );
        text(
            b,
            &f.semibold,
            if self.compare.is_some() {
                "Закрыть сравнение"
            } else {
                "До  /  После"
            },
            (1052., 30.),
            13.,
            0.,
            PALE,
        );
        self.paint_example(b, sample, f, s);
        if pages.is_empty() {
            label(
                b,
                f,
                match sample {
                    Sample::Widget(_) => "Параметры",
                    Sample::Current => "Настройки на этом компьютере",
                    Sample::Scene => "После применения",
                    _ => "Связанные настройки",
                },
                X + 5,
                264,
                16.,
                PALE,
            );
        }
        for (i, name) in pages.iter().enumerate() {
            let w = 412 / pages.len() as i32;
            let x = X + i as i32 * w;
            let on = i == self.page;
            tile(
                b,
                x + 1,
                247,
                w - 2,
                35,
                if on {
                    [81, 55, 115, 225]
                } else if self.hover == Some(Hit::Page(i)) {
                    [65, 45, 91, 225]
                } else {
                    [49, 33, 69, 150]
                },
            );
            text(
                b,
                &f.semibold,
                name,
                ((x + w / 2) as f32, 264.),
                14.,
                0.,
                if on { WHITE } else { MUTED },
            );
        }
        for (n, (name, a, c)) in self.details(s, list).into_iter().enumerate() {
            let index = n + list.len();
            let y = Y + PITCH * n as i32;
            let hot =
                matches!(self.hover,Some(Hit::Row(i,_)) if i==index) || self.focus == Some(index);
            tile(
                b,
                X,
                y,
                412,
                43,
                if hot {
                    [65, 45, 91, 225]
                } else {
                    [52, 36, 73, 170]
                },
            );
            let name = match a {
                Action::Limit(0) => "Порог CPU",
                Action::Limit(1) => "Порог GPU",
                Action::Limit(2) => "Порог ОЗУ",
                Action::ResetCard => "Исходный стиль",
                _ => name,
            };
            let card = if let Sample::Widget(i) = sample {
                i
            } else {
                self.session.card
            };
            let range = tools::range(a, s, card);
            if let Some(bounds) = range {
                tools::track(b, 773, y + 33, 209, bounds);
            }
            let mid = (y + 22) as f32;
            let width = if matches!(c, Control::Toggle(_)) {
                320.
            } else {
                221.
            };
            let size = 14.5;
            let len = name
                .chars()
                .map(|c| f.semibold.metrics(c, size).advance_width)
                .sum::<f32>();
            label(
                b,
                f,
                name,
                X + 13,
                if range.is_some() { y + 14 } else { y + 22 },
                size * (width / len).min(1.),
                if hot { WHITE } else { PALE },
            );
            match c {
                Control::Toggle(on) => {
                    tile(
                        b,
                        X + 353,
                        y + 11,
                        43,
                        22,
                        if on { LILAC } else { [97, 81, 121, 255] },
                    );
                    circle(
                        b,
                        if on {
                            (X + 385) as f32
                        } else {
                            (X + 364) as f32
                        },
                        mid,
                        8.,
                        if on { [33, 18, 53, 255] } else { WHITE },
                        Transform::identity(),
                    );
                }
                Control::Step(value) => {
                    for (left, dir, symbol) in [(X + 244, -1, "−"), (X + 370, 1, "+")] {
                        tile(
                            b,
                            left,
                            y + 7,
                            29,
                            29,
                            if self.hover == Some(Hit::Row(index, dir)) {
                                [126, 79, 157, 255]
                            } else {
                                [33, 21, 49, 255]
                            },
                        );
                        text(
                            b,
                            &f.semibold,
                            symbol,
                            ((left + 14) as f32, mid - 1.),
                            18.,
                            0.,
                            WHITE,
                        );
                    }
                    let width = value
                        .chars()
                        .map(|c| f.semibold.metrics(c, 14.).advance_width)
                        .sum::<f32>();
                    text(
                        b,
                        &f.semibold,
                        &value,
                        ((X + 321) as f32, mid),
                        14. * (91. / width.max(91.)),
                        0.,
                        WHITE,
                    );
                }
                Control::Button(title) => {
                    tile(b, X + 244, y + 6, 155, 31, [33, 22, 50, 245]);
                    text(b, &f.semibold, title, ((X + 321) as f32, mid), 14., 0., ICE);
                }
            }
        }
        if matches!(sample, Sample::Current | Sample::Scene) {
            let mut cfg = s.clone();
            if sample == Sample::Scene {
                cfg.preset(cfg.scene as usize);
            }
            let visible = cfg.hidden.iter().filter(|v| !**v).count()
                + cfg.extra.iter().filter(|v| **v).count();
            for (i, (name, val)) in [
                ("Включено виджетов", format!("{visible} из 19")),
                ("Предел частоты кадров", format!("{} FPS", cfg.fps)),
                (
                    "Эквалайзер",
                    if cfg.audio {
                        STYLES[cfg.spectrum_style as usize]
                    } else {
                        "Выкл."
                    }
                    .to_owned(),
                ),
                (
                    "Переходы",
                    if cfg.animations {
                        "Плавные"
                    } else {
                        "Мгновенные"
                    }
                    .to_owned(),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = Y + PITCH * i as i32;
                tile(b, X, y, 412, 43, [52, 36, 73, 170]);
                label(b, f, name, X + 13, y + 22, 15., PALE);
                label(b, f, &val, X + 283, y + 22, 14., WHITE);
            }
        }
        tile(b, X, 540, 412, 1, [178, 132, 211, 65]);
        label(
            b,
            f,
            match sample {
                Sample::Scene => "Пример не изменяет текущую тему.",
                Sample::Widget(_) => "Данные для примера   ·   Виджеты можно настроить заранее.",
                Sample::Panel(_) => "Пример интерфейса   ·   Окна и приложения условные.",
                Sample::Current => "Показаны текущие параметры Neon.",
                Sample::Lock => "Иллюстрация   ·   Смена фона после подтверждения.",
                _ => "Пример интерфейса   ·   Данные условные.",
            },
            X + 4,
            566,
            13.,
            MUTED,
        );
    }
}

impl View {
    pub(super) fn slider_at(
        &mut self,
        s: &Settings,
        list: &[Row],
        x: i32,
        y: i32,
    ) -> Option<tools::Slider> {
        if (232..507).contains(&x) && y >= 90 && (28..46).contains(&((y - 90) % 53)) {
            let i = ((y - 90) / 53) as usize;
            let a = list.get(i)?.1;
            let slider = tools::Slider::begin(s, a, self.session.card, false)?;
            self.inspect(list, i);
            self.focus = Some(i);
            return Some(slider);
        }
        if (765..992).contains(&x) && y >= Y && (26..43).contains(&((y - Y) % PITCH)) {
            let i = ((y - Y) / PITCH) as usize;
            let a = self.details(s, list).get(i)?.1;
            let card = if let Sample::Widget(k) = self.sample(s, list) {
                k
            } else {
                self.session.card
            };
            let slider = tools::Slider::begin(s, a, card, true)?;
            self.focus = Some(list.len() + i);
            return Some(slider);
        }
        None
    }
    pub(super) fn animates(&self, cfg: &Settings, list: &[Row]) -> bool {
        if list.is_empty() || self.compare.is_some() {
            return false;
        }
        match self.sample(cfg, list) {
            Sample::Effect(0) => cfg.audio,
            Sample::Effect(10 | 13 | 14 | 16 | 17) => true,
            Sample::Widget(3) => cfg.player_bars,
            Sample::Widget(_) => cfg.theme_flow && cfg.theme_edge,
            _ => false,
        }
    }
    fn paint_example(&self, b: &mut Pixmap, sample: Sample, f: &Fonts, s: &Settings) {
        if sample == Sample::Widget(3)
            && s.player_bars
            && s.animations
            && self.compare.is_none()
            && self.phase > 0.
        {
            crate::draw::sample_phase(self.phase);
            let player = sample.image(f, s);
            crate::draw::sample_phase(0.);
            b.draw_pixmap(
                X,
                86,
                player.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        } else if self.phase > 0.
            && self.compare.is_none()
            && (matches!(sample, Sample::Effect(10 | 13 | 14 | 16 | 17))
                || (sample == Sample::Effect(0) && s.audio))
            && s.animations
        {
            let Sample::Effect(kind) = sample else {
                unreachable!()
            };
            let frame = effect_sample::animate(f, s, kind, self.phase);
            b.draw_pixmap(
                X,
                86,
                frame.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        } else {
            self.cache.draw(b, sample, f, s);
        }
        if let Some(width) = self.compare {
            let base = &self.session.before;
            let old = crate::palette::preview(base, || sample.image(f, base));
            let w = width.min(old.width() as i32).max(0) as usize;
            let stride = b.width() as usize;
            for (row, data) in old
                .data()
                .chunks_exact(old.width() as usize * 4)
                .take(154)
                .enumerate()
            {
                let a = ((86 + row) * stride + X as usize) * 4;
                b.data_mut()[a..a + w * 4].copy_from_slice(&data[..w * 4]);
            }
            let x = (X + width).clamp(X + 2, X + 410);
            tile(b, x - 1, 86, 2, 150, WHITE);
            circle(b, x as f32, 160., 10., WHITE, Transform::identity());
            text(
                b,
                &f.semibold,
                "↔",
                (x as f32, 159.),
                14.,
                0.,
                [22, 12, 36, 255],
            );
        } else if matches!(sample, Sample::Widget(_))
            && s.theme_flow
            && s.theme_edge
            && s.animations
        {
            let offset = (self.phase * 1.6).sin() * 140.;
            let outline = round(760., 91., 404., 140., 17.);
            line(
                b,
                &outline,
                &gradient(770. + offset, 91., 320., 150., &[ICE, LILAC, PINK]),
                1.3,
                Transform::identity(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_without_enable_and_edit_each_of_nineteen() {
        let area = Rect::new(0, 0, 2560, 1392);
        let mut s = Settings::new(area);
        s.hidden = [true; 4];
        s.extra.fill(false);
        let mut v = View::new(&s);
        let mut ids = Vec::new();
        for tab in [2, 10, 13, 19] {
            v.select(tab);
            let list = rows(tab, &s, 1);
            for (n, item) in list.iter().enumerate() {
                if !matches!(item.1, Action::Card(_) | Action::Extra(_)) {
                    continue;
                }
                let y = 114 + 53 * n as i32;
                assert_eq!(v.pick(&s, &list, 280, y), Some(Hit::Inspect(n)));
                v.inspect(&list, n);
                let i = ids.len();
                assert_eq!(v.sample(&s, &list), Sample::Widget(i));
                assert_eq!(v.session.card, i);
                ids.push(i);
                let Some(Hit::Row(idx, dir)) = v.pick(&s, &list, X + 384, Y + PITCH + 21) else {
                    panic!()
                };
                assert!(v.activate(&mut s, &list, idx, dir, area));
                assert_eq!(s.widget_glow[i], 5);
                assert_eq!(s.widget_glow.iter().filter(|v| **v == 5).count(), i + 1);
                assert_eq!(s.hidden, [true; 4]);
                assert_eq!(s.extra, [false; 15]);
                v.next_page(&s, &list);
                assert_eq!(v.pick(&s, &list, X + 205, 260), Some(Hit::Page(1)));
                assert!(v.activate(&mut s, &list, list.len(), 1, area));
                assert!(matches!(visibility(i, &s).2, Control::Toggle(true)));
                assert!(v.activate(&mut s, &list, n, 1, area));
                assert!(matches!(visibility(i, &s).2, Control::Toggle(false)));
            }
        }
        assert_eq!(ids.len(), 19);
    }

    #[test]
    fn every_inspector_hit_matches_a_visible_control() {
        let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
        for mode in [PanelMode::Custom, PanelMode::Stock, PanelMode::Classic] {
            s.panel_mode = mode;
            let mut view = View::new(&s);
            for tab in ORDER {
                view.select(tab);
                let main = rows(tab, &s, 1);
                for i in 0..main.len() {
                    view.inspect(&main, i);
                    assert!(view.session.command.is_none() && view.session.dialog.is_none());
                    let count = view.pages(view.sample(&s, &main)).len().max(1);
                    for page in 0..count {
                        view.page = page;
                        let side = view.details(&s, &main);
                        assert!(side.len() <= 5);
                        for (j, (_, _, ctl)) in side.iter().enumerate() {
                            let y = Y + PITCH * j as i32 + 22;
                            assert_eq!(
                                view.pick(&s, &main, X + 382, y),
                                Some(Hit::Row(main.len() + j, 1))
                            );
                            if matches!(ctl, Control::Step(_)) {
                                assert_eq!(
                                    view.pick(&s, &main, X + 256, y),
                                    Some(Hit::Row(main.len() + j, -1))
                                );
                                assert_eq!(view.pick(&s, &main, X + 320, y), None);
                            }
                            assert_eq!(view.pick(&s, &main, X + 382, y + 23), None);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn scaled_windows_keep_the_same_targets() {
        let cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
        let mut v = View::new(&cfg);
        v.select(2);
        let list = rows(2, &cfg, 1);
        for (w, h) in [(800, 552), (1024, 720), (1366, 720), (2560, 1392)] {
            let area = Rect::new(-w, 50, w, h);
            let r = bounds(area);
            assert!(r.w <= w && r.h <= h && r.x >= area.x && r.y >= area.y);
            for (x, y, want) in [
                (1157, 33, Hit::Close),
                (240, 221, Hit::Inspect(2)),
                (691, 220, Hit::Row(2, 1)),
                (964, 265, Hit::Page(1)),
                (1014, 314, Hit::Row(list.len(), -1)),
            ] {
                let p = POINT {
                    x: r.x + x * r.w / W,
                    y: r.y + y * r.h / H,
                };
                let (x, y) = local(r, p);
                assert_eq!(v.pick(&cfg, &list, x, y), Some(want));
            }
        }
    }

    #[test]
    #[ignore = "requires local Windows fonts"]
    fn render_interactive_previews() {
        let area = Rect::new(0, 0, 2560, 1392);
        let mut s = Settings::new(area);
        let fonts = Fonts::load().unwrap();
        let mut v = View::new(&s);
        crate::palette::select(&s, None, None);
        let mut times = Vec::new();
        for (tab, row, page, file) in [
            (2, 2, 1, "monitor"),
            (2, 4, 0, "player"),
            (2, 3, 1, "forecast"),
            (2, 1, 1, "time"),
            (1, 0, 1, "start"),
            (1, 0, 2, "tray"),
            (1, 0, 3, "gallery"),
            (11, 2, 0, "cursor"),
            (18, 3, 0, "lock"),
            (12, 0, 0, "scene"),
            (19, 4, 0, "hud"),
        ] {
            v.select(tab);
            let list = rows(tab, &s, 1);
            v.inspect(&list, row);
            v.page = page;
            let before = [ICE, LILAC, PINK].map(crate::palette::map);
            let t = Instant::now();
            let b = v.draw(&s, &fonts, &list);
            times.push(t.elapsed().as_micros());
            assert_eq!(before, [ICE, LILAC, PINK].map(crate::palette::map));
            if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
                b.save_png(std::path::PathBuf::from(&dir).join(format!("inspector-{file}.png")))
                    .unwrap();
                if file == "monitor" {
                    fit_image(b, bounds(Rect::new(0, 0, 1024, 720)))
                        .save_png(std::path::PathBuf::from(dir).join("inspector-small.png"))
                        .unwrap();
                }
            }
        }
        times.sort();
        println!("Inspector render CPU median {} us", times[times.len() / 2]);
        v.select(2);
        let list = rows(2, &s, 1);
        v.inspect(&list, 4);
        let before = v.draw(&s, &fonts, &list);
        v.activate(&mut s, &list, list.len() + 2, -1, area);
        let after = v.draw(&s, &fonts, &list);
        assert!(before.data() != after.data());
        assert_eq!(s.widget_alpha[3], 95);
    }
}
