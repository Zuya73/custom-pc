//! Read-only shell probe is invoked explicitly. The display never scans
//! processes, calls Explorer, or writes logs during rendering.
use super::*;
use crate::health::{self, Event, Explorer, Item};

const N: usize = 10;
#[derive(Default)]
pub(super) struct Page {
    pub(super) page: usize,
    seen: Option<Instant>,
    items: Vec<Item>,
    probe: Option<(PanelMode, Explorer)>,
}
impl Page {
    pub(super) fn refresh(&mut self) -> bool {
        if self.seen.is_some_and(|t| t.elapsed().as_millis() < 900) {
            return false;
        }
        self.seen = Some(Instant::now());
        if self.page > 0 {
            return false;
        }
        let next = health::snapshot();
        if self.items == next {
            return false;
        }
        self.items = next;
        true
    }
    pub(super) fn action(&mut self, id: usize, mode: PanelMode) {
        match id {
            120 => {
                let result = health::check(mode);
                self.probe = Some((mode, result));
                health::record(Event::Explorer(result));
                self.page = 0;
            }
            121 => {
                self.page = (self.page + 1).min(self.items.len().saturating_sub(1) / N);
            }
            122 => {
                self.page = self.page.saturating_sub(1);
            }
            123 => {
                health::clear();
                self.page = 0;
                self.probe = None;
            }
            _ => return,
        }
        self.seen = None;
        self.refresh();
    }
    pub(super) fn draw(&self, b: &mut Pixmap, f: &Fonts, s: &Settings) {
        let result = self
            .probe
            .filter(|(mode, _)| *mode == s.panel_mode)
            .map(|p| p.1);
        tile(b, 225, 323, 505, 142, [46, 34, 65, 136]);
        label(b, f, "ОСНОВНАЯ ПАНЕЛЬ  /  EXPLORER", 242, 346, 12., LILAC);
        let status = result.map_or("Проверка ещё не запускалась", Explorer::name);
        label(
            b,
            f,
            status,
            242,
            379,
            17.,
            if result.is_some_and(Explorer::warning) {
                PINK
            } else {
                WHITE
            },
        );
        let help = match result {
            Some(Explorer::Missing | Explorer::Hung) => {
                "Дождитесь ответа Проводника и проверьте ещё раз."
            }
            Some(Explorer::Geometry) => "Проверьте масштаб Windows и положение панели внизу.",
            Some(Explorer::Misaligned | Explorer::Behind) => {
                "Уберите другие панели или выберите режим Windows."
            }
            Some(Explorer::Hidden | Explorer::Inactive) => {
                "Проверьте автоскрытие и полноэкранные приложения."
            }
            Some(Explorer::Ready) => "На момент проверки проблем с панелью не обнаружено.",
            None => "Проверьте панель, если кнопки смещены или дублируются.",
        };
        label(b, f, help, 242, 410, 14., PALE);
        label(
            b,
            f,
            "Проверка не меняет окна и не перезапускает Проводник.",
            242,
            436,
            13.,
            MUTED,
        );
        label(
            b,
            f,
            "Долгий кадр — от 35 мс и 2,5 периода. Пауза — от 150 мс.",
            229,
            499,
            13.,
            MUTED,
        );
        tile(b, 742, 25, 1, H - 50, [170, 130, 220, 53]);
        label(b, f, "ТЕКУЩИЙ СЕАНС", 761, 31, 12., LILAC);
        label(b, f, "События", 761, 61, 19., WHITE);
        label(
            b,
            f,
            &format!(
                "{} / {}",
                self.page + 1,
                self.items.len().div_ceil(N).max(1)
            ),
            1094,
            61,
            14.,
            LILAC,
        );
        if self.items.is_empty() {
            label(b, f, "Событий пока нет", 762, 116, 15., MUTED);
        }
        for (i, item) in self.items.iter().skip(self.page * N).take(N).enumerate() {
            let y = 110 + i as i32 * 44;
            let [h, m, ss] = item.clock;
            tile(b, 756, y - 19, 412, 39, [46, 34, 65, 194]);
            circle(
                b,
                771.,
                y as f32,
                3.5,
                if item.event.warning() { PINK } else { ICE },
                Transform::identity(),
            );
            label(b, f, &format!("{h:02}:{m:02}:{ss:02}"), 783, y, 12., MUTED);
            label(b, f, &item.event.title(), 846, y, 14., WHITE);
            if item.count > 1 {
                label(
                    b,
                    f,
                    &format!("×{}", item.count.min(9999)),
                    1116,
                    y,
                    12.,
                    LILAC,
                );
            }
        }
        label(
            b,
            f,
            "Повторы за 5 с объединены. Показана пиковая задержка.",
            760,
            566,
            13.,
            MUTED,
        );
    }
}
