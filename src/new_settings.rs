//! Extended controls share the inspector's state, keyboard and undo paths.
use super::*;
use Action::New;
use Control::{Button, Step, Toggle};

pub(super) const TABS: &[(&str, &str)] = &[
    (
        "Конструктор",
        "Три акцента, фон и текст. Цвета сохраняются при смене темы.",
    ),
    (
        "Панель и «Пуск»",
        "Для каждого набора используются группы из «Пуска».",
    ),
    (
        "Карточки",
        "В колонке и стопке у всех карточек один масштаб.",
    ),
    (
        "Плеер",
        "Нажмите на обложку или заголовок, чтобы раскрыть плеер.",
    ),
    (
        "Полосы и цвет",
        "Число полос ограничено шириной экрана. Ноль означает авто.",
    ),
];
fn target(s: &Settings, id: u8) -> [u8; 3] {
    match id {
        0..=2 => s.theme_colors[id as usize],
        3 => s.theme_surface,
        4 => s.theme_text,
        _ => s.spectrum_rgb,
    }
}
pub(super) fn card_rows(s: &Settings, i: usize) -> Vec<Row> {
    vec![
        (
            "Масштаб карточки",
            New(70),
            Step(if s.card_scale(i) == s.scale && s.widget_scale[i] == 0 {
                format!("Общий · {}%", s.scale)
            } else {
                format!("{} %", s.card_scale(i))
            }),
        ),
        ("Общая колонка", New(71), Toggle(s.column[i])),
        (
            "Обновлять данные",
            New(72),
            Step(match s.widget_interval[i] {
                0 => "Авто".into(),
                n => format!("{} с", n),
            }),
        ),
    ]
}
pub(super) fn rows(id: usize, s: &Settings, card: usize) -> Vec<Row> {
    let target_index = s.theme_target.min(4);
    match id {
        0 => vec![
            ("Пользовательская тема", New(0), Toggle(s.theme_override)),
            (
                "Элемент",
                New(1),
                Step(
                    ["Акцент 1", "Акцент 2", "Акцент 3", "Фон", "Текст"][target_index as usize]
                        .into(),
                ),
            ),
            ("Цвет элемента", New(2), Button("Выбрать цвет")),
            ("Взять цвет с экрана", New(3), Button("Пипетка")),
            (
                "Тень карточек",
                New(4),
                Step(format!("{} %", s.theme_shadow)),
            ),
            ("Обводка карточек", New(5), Toggle(s.theme_edge)),
            ("Перелив обводки", New(6), Toggle(s.theme_flow)),
        ],
        1 => vec![
            ("Увеличение при наведении", New(10), Toggle(s.dock_zoom)),
            ("Температура в трее", New(11), Toggle(s.dock_temps)),
            ("Счётчики уведомлений", New(12), Toggle(s.dock_badges)),
            (
                "Закреплённые приложения",
                New(13),
                Step(["Все", "Работа", "Игры", "Общение", "Медиа"][s.dock_set as usize].into()),
            ),
            (
                "Масштаб меню «Пуск»",
                New(14),
                Step(format!("{} %", s.start_scale)),
            ),
            (
                "Положение «Пуска»",
                New(15),
                Step(["По центру", "Слева", "Справа"][s.start_side as usize].into()),
            ),
        ],
        2 => vec![
            (
                "Карточка",
                Action::PickCard,
                Step(layout_editor::LABELS[card].into()),
            ),
            (
                "Подробности при наведении",
                New(20),
                Toggle(s.widget_details),
            ),
            ("Приборы RX-7", New(21), Toggle(s.gauge)),
            (
                "Первый показатель",
                New(22),
                Step(["CPU", "GPU", "RAM", "VRAM"][s.metric_order as usize].into()),
            ),
            (
                "Адаптация к ярким обоям",
                New(23),
                Toggle(s.adaptive_contrast),
            ),
            ("Пауза под другими окнами", New(24), Toggle(s.pause_covered)),
        ],
        3 => vec![
            ("Раскрывать плеер", New(30), Toggle(s.expand_player)),
            ("Обложка на размытом фоне", New(31), Toggle(s.cover_blur)),
            ("Спектр в плеере", New(32), Toggle(s.player_bars)),
            (
                "Цвета обложки",
                New(33),
                Toggle(s.accent == 3 && !s.theme_override),
            ),
            (
                "Сохранить текущие акценты",
                New(34),
                Button("Закрепить цвета"),
            ),
            ("Обложка трека", Action::Cover, Toggle(!s.hide_cover)),
        ],
        _ => vec![
            (
                "Число полос",
                New(40),
                Step(if s.spectrum_count == 0 {
                    "Авто".into()
                } else {
                    s.spectrum_count.to_string()
                }),
            ),
            ("Ширина", New(41), Step(format!("{} px", bar_width(s)))),
            (
                "Минимальный зазор",
                New(42),
                Step(format!("{} px", bar_gap(s))),
            ),
            ("Отдельный цвет", New(43), Toggle(s.spectrum_color)),
            ("Цвет спектра", New(44), Button("Выбрать цвет")),
            (
                "Использовать тему и авторазмер",
                New(45),
                Button("Сбросить"),
            ),
        ],
    }
}
fn bar_width(s: &Settings) -> u8 {
    if s.spectrum_width == 0 {
        3
    } else {
        s.spectrum_width
    }
}
fn bar_gap(s: &Settings) -> u8 {
    if s.spectrum_width == 0 {
        3
    } else {
        s.spectrum_gap
    }
}
pub(super) fn sample(id: usize, card: usize) -> usize {
    match id {
        4..=6 => 200 + card,
        11 | 12 => 102,
        10 | 13 => 100,
        14 | 15 => 101,
        21 | 22 => 201,
        20 | 23 | 24 | 70..=72 => 200 + card,
        30..=34 => 203,
        40..=45 => 0,
        _ => 2,
    }
}
pub(super) fn range(id: usize, s: &Settings, card: usize) -> Option<(i32, i32, i32, i32)> {
    Some(match id {
        4 => (0, 100, 5, s.theme_shadow.into()),
        14 => (80, 120, 5, s.start_scale.into()),
        40 => (0, 512, 8, s.spectrum_count.into()),
        41 => (1, 12, 1, bar_width(s).into()),
        42 => (0, 20, 1, bar_gap(s).into()),
        70 => (60, 150, 5, s.card_scale(card)),
        72 => (0, 60, 1, s.widget_interval[card].into()),
        _ => return None,
    })
}
pub(super) fn paint_color(s: &mut Settings, id: u8, rgb: [u8; 3]) -> bool {
    match id {
        0..=2 => s.theme_colors[id as usize] = rgb,
        3 => s.theme_surface = rgb,
        4 => s.theme_text = rgb,
        5 => {
            s.spectrum_rgb = rgb;
            s.spectrum_color = true;
            return true;
        }
        _ => return false,
    }
    s.theme_override = true;
    true
}
fn choose(session: &mut Session, s: &Settings, id: u8, dropper: bool) {
    use theme_file::Reply;
    let (tx, rx) = std::sync::mpsc::channel();
    session.dialog = Some(rx);
    let owner = session.owner as usize;
    let start = target(s, id);
    session.message = if dropper {
        "Наведите на цвет и нажмите Enter. Esc отменяет."
    } else {
        "Выберите цвет в диалоге Windows"
    };
    std::thread::spawn(move || {
        let reply = if dropper {
            eyedropper(owner as HWND).map_or(Reply::Status("Выбор отменён"), Reply::Color)
        } else {
            theme_file::choose_color(owner as HWND, start)
        };
        let _ = tx.send(match reply {
            Reply::Color(rgb) => Reply::Paint(id, rgb),
            other => other,
        });
    });
}
fn eyedropper(owner: HWND) -> Option<[u8; 3]> {
    use windows_sys::Win32::Graphics::Gdi::*;
    let started = Instant::now();
    let mut arm = false;
    unsafe {
        while started.elapsed().as_secs() < 30
            && IsWindowVisible(owner) != 0
            && GetForegroundWindow() == owner
        {
            if GetAsyncKeyState(VK_ESCAPE as i32) < 0 {
                return None;
            }
            if GetAsyncKeyState(VK_RETURN as i32) >= 0 {
                arm = true
            } else if arm {
                let p = cursor();
                let dc = GetDC(std::ptr::null_mut());
                if dc.is_null() {
                    return None;
                }
                let pixel = GetPixel(dc, p.x, p.y);
                ReleaseDC(std::ptr::null_mut(), dc);
                let [r, g, b, _] = pixel.to_le_bytes();
                return (pixel != u32::MAX).then_some([r, g, b]);
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
    None
}
pub(super) fn change(session: &mut Session, s: &mut Settings, id: usize, dir: i32, area: Rect) {
    let i = session.card;
    let val = range(id, s, i).map_or(0, |(lo, hi, step, x)| (x + dir * step).clamp(lo, hi));
    let inc = |x: u8, n| (i32::from(x) + dir).rem_euclid(n) as u8;
    match id {
        0 => s.theme_override = !s.theme_override,
        1 => s.theme_target = inc(s.theme_target, 5),
        2 | 3 => choose(session, s, s.theme_target, id == 3),
        4 => s.theme_shadow = val as u8,
        5 => {
            s.theme_edge = !s.theme_edge;
            if !s.theme_edge {
                s.theme_flow = false;
            }
        }
        6 => {
            s.theme_flow = !s.theme_flow;
            if s.theme_flow {
                s.theme_edge = true
            }
        }
        10 => s.dock_zoom = !s.dock_zoom,
        11 => s.dock_temps = !s.dock_temps,
        12 => s.dock_badges = !s.dock_badges,
        13 => s.dock_set = inc(s.dock_set, 5),
        14 => s.start_scale = val as u8,
        15 => s.start_side = inc(s.start_side, 3),
        20 => s.widget_details = !s.widget_details,
        21 => s.gauge = !s.gauge,
        22 => s.metric_order = inc(s.metric_order, 4),
        23 => s.adaptive_contrast = !s.adaptive_contrast,
        24 => s.pause_covered = !s.pause_covered,
        30 => s.expand_player = !s.expand_player,
        31 => s.cover_blur = !s.cover_blur,
        32 => s.player_bars = !s.player_bars,
        33 => {
            s.accent = if s.accent == 3 && !s.theme_override {
                0
            } else {
                3
            };
            s.theme_override = false
        }
        34 => {
            s.theme_colors = [ICE, LILAC, PINK].map(|c| {
                let [r, g, b, _] = crate::palette::map(c);
                [r, g, b]
            });
            s.theme_override = true;
            session.message = "Акценты сохранены в конструкторе";
        }
        40 => s.spectrum_count = val as u16,
        41 => {
            s.spectrum_gap = bar_gap(s);
            s.spectrum_width = val as u8
        }
        42 => {
            s.spectrum_width = bar_width(s);
            s.spectrum_gap = val as u8
        }
        43 => s.spectrum_color = !s.spectrum_color,
        44 => choose(session, s, 5, false),
        45 => {
            s.spectrum_count = 0;
            s.spectrum_width = 0;
            s.spectrum_gap = 0;
            s.spectrum_color = false
        }
        70 => {
            for j in 0..19 {
                if i == j
                    || (s.column[i] && s.column[j])
                    || (s.stacks[i] != 0 && s.stacks[j] == s.stacks[i])
                {
                    s.widget_scale[j] = if val == 60 { 0 } else { val as u8 };
                }
            }
            s.arrange_cards(area);
        }
        71 => {
            s.column[i] = !s.column[i];
            if s.column[i] {
                s.stacks[i] = 0;
            }
            s.arrange_cards(area);
        }
        72 => s.widget_interval[i] = val as u8,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_steps_start_from_effective_size_and_follow_column() {
        let area = Rect::new(0, 0, 2560, 1440);
        let mut s = Settings::new(area);
        let mut v = Session::new(&s);
        let base = s.scale;
        assert!(v.change(&mut s, New(70), 1, area));
        assert_eq!(s.card_scale(0), base + 5);
        assert!(v.change(&mut s, New(71), 1, area));
        v.card = 1;
        s.stacks[1] = 2;
        assert!(v.change(&mut s, New(71), 1, area));
        assert_eq!(s.stacks[1], 0);
        assert_eq!(s.card_scale(1), base + 5);
        assert!(v.change(&mut s, New(70), 1, area));
        assert_eq!(s.card_scale(0), base + 10);
        assert_eq!(s.card_scale(1), base + 10);
        assert_eq!(s.card_scale(2), base);
        assert!(v.change(&mut s, New(70), -50, area));
        assert_eq!(s.widget_scale[..2], [0, 0]);
    }
    #[test]
    fn custom_colors_round_trip_and_edge_switch_is_consistent() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(area);
        let mut v = Session::new(&s);
        for id in 0..=5 {
            assert!(paint_color(&mut s, id, [56, 80, id]));
            assert_eq!(target(&s, id), [56, 80, id]);
        }
        assert!(s.theme_override && s.spectrum_color);
        assert!(v.change(&mut s, New(6), 1, area));
        assert!(s.theme_flow && s.theme_edge);
        assert!(v.change(&mut s, New(5), 1, area));
        assert!(!s.theme_flow && !s.theme_edge);
        let json = serde_json::to_string(&s).unwrap();
        let other: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(other.theme_colors, s.theme_colors);
        assert_eq!(other.spectrum_rgb, s.spectrum_rgb);
    }
}
