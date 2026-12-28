use super::{edge, fill, round, solid, text, Fonts, ICE, LILAC, PALE, PINK, WHITE};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs,
    io::{ErrorKind, Read},
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, Transform};

#[derive(serde::Deserialize)]
struct Entry {
    date: NaiveDate,
    time: String,
    title: String,
}
type Item = (NaiveDateTime, String);
const LIMIT: u64 = 256 * 1024;
fn parse(raw: &str) -> Option<Vec<Item>> {
    let entries: Vec<Entry> = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let mut list = Vec::new();
    for e in entries {
        let title = e.title.trim();
        if title.is_empty() || title.chars().count() > 160 || title.chars().any(char::is_control) {
            return None;
        }
        let clock = NaiveTime::parse_from_str(&e.time, "%H:%M").ok()?;
        list.push((e.date.and_time(clock), title.to_owned()));
    }
    list.sort();
    list.dedup();
    Some(list)
}
fn path() -> std::path::PathBuf {
    crate::config::folder().join("events.json")
}
fn load() -> Option<Vec<Item>> {
    let mut raw = String::new();
    match fs::File::open(path()) {
        Ok(file) => {
            file.take(LIMIT + 1).read_to_string(&mut raw).ok()?;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    }
    if raw.len() as u64 > LIMIT {
        return None;
    }
    parse(&raw)
}
pub(crate) fn edit() {
    use std::io::Write;
    let file = path();
    let _ = fs::create_dir_all(crate::config::folder());
    if let Ok(mut f) = fs::File::create_new(&file) {
        let _ = f.write_all(
            b"[

]
",
        );
    }
    if let Some(dir) = std::env::var_os("SystemRoot") {
        let exe = std::path::PathBuf::from(dir)
            .join("System32")
            .join("notepad.exe");
        let _ = std::process::Command::new(exe).arg(file).spawn();
    }
}

