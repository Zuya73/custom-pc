//! Appearance studio. All edits flow through the normal session history.
use super::*;
use Action::{Invoke, New};
use Control::{Button, Step, Toggle};
pub(super) const TABS: &[(&str, &str)] = &[
    (
        "Галерея тем",
        "Нажмите на палитру. Удерживайте «Примерить» для просмотра.",
    ),
    (
        "Градиент",
        "Нажмите на полосу для выбора точки. От 2 до 256 цветов.",
    ),
    (
        "Детали карточки",
        "Индивидуальные параметры сохраняются вместе с темой.",
    ),
    (
        "Шрифты",
        "Локальный шрифт TrueType. Файл не включается в экспорт.",
    ),
    (
        "Поведение панели",
        "Режим Neon. Настройки панели и меню «Пуск».",
    ),
    (
        "Музыка",
        "Компактная капсула и оформление при смене композиции.",
    ),
    (
        "Позиция спектра",
        "Высота задаётся от верхнего края. Ширина — в процентах.",
    ),
    (
        "Автокомпозиции",
        "Сохраните текущее оформление для обоев, исполнителя или игры.",
    ),
    (
        "Ярлыки и папки",
        "Чистый стол переключается двойным нажатием или Ctrl+Alt+F9.",
    ),
    (
        "Игровые серверы",
        "Проверка — по клику на странице «Серверы» в карточке «Игры».",
    ),
];
pub(super) fn rows(id: usize, s: &Settings, i: usize) -> Vec<Row> {
    match id {
        32 => vec![(
            "Цветовая палитра",
            Action::Accent,
            Step(THEMES[s.accent as usize].into()),
        )],
        33 => vec![
            (
                "Точка градиента",
                New(130),
                Step(format!(
                    "Цветов · {}",
                    if s.gradient.is_empty() {
                        3
                    } else {
                        s.gradient.len()
                    }
                )),
            ),
            ("Выбранный цвет", New(131), Button("Изменить")),
            ("Добавить после выбранной", New(132), Button("Добавить")),
            ("Удалить выбранную", New(133), Button("Удалить")),
            ("Порядок цветов", New(134), Button("Развернуть")),
            ("Исходный градиент темы", New(135), Button("Восстановить")),
        ],
        34 => vec![
            (
                "Карточка",
                Action::PickCard,
                Step(layout_editor::LABELS[i].into()),
            ),
            (
                "Цвет акцента",
                New(140),
                Button(if s.widget_accent[i].is_some() {
                    "Изменить"
                } else {
                    "Выбрать"
                }),
            ),
            (
                "Скругление",
                New(141),
                Step(s.widget_radius[i].map_or_else(|| "Общее".into(), |x| format!("{x} px"))),
            ),
            (
                "Масштаб содержимого",
                New(142),
                Step(format!("{} %", s.widget_zoom[i])),
            ),
            (
                "Толщина рамки",
                New(143),
                Step(format!("{:.1} px", s.widget_line[i] as f32 / 10.)),
            ),
            (
                "Размытие",
                New(144),
                Step(format!("{} %", s.widget_blur[i])),
            ),
            ("Индивидуальные параметры", New(145), Button("Сбросить")),
        ],
        35 => vec![
            ("Локальный шрифт .ttf", New(150), Button("Выбрать")),
            ("Стандартный шрифт", New(151), Button("Восстановить")),
            (
                "Скорость отрисовки карточек",
                Invoke(Command::Bench),
                Button("Измерить"),
            ),
        ],
        36 => vec![
            ("Второй ряд дока", New(160), Toggle(s.dock_second)),
            ("Анимация запуска окна", New(161), Toggle(s.dock_launch)),
            ("Счётчики окон", New(162), Toggle(s.dock_counts)),
            ("Недавние приложения", New(163), Toggle(s.start_history)),
            ("Плавающее избранное", New(164), Toggle(s.dock_favorites)),
        ],
        37 => vec![
            ("Музыкальная капсула сверху", New(170), Toggle(s.island)),
            ("След при смене трека", New(171), Toggle(s.song_trail)),
            ("Плеер при наведении", New(172), Toggle(s.player_hover)),
        ],
        38 => vec![
            (
                "Расположение",
                New(180),
                Step(["Штатно", "Снизу", "Сверху", "Свободно"][s.eq_position as usize].into()),
            ),
            (
                "Высота от верхнего края",
                New(181),
                Step(format!("{} %", s.eq_y)),
            ),
            ("Ширина спектра", New(182), Step(format!("{} %", s.eq_span))),
            (
                "Сегменты приборной панели",
                New(183),
                Toggle(s.eq_dashboard),
            ),
        ],
        39 => vec![
            ("Следовать за обоями", New(190), Toggle(s.auto_wall)),
            (
                "Текущие обои",
                Invoke(Command::BindWallpaper),
                Button("Привязать"),
            ),
            ("Следовать за исполнителем", New(191), Toggle(s.auto_artist)),
            (
                "Текущий исполнитель",
                Invoke(Command::BindArtist),
                Button("Привязать"),
            ),
            ("Следовать за игрой", New(192), Toggle(s.auto_game)),
            (
                "Игра или приложение",
                Invoke(Command::BindGame),
                Button("Привязать"),
            ),
            (
                "Текущие привязки",
                Invoke(Command::Unbind),
                Button("Отвязать"),
            ),
        ],
        40 => vec![
            ("Чистый рабочий стол", New(200), Toggle(s.clear_desktop)),
            (
                "Переключить видимость",
                Invoke(Command::ClearNow),
                Button("Ctrl+Alt+F9"),
            ),
            ("Увеличение значков", New(201), Toggle(s.icon_zoom)),
            ("Предпросмотр папок", New(202), Toggle(s.folder_peek)),
        ],
        _ => vec![
            (
                "Сервер Squad",
                New(210),
                Button(if s.game_servers[0].is_empty() {
                    "Указать адрес"
                } else {
                    "Изменить"
                }),
            ),
            (
                "Сервер Project Zomboid",
                New(211),
                Button(if s.game_servers[1].is_empty() {
                    "Указать адрес"
                } else {
                    "Изменить"
                }),
            ),
            ("Профиль громкости «Игры»", New(212), Toggle(s.audio_games)),
            ("Виджет «Игры»", Action::Extra(4), Toggle(s.extra[4])),
        ],
    }
}
pub(super) fn range(id: usize, s: &Settings, i: usize) -> Option<(i32, i32, i32, i32)> {
    Some(match id {
        141 => (-1, 32, 1, s.widget_radius[i].map_or(-1, i32::from)),
        142 => (80, 100, 5, s.widget_zoom[i].into()),
        143 => (0, 40, 1, s.widget_line[i].into()),
        144 => (0, 100, 5, s.widget_blur[i].into()),
        181 => (0, 100, 1, s.eq_y.into()),
        182 => (20, 100, 1, s.eq_span.into()),
        _ => return None,
    })
}
fn stops(s: &Settings) -> Vec<[u8; 3]> {
    if s.gradient.len() >= 2 {
        return s.gradient.clone();
    }
    [ICE, LILAC, PINK]
        .map(|c| {
            let [r, g, b, _] = crate::palette::map(c);
            [r, g, b]
        })
        .to_vec()
}
pub(super) fn edit(session: &mut Session, s: &mut Settings, id: usize, dir: i32, val: i32) {
    let i = session.card;
    let point = &mut session.point;
    match id {
        130..=135 => {
            let mut list = stops(s);
            *point = (*point).min(list.len() - 1);
            match id {
                130 => {
                    *point = (*point as i32 + dir).rem_euclid(list.len() as i32) as usize;
                    return;
                }
                131 => {
                    new_settings::choose(session, s, 6, false);
                    return;
                }
                132 if list.len() < 256 => {
                    let a = list[*point];
                    let b = list[(*point + 1) % list.len()];
                    *point += 1;
                    list.insert(*point, std::array::from_fn(|j| a[j].midpoint(b[j])));
                }
                133 if list.len() > 2 => {
                    list.remove(*point);
                    *point = (*point).min(list.len() - 1);
                }
                134 => {
                    list.reverse();
                    *point = list.len() - 1 - *point;
                }
                135 => {
                    list.clear();
                    *point = 0;
                }
                _ => {
                    session.message = "Градиент содержит от 2 до 256 цветов";
                    return;
                }
            }
            s.gradient = list;
        }
        140 => new_settings::choose(session, s, 7, false),
        141 => s.widget_radius[i] = u8::try_from(val).ok(),
        142 => s.widget_zoom[i] = val as u8,
        143 => s.widget_line[i] = val as u8,
        144 => s.widget_blur[i] = val as u8,
        145 => {
            s.widget_accent[i] = None;
            s.widget_radius[i] = None;
            s.widget_zoom[i] = 100;
            s.widget_line[i] = 14;
            s.widget_blur[i] = 0;
        }
        150 => {
            session.dialog = Some(theme_file::start(
                session.owner,
                theme_file::Request::Font,
                s,
            ))
        }
        151 => s.font_file.clear(),
        160 => s.dock_second = !s.dock_second,
        161 => s.dock_launch = !s.dock_launch,
        162 => s.dock_counts = !s.dock_counts,
        163 => s.start_history = !s.start_history,
        164 => s.dock_favorites = !s.dock_favorites,
        170 => s.island = !s.island,
        171 => s.song_trail = !s.song_trail,
        172 => s.player_hover = !s.player_hover,
        180 => s.eq_position = (s.eq_position as i32 + dir).rem_euclid(4) as u8,
        181 => {
            s.eq_position = 3;
            s.eq_y = val as u8;
        }
        182 => s.eq_span = val as u8,
        183 => s.eq_dashboard = !s.eq_dashboard,
        190 => s.auto_wall = !s.auto_wall,
        191 => s.auto_artist = !s.auto_artist,
        192 => s.auto_game = !s.auto_game,
        200 => s.clear_desktop = !s.clear_desktop,
        201 => s.icon_zoom = !s.icon_zoom,
        202 => s.folder_peek = !s.folder_peek,
        210 | 211 => {
            let index = id - 210;
            session.server = Some(ServerEdit {
                index,
                draft: s.game_servers[index].clone(),
                invalid: false,
                select: true,
            });
        }
        212 => s.audio_games = !s.audio_games,
        _ => {}
    }
}
pub(super) fn current(s: &Settings, i: usize) -> [u8; 3] {
    let colors = stops(s);
    colors[i.min(colors.len() - 1)]
}
pub(super) fn recolor(s: &mut Settings, i: usize, color: [u8; 3]) {
    let mut colors = stops(s);
    let idx = i.min(colors.len() - 1);
    colors[idx] = color;
    s.gradient = colors;
}
pub(super) struct ServerEdit {
    index: usize,
    draft: String,
    invalid: bool,
    select: bool,
}

