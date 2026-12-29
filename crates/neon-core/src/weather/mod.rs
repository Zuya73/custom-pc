//! Weather domain. Callers supply the downloaded HTML and UTC timestamp.
//! The serialized forecast keeps the desktop application's cache schema.
use chrono::{Duration, NaiveDateTime};
use serde::{Deserialize, Serialize};

mod location;
mod parser;
pub use location::city_input;

pub const MONTHS: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];
pub const DAYS: [&str; 7] = ["ПН", "ВТ", "СР", "ЧТ", "ПТ", "СБ", "ВС"];
pub const URL: &str = "https://yandex.ru/pogoda/ru";
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forecast {
    pub city: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    choice: String,
    #[serde(default)]
    offset: i32,
    #[serde(skip)]
    pub from_cache: bool,
    pub at: NaiveDateTime,
    pub temp: i32,
    pub condition: String,
    pub night: bool,
    pub days: [Day; 3],
    #[serde(default)]
    pub details: Details,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Details {
    pub feels: Option<i32>,
    pub wind: Option<String>,
    #[serde(default)]
    pub direction: Option<String>,
    pub pressure: Option<i32>,
    pub humidity: Option<i32>,
    pub daylight: Option<(String, String)>,
    pub hours: Vec<(u8, i32, Option<u8>)>,
    #[serde(default)]
    pub hourly_conditions: Vec<String>,
    #[serde(default)]
    pub periods: [Vec<Period>; 3],
    // Optional days 4–7, indexed by date even if a section is missing.
    #[serde(default)]
    pub extended: [Option<Day>; 4],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Period {
    pub temp: i32,
    pub feels: Option<i32>,
    pub condition: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Day {
    pub low: i32,
    pub high: i32,
    rain: bool,
    snow: bool,
    storm: bool,
}
impl Day {
    fn include(&mut self, n: i32, condition: &str) {
        self.low = self.low.min(n);
        self.high = self.high.max(n);
        let c = condition.to_lowercase();
        self.rain |= ["дожд", "ливен", "ливн", "морос", "гроз", "мокрый"]
            .iter()
            .any(|s| c.contains(s));
        self.snow |= ["снег", "снеж", "метел", "пург", "град", "крупа"]
            .iter()
            .any(|s| c.contains(s));
        self.storm |= c.contains("гроз");
    }
    pub fn wet(&self) -> &'static str {
        match (self.storm, self.rain, self.snow) {
            (true, _, _) => "Гроза",
            (_, true, true) => "Снег с дождём",
            (_, true, _) => "Дождь",
            (_, _, true) => "Снег",
            _ => "Сухо",
        }
    }
}

/// Validated target for a single Yandex Weather request. An empty slug
/// selects the site's automatic locality.
pub struct CityRequest<'a> {
    choice: &'a str,
    slug: String,
}
impl<'a> CityRequest<'a> {
    pub fn new(choice: &'a str) -> Option<Self> {
        Some(Self {
            choice,
            slug: location::requested(choice)?,
        })
    }
    pub fn slug(&self) -> &str {
        &self.slug
    }
    pub fn parse(&self, body: &str, utc: NaiveDateTime) -> Option<Forecast> {
        let offset = location::offset(body)?;
        let at = utc.checked_add_signed(Duration::seconds(i64::from(offset)))?;
        let mut forecast = parser::parse(body, at)?;
        forecast.offset = offset;
        forecast.choice = self.choice.to_owned();
        if !self.slug.is_empty() {
            forecast.slug.clone_from(&self.slug);
        }
        forecast.valid_at(at).then_some(forecast)
    }
}
impl Forecast {
    pub fn url(&self) -> String {
        location::url(&self.slug)
    }
    pub fn offset_seconds(&self) -> i32 {
        self.offset
    }
    pub fn local_at(&self, utc: NaiveDateTime) -> NaiveDateTime {
        utc + Duration::seconds(i64::from(self.offset))
    }
    /// Compare against a time in the forecast city's local calendar.
    pub fn valid_at(&self, at: NaiveDateTime) -> bool {
        let age = at - self.at;
        !self.city.trim().is_empty()
            && self.city.len() <= 400
            && !self.city.chars().any(char::is_control)
            && (-12 * 3600..=14 * 3600).contains(&self.offset)
            && self.at.date() == at.date()
            && age >= Duration::zero()
            && age < Duration::hours(6)
            && !self.condition.trim().is_empty()
            && (-75..=65).contains(&self.temp)
            && self
                .days
                .iter()
                .chain(self.details.extended.iter().flatten())
                .all(|d| d.low <= d.high && d.low >= -75 && d.high <= 65)
    }
    pub fn from_cache_bytes(bytes: &[u8], choice: &str, utc: NaiveDateTime) -> Option<Self> {
        let mut f: Self = serde_json::from_slice(bytes).ok()?;
        f.from_cache = true;
        (f.choice == choice && f.valid_at(f.local_at(utc))).then_some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn utc() -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 31)
            .unwrap()
            .and_hms_opt(21, 15, 0)
            .unwrap()
    }
    fn sample() -> String {
        let mut html = String::from("Казань, погода сейчас: Ясно. Температура воздуха −4°");
        for date in ["1 января", "2 января", "3 января"] {
            html += &format!("<p>{date}:");
            for part in ["утром", "днём", "вечером", "ночью"] {
                html += &format!("<br />{part} −5°, ощущается как −2°, снег, скорость ветра 2 м/с");
            }
            html += "</p>";
        }
        html += r#"\"localTime\":\"2027-01-01T00:15:00+03:00\""#;
        html
    }
    #[test]
    fn response_uses_the_city_calendar() {
        let req = CityRequest::new("Казань").unwrap();
        let html = sample();
        let forecast = req.parse(&html, utc()).unwrap();
        assert_eq!(forecast.local_at(utc()), forecast.at);
        assert_eq!(forecast.at.date(), utc().date().succ_opt().unwrap());
        assert_eq!(forecast.offset_seconds(), 3 * 3600);
        assert_eq!(forecast.url(), format!("{URL}/kazan"));
        assert!(req
            .parse(&html.replace("+03:00", "-03:00"), utc())
            .is_none());
        assert!(req
            .parse(&html.replace("localTime", "bad"), utc())
            .is_none());
        assert!(CityRequest::new("https://example.invalid").is_none());
    }
    #[test]
    fn serialized_forecast_is_scoped_to_city_and_expires_at_six_hours_or_midnight() {
        let time = utc();
        let mut f = CityRequest::new("Казань")
            .unwrap()
            .parse(&sample(), time)
            .unwrap();
        let bytes = serde_json::to_vec(&f).unwrap();
        let load = |at| Forecast::from_cache_bytes(&bytes, "Казань", at);
        assert!(load(time).unwrap().from_cache);
        assert!(load(time + Duration::minutes(359)).is_some());
        assert!(load(time + Duration::hours(6)).is_none());
        assert!(load(time - Duration::seconds(1)).is_none());
        for other in ["", "Москва"] {
            assert!(Forecast::from_cache_bytes(&bytes, other, time).is_none());
        }
        assert!(Forecast::from_cache_bytes(b"{", "Казань", time).is_none());
        f.at = f.at.date().and_hms_opt(23, 59, 59).unwrap();
        assert!(!f.valid_at(f.at + Duration::seconds(1)));
        f.offset = 15 * 3600;
        assert!(!f.valid_at(f.at));
    }
}