#[derive(Default)]
struct Agenda {
    items: Vec<Item>,
    delivered: BTreeSet<Item>,
    invalid: bool,
    next: Option<Instant>,
    reload: Option<Instant>,
    timer: Option<Instant>,
    minute: Option<NaiveDateTime>,
}
thread_local! {static AGENDA:RefCell<Agenda>=RefCell::new(Agenda::default());}
impl Agenda {
    fn update(
        &mut self,
        instant: Instant,
        now: NaiveDateTime,
        changed: Option<Option<Vec<Item>>>,
    ) -> (bool, Vec<String>) {
        let mut notices = Vec::new();
        let mut repaint = false;
        if let Some(data) = changed {
            repaint = self.invalid != data.is_none();
            self.invalid = data.is_none();
            if let Some(items) = data {
                repaint |= items != self.items;
                self.items = items;
            }
        }
        if repaint || self.minute != Some(now) {
            self.minute = Some(now);
            self.delivered.retain(|(date, _)| date.date() >= now.date());
            for item in self.items.iter().filter(|(at, _)| *at == now) {
                if self.delivered.insert(item.clone()) {
                    notices.push(format!("{} · {}", now.format("%H:%M"), item.1));
                }
            }
        }
        if self.timer.is_some_and(|end| instant >= end) {
            self.timer = None;
            notices.push("25 минут прошло · Пора отдохнуть".into());
            repaint = true;
        }
        (repaint, notices)
    }
}
pub(crate) fn tick() -> (bool, Vec<String>) {
    AGENDA.with_borrow_mut(|agenda| {
        let now = Instant::now();
        if agenda.next.is_some_and(|next| now < next) {
            return (false, Vec::new());
        }
        agenda.next = Some(now + Duration::from_secs(1));
        let data = if agenda.reload.is_none_or(|at| now >= at) {
            agenda.reload = Some(now + Duration::from_secs(5));
            Some(load())
        } else {
            None
        };
        let (changed, messages) = agenda.update(now, super::local(), data);
        let page = super::card_page(0);
        (
            (page > 0 && changed) || (page == 2 && agenda.timer.is_some()),
            messages,
        )
    })
}
pub(super) fn has_date(date: NaiveDate) -> bool {
    AGENDA.with_borrow(|a| a.items.iter().any(|(at, _)| at.date() == date))
}
pub(super) fn toggle_timer() {
    AGENDA.with_borrow_mut(|a| {
        if a.timer.take().is_none() {
            a.timer = Some(Instant::now() + Duration::from_secs(1500));
        }
    });
}
pub(super) fn draw(fonts: &Fonts, b: &mut Pixmap, t: Transform) {
    let s = b.width() as f32 / 412.;
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    AGENDA.with_borrow(|a| {
        let now = super::local();
        label(b, "События", 68., 26., 18., WHITE);
        label(
            b,
            &now.format("%d.%m    %H:%M").to_string(),
            322.,
            26.,
            15.,
            LILAC,
        );
        let mut count = 0;
        for (i, (date, title)) in a
            .items
            .iter()
            .filter(|(at, _)| *at >= now)
            .take(2)
            .enumerate()
        {
            count += 1;
            let y = 56. + 28. * i as f32;
            label(
                b,
                &date.format("%d.%m  %H:%M").to_string(),
                77.,
                y,
                14.,
                ICE,
            );
            let mut shown = String::new();
            let mut width = 0.;
            for ch in title.chars() {
                width += fonts.semibold.metrics(ch, 15. * s).advance_width;
                if width > 220. * s {
                    shown.push('…');
                    break;
                }
                shown.push(ch);
            }
            label(b, &shown, 263., y, 15., WHITE);
        }
        if count == 0 {
            label(b, "Нет ближайших событий", 206., 58., 16., PALE);
            label(b, "ПКМ → Редактировать события", 206., 82., 14., LILAC);
        }
        label(
            b,
            if a.invalid {
                "Ошибка events.json"
            } else {
                "Таймер отдыха"
            },
            106.,
            124.,
            15.,
            if a.invalid { PINK } else { PALE },
        );
        let button = round(208., 108., 182., 32., 13.);
        fill(b, &button, &solid([102, 68, 146, 130]), t);
        super::line(b, &button, &edge(390., 0.), 1., t);
        let action = a.timer.map_or_else(
            || "Старт   ·   25 мин".into(),
            |end| {
                let remaining = end
                    .saturating_duration_since(Instant::now())
                    .as_secs_f32()
                    .ceil() as u64;
                format!("Отмена   ·   {:02}:{:02}", remaining / 60, remaining % 60)
            },
        );
        label(b, &action, 299., 124., 15., WHITE);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agenda_parses_and_deduplicates() {
        let one = r#"{"date":"2026-12-29","time":"15:30","title":"Встреча"}"#;
        assert!(parse(&format!("[{}]", one.replace("15:30", "25:30"))).is_none());
        let list = parse(&format!("[{one},{one}]")).unwrap();
        assert_eq!(list.len(), 1);
        let now = list[0].0;
        let t = Instant::now();
        let mut a = Agenda::default();
        assert_eq!(a.update(t, now, Some(Some(list.clone()))).1.len(), 1);
        assert!(a.update(t, now, Some(None)).1.is_empty());
        assert_eq!(a.items, list);
        assert!(a.update(t, now, Some(Some(list))).1.is_empty());
    }
    #[test]
    fn timer_only_once() {
        let now = super::super::local();
        let t = Instant::now();
        let mut a = Agenda {
            timer: Some(t + Duration::from_secs(25)),
            ..Agenda::default()
        };
        assert!(a.update(t, now, None).1.is_empty());
        assert_eq!(a.update(t + Duration::from_secs(25), now, None).1.len(), 1);
        assert!(a
            .update(t + Duration::from_secs(30), now, None)
            .1
            .is_empty());
    }
}