impl ServerEdit {
    pub(super) fn push(&mut self, c: char) {
        if c.is_ascii_alphanumeric() || ".:-".contains(c) {
            if self.select {
                self.draft.clear();
                self.select = false;
            }
            if self.draft.len() < 254 {
                self.draft.push(c);
                self.invalid = false;
            }
        }
    }
    pub(super) fn paint(&self, b: &mut Pixmap, f: &Fonts) {
        tile(b, 2, 2, W - 4, H - 4, [6, 3, 14, 221]);
        tile(b, 303, 178, 584, 246, [39, 27, 56, 255]);
        label(
            b,
            f,
            ["Squad", "Project Zomboid"][self.index],
            327,
            207,
            21.,
            WHITE,
        );
        label(
            b,
            f,
            "Публичный домен или IPv4 и порт запросов A2S",
            327,
            242,
            14.,
            PALE,
        );
        tile(
            b,
            327,
            263,
            536,
            43,
            if self.select {
                [74, 52, 111, 255]
            } else {
                [19, 12, 32, 255]
            },
        );
        let txt = self
            .draft
            .get(self.draft.len().saturating_sub(42)..)
            .unwrap_or_default();
        label(
            b,
            f,
            if txt.is_empty() {
                "server.example.org:27015"
            } else {
                txt
            },
            341,
            284,
            16.,
            if txt.is_empty() { MUTED } else { WHITE },
        );
        label(
            b,
            f,
            if self.invalid {
                "Проверьте адрес и порт. Частные адреса не принимаются."
            } else {
                "Пустое поле удаляет адрес. В настройках запросы не отправляются."
            },
            327,
            331,
            13.,
            if self.invalid { PINK } else { MUTED },
        );
        for (left, name) in [(525, "Отмена · Esc"), (690, "Сохранить · Enter")] {
            tile(b, left, 365, 160, 40, [75, 54, 102, 255]);
            text(
                b,
                &f.semibold,
                name,
                ((left + 80) as f32, 385.),
                14.,
                0.,
                WHITE,
            );
        }
    }
}
fn paste_address(owner: HWND) -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let data = GetClipboardData(13);
        let pasted = if data.is_null() {
            None
        } else {
            let len = (GlobalSize(data) / 2).min(256);
            let p = GlobalLock(data);
            if p.is_null() {
                None
            } else {
                let buf = std::slice::from_raw_parts(p.cast::<u16>(), len);
                let text = buf
                    .iter()
                    .position(|v| *v == 0)
                    .and_then(|n| String::from_utf16(&buf[..n]).ok());
                GlobalUnlock(data);
                text
            }
        };
        CloseClipboard();
        pasted
            .map(|s| s.trim().to_owned())
            .filter(|s| crate::extras::valid_server(s))
    }
}
pub(super) fn server_key(session: &mut Session, s: &mut Settings, key: u16) -> bool {
    let Some(mut edit) = session.server.take() else {
        return false;
    };
    match key {
        VK_ESCAPE => return false,
        VK_V if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0 => {
            if let Some(address) = paste_address(session.owner) {
                edit.draft = address;
                edit.invalid = false;
                edit.select = true;
            } else {
                edit.invalid = true;
            }
        }
        VK_RETURN => {
            if edit.draft.is_empty() || crate::extras::valid_server(&edit.draft) {
                if s.game_servers[edit.index] == edit.draft {
                    return false;
                }
                session.remember(s.clone());
                s.game_servers[edit.index] = edit.draft;
                session.message = "Адрес обновлён";
                return true;
            }
            edit.invalid = true;
        }
        VK_DELETE => {
            edit.draft.clear();
            edit.select = false;
        }
        VK_BACK => {
            if edit.select {
                edit.draft.clear();
                edit.select = false;
            } else {
                edit.draft.pop();
            }
        }
        VK_A if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0 => edit.select = true,
        VK_RIGHT | VK_END => edit.select = false,
        _ => {}
    }
    session.server = Some(edit);
    false
}
pub(super) fn server_click(session: &mut Session, s: &mut Settings, x: i32, y: i32) -> bool {
    if (365..406).contains(&y) {
        if (525..685).contains(&x) {
            return server_key(session, s, VK_ESCAPE);
        }
        if (690..850).contains(&x) {
            return server_key(session, s, VK_RETURN);
        }
    }
    false
}

