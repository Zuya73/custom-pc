use super::*;
use std::collections::VecDeque;
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Probe {
    hop: u32,
    pub(super) replies: VecDeque<Option<u32>>,
}
impl Probe {
    pub(super) fn record(&mut self, probe: Option<(u32, Option<u32>)>) {
        let Some((hop, reply)) = probe else {
            *self = Self::default();
            return;
        };
        if self.hop != hop {
            self.replies.clear();
            self.hop = hop
        }
        self.replies.push_back(reply);
        if self.replies.len() > 30 {
            self.replies.pop_front();
        }
    }
    pub(super) fn title(&self) -> String {
        let n = self.replies.len();
        if n == 0 {
            return "Шлюз  ·  —".into();
        }
        let loss = (self.replies.iter().filter(|v| v.is_none()).count() * 100 + n / 2) / n;
        let latency = match self.replies.back().copied().flatten() {
            Some(0) => "<1 мс".into(),
            Some(v) => format!("{v} мс"),
            None => "—".into(),
        };
        format!("Шлюз {latency}  ·  потери {loss}%")
    }
}
pub(super) fn network(b: &mut Pixmap, t: Transform, stats: &Snapshot) {
    for (j, ink) in [ICE, PINK].into_iter().enumerate() {
        let peak = stats
            .traffic
            .iter()
            .flatten()
            .map(|r| r[j])
            .fold(1., f32::max);
        for (i, pair) in stats.traffic.iter().enumerate() {
            let Some(v) = pair else { continue };
            let h = 2. + 17. * (v[j] / peak).clamp(0., 1.);
            fill(
                b,
                &round(
                    32. + 184. * j as f32 + 5.5 * i as f32,
                    137. - h,
                    3.8,
                    h,
                    1.9,
                ),
                &solid(ink),
                t,
            );
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) latency: bool,
    pub(super) pages: [u8; 15],
    pub(super) available: [u64; 15],
    pub(super) servers: [servers::Server; 2],
    pub(super) mixer: crate::dock::MixFeed,
    pub(super) energy: history::Hour,
    pub(super) sensors: u8,
    pub(super) memory_sort: bool,
}
fn open(path: &str) -> bool {
    let s = crate::layer::wide(path);
    (unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            s.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    } as isize)
        > 32
}
const SHORTCUTS: [(&str, &str); 6] = [
    ("Параметры", "ms-settings:"),
    ("Bluetooth", "ms-settings:bluetooth"),
    ("Сеть", "ms-settings:network"),
    ("Звук", "ms-settings:sound"),
    ("Экран", "ms-settings:display"),
    ("Загрузки", "shell:Downloads"),
];
fn shortcut(x: i32, y: i32) -> Option<usize> {
    if !(30..380).contains(&x) || !(56..136).contains(&y) {
        return None;
    }
    let (a, b) = (x - 30, y - 56);
    (a % 119 < 112 && b % 42 < 36).then_some((a / 119 + b / 42 * 3) as usize)
}
impl Extras {
    fn steam_rows(&self) -> Vec<&sources::Game> {
        self.state.games(&self.sample)
    }
    pub(crate) fn click(&mut self, h: HWND, p: POINT) -> bool {
        let Some((i, start, x, y)) = self.press.take() else {
            return false;
        };
        if self.cards[i].as_ref().is_none_or(|card| card.hwnd != h)
            || (p.x - start.x).abs() > 3
            || (p.y - start.y).abs() > 3
            || !self.enabled[i]
        {
            return false;
        }
        let mut target = None;
        match i {
            4 if self.state.pages[4] == 2 && (53..141).contains(&y) && (22..390).contains(&x) => {
                self.state.servers[((y - 53) / 44) as usize].request();
                self.dirty[4] = true;
            }
            1 | 2 | 4 => {
                self.state.pages[i] = next_page(self.state.available[i], self.state.pages[i]);
                self.dirty[i] = true;
            }
            7 => {
                self.state.pages[i] ^= 1;
                self.dirty[i] = true;
            }
            3 | 6 if y < 50 => {
                self.state.pages[i] ^= 1;
                self.dirty[i] = true;
            }
            0 | 13 => {
                match i {
                    0 => self.state.latency = !self.state.latency,
                    _ => {
                        self.state.sensors = next_page(self.state.available[13], self.state.sensors)
                    }
                }
                self.dirty[i] = true;
            }
            3 => target = Some("shell:Downloads".into()),
            5 => edit_notes(),
            6 if (55..139).contains(&y) && (22..390).contains(&x) => {
                if let Some(game) = self.steam_rows().get(((y - 55) / 28) as usize) {
                    target = Some(format!("steam://rungameid/{}", game.id));
                }
            }
            9 => {
                if let Some(n) = shortcut(x, y) {
                    target = Some(SHORTCUTS[n].1.into())
                }
            }
            11 => target = Some("shell:RecycleBinFolder".into()),
            12 => {
                self.state.memory_sort = !self.state.memory_sort;
                self.dirty[i] = true;
            }
            _ => {}
        }
        if target.is_some_and(|s| !open(&s)) {
            self.messages
                .push("Не удалось открыть выбранный объект".into())
        }
        true
    }
}
impl State {
    pub(super) fn games<'a>(&self, sample: &'a Sample) -> Vec<&'a sources::Game> {
        let mut rows: Vec<_> = sample.games.iter().collect();
        if self.pages[6] > 0 {
            rows.retain(|v| v.minutes.is_some_and(|n| n > 0));
            rows.sort_by_key(|v| std::cmp::Reverse(v.minutes))
        }
        rows.truncate(3);
        rows
    }
    pub(super) fn draw(&self, b: &mut Pixmap, fonts: &Fonts, index: usize, sample: &Sample) {
        let s = b.width() as f32 / 412.;
        let t = Transform::from_scale(s, b.height() as f32 / 154.);
        let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
            text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
        };
        let button = |b: &mut Pixmap, txt: &str, x: f32, y: f32, w: f32, col| {
            fill(b, &round(x, y, w, 36., 10.), &solid([162, 131, 190, 43]), t);
            label(b, txt, x + w / 2., y + 17., 15., col);
        };
        match index {
            6 => {
                let games = self.games(sample);
                if games.is_empty() {
                    label(
                        b,
                        if self.pages[6] > 0 {
                            "Нет данных о времени в играх"
                        } else {
                            "Нет установленных игр Steam"
                        },
                        206.,
                        94.,
                        16.,
                        PALE,
                    )
                }
                for (i, g) in games.iter().enumerate() {
                    let y = 69. + 28. * i as f32;
                    // The Windows UI font can lack U+25B6. Keep the play mark
                    // consistent in the live card and the settings preview.
                    let mut mark = tiny_skia::PathBuilder::new();
                    mark.move_to(35., y - 5.);
                    mark.line_to(44., y);
                    mark.line_to(35., y + 5.);
                    mark.close();
                    fill(b, &mark.finish().unwrap(), &solid(PINK), t);
                    label(b, &shorten(fonts, &g.name, s, 209.), 166., y, 15., WHITE);
                    let duration = match g.minutes {
                        Some(v) if v < 60 => format!("{v} мин"),
                        Some(v) => format!("{} ч {:02} м", v / 60, v % 60),
                        None => "—".into(),
                    };
                    label(b, &duration, 333., y, 14., ICE);
                }
            }
            7 => {
                for (i, status) in sample.discord.iter().enumerate() {
                    let x = 114. + 184. * i as f32;
                    label(b, ["Воспроизведение", "Микрофон"][i], x, 74., 15., PALE);
                    let (name, col) = match status {
                        Some(true) => ("Активно", PINK),
                        Some(false) => ("Нет потока", ICE),
                        None => ("Недоступно", LILAC),
                    };
                    label(b, name, x, 108., 19., col);
                }
            }
            9 => {
                for (i, (name, _)) in SHORTCUTS.iter().enumerate() {
                    button(
                        b,
                        name,
                        30. + 119. * (i % 3) as f32,
                        56. + 42. * (i / 3) as f32,
                        112.,
                        [ICE, LILAC, PINK][i % 3],
                    );
                }
            }
            _ => {
                if let Some((count, bytes)) = sample.bin {
                    label(b, "Объектов", 113., 70., 15., PALE);
                    label(b, "Размер", 297., 70., 15., PALE);
                    label(b, &count.to_string(), 113., 106., 25., ICE);
                    let mut value = bytes as f64;
                    let mut unit = "Б";
                    for suffix in ["КБ", "МБ", "ГБ", "ТБ"] {
                        if value < 1024. {
                            break;
                        }
                        value /= 1024.;
                        unit = suffix;
                    }
                    label(
                        b,
                        &format!("{value:.1} {unit}").replace('.', ","),
                        297.,
                        106.,
                        24.,
                        PINK,
                    );
                } else {
                    label(b, "Корзина недоступна", 206., 95., 16., PALE)
                }
            }
        }
    }
}
#[test]
fn route_history_and_hotspots() {
    let mut p = Probe::default();
    p.record(Some((1, Some(12))));
    p.record(Some((1, None)));
    assert!(p.title().contains("50%"));
    p.record(Some((2, Some(0))));
    assert_eq!(p.replies.len(), 1);
    assert_eq!(shortcut(119, 65), Some(0));
    assert_eq!(shortcut(375, 122), Some(5));
    assert_eq!(shortcut(145, 60), None);
}
