//! Offline city editor. Location lookup belongs to the weather worker.
use super::*;

const LIMIT: usize = 1024;
const BUTTONS: [(i32, i32, &str); 4] = [
    (300, 126, "Авто по сети"),
    (561, 140, "Отмена · Esc"),
    (713, 177, "Сохранить · Enter"),
    (438, 111, "Вставить"),
];

pub(super) struct Editor {
    draft: String,
    caret: usize, // UTF-8 byte boundary
    selected: bool,
    error: Option<&'static str>,
}

fn width(f: &Fonts, c: char, px: f32) -> f32 {
    f.semibold.metrics(c, px).advance_width
}
pub(super) fn caption(f: &Fonts, value: &str) -> String {
    if value.is_empty() {
        return "Авто по сети".into();
    }
    let city = value
        .split_once("://")
        .and_then(|(_, rest)| {
            rest.split(['?', '#'])
                .next()?
                .trim_end_matches('/')
                .rsplit('/')
                .next()
        })
        .unwrap_or(value);
    let mut available = 135.;
    let mut visible = String::new();
    for c in city.chars() {
        available -= width(f, c, 14.);
        if available < 0. {
            visible.push('…');
            break;
        }
        visible.push(c);
    }
    visible
}
impl Editor {
    pub(super) fn new(value: &str) -> Self {
        Self {
            draft: value.into(),
            caret: value.len(),
            selected: !value.is_empty(),
            error: None,
        }
    }
    fn clear_selection(&mut self) -> bool {
        if self.selected {
            *self = Self::new("");
            true
        } else {
            false
        }
    }
    fn insert(&mut self, value: &str) {
        let size = if self.selected { 0 } else { self.draft.len() };
        if size + value.len() > LIMIT || value.chars().any(char::is_control) {
            self.error = Some("Введите название или короткую ссылку в одну строку.");
            return;
        }
        self.clear_selection();
        self.draft.insert_str(self.caret, value);
        self.caret += value.len();
        self.error = None;
    }
    pub(super) fn push(&mut self, c: char) {
        if c != ' ' || !(self.selected || self.draft.is_empty()) {
            self.insert(c.encode_utf8(&mut [0; 4]));
        }
    }
    fn left(&self) -> usize {
        self.draft[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn right(&self) -> usize {
        self.caret
            + self.draft[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8)
    }
    fn viewport(&self, f: &Fonts) -> (usize, usize, f32) {
        let mut start = self.caret;
        let mut x = 0.;
        let mut end = self.caret;
        for (i, c) in self.draft[..self.caret].char_indices().rev() {
            let w = width(f, c, 17.);
            if x + w > 550. {
                break;
            }
            start = i;
            x += w;
        }
        let mut w = x;
        for c in self.draft[self.caret..].chars() {
            w += width(f, c, 17.);
            if w > 550. {
                break;
            }
            end += c.len_utf8();
        }
        (start, end, x)
    }
    pub(super) fn paint(&self, b: &mut Pixmap, f: &Fonts) {
        tile(b, 2, 2, W - 4, H - 4, [6, 3, 14, 217]);
        tile(b, 272, 153, 646, 296, [114, 83, 151, 255]);
        tile(b, 273, 154, 644, 294, [33, 22, 49, 255]);
        label(b, f, "Город для погоды", 300, 190, 23., WHITE);
        label(b, f, "Яндекс Погода", 772, 190, 15., LILAC);
        label(
            b,
            f,
            "Введите название города или вставьте ссылку на его прогноз через Ctrl+V.",
            300,
            226,
            14.,
            PALE,
        );
        let edge = if self.error.is_some() { PINK } else { LILAC };
        tile(b, 300, 249, 590, 52, edge);
        tile(b, 301, 250, 588, 50, [17, 11, 29, 255]);
        let (start, end, offset) = self.viewport(f);
        if self.selected {
            tile(
                b,
                313,
                259,
                offset.ceil() as i32 + 8,
                32,
                [80, 54, 125, 255],
            )
        }
        if self.draft.is_empty() {
            label(b, f, "Например, Нижний Новгород", 323, 275, 16., MUTED);
        } else {
            label(b, f, &self.draft[start..end], 317, 275, 17., WHITE);
        }
        if !self.selected {
            tile(b, 317 + offset.round() as i32, 264, 2, 23, LILAC)
        }
        let help = if self.draft.trim().is_empty() {
            "Яндекс определит город по сети. VPN может повлиять на результат."
        } else {
            "«Авто по сети» сразу сбросит выбор города. Esc отменит ввод."
        };
        label(
            b,
            f,
            self.error.unwrap_or(help),
            300,
            328,
            13.,
            if self.error.is_some() { PINK } else { MUTED },
        );
        for (i, (x, w, name)) in BUTTONS.into_iter().enumerate() {
            tile(
                b,
                x,
                377,
                w,
                43,
                match i {
                    2 => [105, 64, 160, 255],
                    0 => [53, 41, 85, 255],
                    _ => [48, 34, 67, 255],
                },
            );
            text(
                b,
                &f.semibold,
                name,
                ((x + w / 2) as f32, 398.),
                14.,
                0.,
                if i == 0 { ICE } else { WHITE },
            );
        }
    }
}

fn paste(owner: HWND) -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let result = (|| {
            let data = GetClipboardData(13); // CF_UNICODETEXT
            if data.is_null() {
                return None;
            }
            let len = (GlobalSize(data) / 2).min(LIMIT + 1);
            let ptr = GlobalLock(data);
            if ptr.is_null() {
                return None;
            }
            let text = std::slice::from_raw_parts(ptr.cast::<u16>(), len);
            let value = text
                .iter()
                .position(|v| *v == 0)
                .and_then(|n| String::from_utf16(&text[..n]).ok());
            GlobalUnlock(data);
            value
        })();
        CloseClipboard();
        result
    }
}
pub(super) fn key(session: &mut Session, s: &mut Settings, k: u16, ctrl: bool) -> bool {
    let Some(mut edit) = session.city.take() else {
        return false;
    };
    match k {
        VK_ESCAPE => return false,
        VK_RETURN => {
            if let Some(value) = neon_core::weather::city_input(edit.draft.trim()) {
                if value == s.weather_city {
                    return false;
                }
                let previous = s.clone();
                s.weather_city = value;
                session.remember(previous, s);
                session.message = if s.weather_city.is_empty() {
                    "Город определяется по сети"
                } else {
                    "Город сохранён"
                };
                return true;
            }
            edit.error = Some("Проверьте название города или ссылку на Яндекс Погоду.");
        }
        VK_A if ctrl => {
            edit.selected = !edit.draft.is_empty();
            edit.caret = edit.draft.len();
        }
        VK_V if ctrl => match paste(session.owner) {
            Some(text) if !text.trim().is_empty() => edit.insert(text.trim()),
            _ => {
                edit.error =
                    Some("Не удалось вставить текст. Скопируйте название города или ссылку.")
            }
        },
        VK_HOME | VK_END | VK_LEFT | VK_RIGHT => {
            edit.caret = match k {
                VK_HOME => 0,
                VK_END => edit.draft.len(),
                VK_LEFT if ctrl || edit.selected => 0,
                VK_LEFT => edit.left(),
                _ if ctrl || edit.selected => edit.draft.len(),
                _ => edit.right(),
            };
            edit.selected = false;
        }
        VK_BACK | VK_DELETE => {
            if !edit.clear_selection() {
                let (start, end) = if k == VK_BACK {
                    (edit.left(), edit.caret)
                } else {
                    (edit.caret, edit.right())
                };
                edit.draft.replace_range(start..end, "");
                edit.caret = start;
            }
            edit.error = None;
        }
        _ => {}
    }
    session.city = Some(edit);
    false
}
pub(super) fn click(session: &mut Session, s: &mut Settings, x: i32, y: i32, f: &Fonts) -> bool {
    if (377..420).contains(&y) {
        for (i, (left, w, _)) in BUTTONS.into_iter().enumerate() {
            if (left..left + w).contains(&x) {
                if i == 3 {
                    return key(session, s, VK_V, true);
                }
                if i == 0 {
                    session.city = Some(Editor::new(""))
                }
                return key(
                    session,
                    s,
                    if i == 1 { VK_ESCAPE } else { VK_RETURN },
                    false,
                );
            }
        }
    }
    if (300..890).contains(&x) && (249..301).contains(&y) {
        if let Some(edit) = session.city.as_mut() {
            let (start, end, _) = edit.viewport(f);
            let mut dx = 317.;
            edit.selected = false;
            edit.caret = start;
            for c in edit.draft[start..end].chars() {
                let w = width(f, c, 17.);
                if (x as f32) < dx + w * 0.5 {
                    break;
                }
                edit.caret += c.len_utf8();
                dx += w;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cyrillic_draft_is_transactional() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut cfg = Settings::new(area);
        let mut session = Session::new(&cfg);
        assert!(!session.change(&mut cfg, Action::City, 1, area));
        let edit = session.city.as_mut().unwrap();
        for c in "Казнь".chars() {
            edit.push(c)
        }
        key(&mut session, &mut cfg, VK_LEFT, false);
        key(&mut session, &mut cfg, VK_LEFT, false);
        session.city.as_mut().unwrap().push('а');
        assert!(key(&mut session, &mut cfg, VK_RETURN, false));
        assert_eq!(
            cfg.weather_city,
            neon_core::weather::city_input("Казань").unwrap()
        );
        session.change(&mut cfg, Action::City, 1, area);
        session
            .city
            .as_mut()
            .unwrap()
            .insert("https://example.org/weather");
        assert!(!key(&mut session, &mut cfg, VK_RETURN, false));
        assert!(session.city.as_ref().unwrap().error.is_some());
        key(&mut session, &mut cfg, VK_ESCAPE, false);
        assert!(session.city.is_none());
        assert_eq!(
            cfg.weather_city,
            neon_core::weather::city_input("Казань").unwrap()
        );
        session.change(&mut cfg, Action::City, 1, area);
        key(&mut session, &mut cfg, VK_BACK, false);
        assert!(key(&mut session, &mut cfg, VK_RETURN, false));
        assert!(cfg.weather_city.is_empty());
        assert!(session.undo(&mut cfg));
        assert!(!cfg.weather_city.is_empty());
        session.change(&mut cfg, Action::City, 1, area);
        session
            .city
            .as_mut()
            .unwrap()
            .insert("https://yandex.ru/pogoda/ru/kazan?test=1");
        assert!(key(&mut session, &mut cfg, VK_RETURN, false));
        assert_eq!(cfg.weather_city, "https://yandex.ru/pogoda/ru/kazan");
    }
    #[test]
    #[ignore = "requires local Windows fonts"]
    fn preview_city() {
        let mut cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
        cfg.weather_city = "Санкт-Петербург".into();
        let mut v = View::new(&cfg);
        let f = Fonts::load().unwrap();
        v.select(2);
        let list = rows(2, &cfg, 1);
        let index = list.iter().position(|row| row.1 == Action::City).unwrap();
        assert!(!v.activate(&mut cfg, &list, index, 1, area()));
        let b = v.draw(&cfg, &f, &list);
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            b.save_png(std::path::PathBuf::from(dir).join("center-city.png"))
                .unwrap();
        }
        assert!(click(&mut v.session, &mut cfg, 360, 400, &f));
        assert!(cfg.weather_city.is_empty());
    }
}