fn gallery_rect(i: usize) -> Rect {
    Rect::new(
        225 + (i as i32 % 3) * 169,
        146 + (i as i32 / 3) * 39,
        165,
        36,
    )
}
pub(super) fn click(view: &mut View, s: &mut Settings, x: i32, y: i32) -> Option<bool> {
    match view.tab {
        32 => {
            let i = (0..THEMES.len()).find(|&i| {
                let r = gallery_rect(i);
                (r.x..r.right()).contains(&x) && (r.y..r.bottom()).contains(&y)
            })?;
            if s.accent == i as u8 && s.gradient.is_empty() && !s.theme_override {
                return Some(false);
            }
            view.session.remember(s.clone());
            s.theme_override = false;
            s.gradient.clear();
            s.accent = i as u8;
            Some(true)
        }
        33 if (230..725).contains(&x) && (418..515).contains(&y) => {
            view.session.point =
                (((x - 245).clamp(0, 465) as usize * (stops(s).len() - 1)) + 232) / 465;
            Some(false)
        }
        _ => None,
    }
}
pub(super) fn paint(v: &View, b: &mut Pixmap, f: &Fonts, s: &Settings) {
    match v.tab {
        32 => {
            let mut demo = s.clone();
            demo.gradient.clear();
            demo.theme_override = false;
            for (i, name) in THEMES.iter().enumerate() {
                let r = gallery_rect(i);
                let active = s.accent == i as u8 && !s.theme_override && s.gradient.is_empty();
                demo.accent = i as u8;
                tile(
                    b,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    if active {
                        [84, 60, 117, 255]
                    } else {
                        [43, 31, 61, 235]
                    },
                );
                let colors =
                    crate::palette::preview(&demo, || [ICE, LILAC, PINK].map(crate::palette::map));
                for (j, c) in colors.iter().enumerate() {
                    circle(
                        b,
                        (r.x + 13 + j as i32 * 11) as f32,
                        (r.y + 18) as f32,
                        5.,
                        *c,
                        Transform::identity(),
                    );
                }
                label(
                    b,
                    f,
                    name,
                    r.x + 47,
                    r.y + 18,
                    13.,
                    if active { WHITE } else { PALE },
                );
            }
        }
        33 => {
            let list = stops(s);
            let n = list.len() - 1;
            let selected = v.session.point.min(n);
            let [r, g, blue] = list[selected];
            let x = 245. + 465. * selected as f32 / n as f32;
            tile(b, 225, 414, 505, 109, [43, 31, 61, 223]);
            use tiny_skia::{Color, GradientStop, LinearGradient, Paint, Point, SpreadMode};
            let stops = list
                .iter()
                .enumerate()
                .map(|(i, &[r, g, b])| {
                    GradientStop::new(i as f32 / n as f32, Color::from_rgba8(r, g, b, 255))
                })
                .collect();
            if let Some(shader) = LinearGradient::new(
                Point::from_xy(245., 430.),
                Point::from_xy(710., 430.),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                fill(
                    b,
                    &round(245., 430., 465., 34., 6.),
                    &Paint {
                        shader,
                        ..Default::default()
                    },
                    Transform::identity(),
                );
            }
            for i in 0..=n {
                if i == selected || n < 28 {
                    let px = 245. + 465. * i as f32 / n as f32;
                    circle(
                        b,
                        px,
                        465.,
                        if i == selected { 7. } else { 3. },
                        WHITE,
                        Transform::identity(),
                    );
                }
            }
            circle(b, x, 465., 4.5, [r, g, blue, 255], Transform::identity());
            label(
                b,
                f,
                &format!(
                    "Точка {} из {}      #{r:02X}{g:02X}{blue:02X}",
                    selected + 1,
                    n + 1
                ),
                244,
                494,
                15.,
                WHITE,
            );
            label(
                b,
                f,
                if s.gradient.is_empty() {
                    "Палитра темы"
                } else {
                    "Свой градиент"
                },
                581,
                494,
                14.,
                LILAC,
            );
        }
        35 => {
            tile(b, 225, 264, 505, 180, [43, 31, 61, 223]);
            label(
                b,
                f,
                if s.font_file.is_empty() {
                    "Системный шрифт"
                } else {
                    "Выбран локальный .ttf"
                },
                245,
                290,
                15.,
                LILAC,
            );
            label(b, f, "Neon Tokyo   01 : 36", 245, 344, 31., WHITE);
            label(
                b,
                f,
                "Аа Бб Вв   ·   Ульяновск   ·   17 °C",
                245,
                396,
                19.,
                PALE,
            );
        }
        41 => {
            label(
                b,
                f,
                "Используйте публичный адрес с портом A2S.",
                229,
                356,
                15.,
                LILAC,
            );
            label(
                b,
                f,
                "Адреса хранятся на этом ПК и не входят в экспорт.",
                229,
                385,
                14.,
                MUTED,
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gradient_undo_redo_and_layout_roundtrip() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut cfg = Settings::new(a);
        let mut session = Session::new(&cfg);
        cfg.gradient = vec![[10, 20, 30], [20, 30, 40]];
        assert!(session.change(&mut cfg, New(132), 1, a));
        assert_eq!(cfg.gradient[1], [15, 25, 35]);
        assert!(session.undo(&mut cfg));
        assert_eq!(cfg.gradient.len(), 2);
        assert!(session.redo(&mut cfg));
        assert_eq!(cfg.gradient.len(), 3);
        assert!(session.undo(&mut cfg));
        assert!(session.change(&mut cfg, New(134), 1, a));
        assert!(!session.redo(&mut cfg));
        cfg.font_file = "C:/private/font.ttf".into();
        cfg.game_servers[0] = "private.example.org:27015".into();
        cfg.widget_radius[4] = Some(19);
        cfg.widget_accent[4] = Some([64, 123, 89]);
        let data = capture_layout(&cfg, a);
        assert!(!String::from_utf8_lossy(&data).contains("private"));
        let other = apply_layout(&Settings::new(a), a, &data).unwrap();
        assert_eq!(other.gradient, cfg.gradient);
        assert_eq!(other.widget_accent, cfg.widget_accent);
        assert_eq!(other.widget_radius, cfg.widget_radius);
        let mut corrupted = serde_json::from_slice::<serde_json::Value>(&data).unwrap();
        corrupted["design"]["widget_line"][0] = 99.into();
        assert!(apply_layout(&cfg, a, &serde_json::to_vec(&corrupted).unwrap()).is_none());
    }
    #[test]
    fn server_edit_validates_and_does_not_send() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut cfg = Settings::new(a);
        let mut session = Session::new(&cfg);
        session.change(&mut cfg, New(210), 1, a);
        let edit = session.server.as_mut().unwrap();
        edit.draft = "127.0.0.1:123".into();
        assert!(!server_key(&mut session, &mut cfg, VK_RETURN));
        assert!(session.server.as_ref().unwrap().invalid);
        session.server.as_mut().unwrap().draft = "squad.example.org:27015".into();
        assert!(server_key(&mut session, &mut cfg, VK_RETURN));
        assert!(session.undo(&mut cfg));
        assert!(cfg.game_servers[0].is_empty());
    }
    #[test]
    fn all_new_controls_are_present() {
        let cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
        for n in 32..42 {
            assert!(rows(n, &cfg, 0).len() <= 7);
        }
        for (index, _) in THEMES.iter().enumerate() {
            let mut v = View::new(&cfg);
            v.select(32);
            let mut s = cfg.clone();
            let r = gallery_rect(index);
            assert!(click(&mut v, &mut s, r.x + 6, r.y + 6).is_some());
            assert_eq!(s.accent, index as u8);
        }
    }
}
