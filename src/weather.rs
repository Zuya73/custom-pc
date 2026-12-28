use chrono::{DateTime, Datelike, Duration, NaiveDateTime, Timelike};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{ffi::c_void, fs, ptr::null};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};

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
pub const URL: &str = "https://yandex.ru/pogoda/ru/ulyanovsk";
pub fn now() -> NaiveDateTime {
    DateTime::from(std::time::SystemTime::now()).naive_utc() + Duration::hours(4)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forecast {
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
    pub pressure: Option<i32>,
    pub humidity: Option<i32>,
    pub daylight: Option<(String, String)>,
    pub hours: Vec<(u8, i32, Option<u8>)>,
    #[serde(default)]
    pub periods: [Vec<Period>; 3],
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
impl Forecast {
    pub fn valid(&self) -> bool {
        self.at.date() == now().date() && (self.at - now()).num_minutes().abs() < 360
    }
    pub fn cached() -> Option<Self> {
        serde_json::from_slice::<Self>(
            &fs::read(crate::config::folder().join("weather.json")).ok()?,
        )
        .ok()
        .filter(Self::valid)
    }
    pub fn fetch() -> Option<Self> {
        let forecast = parse(&download()?, now())?;
        let dir = crate::config::folder();
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(
            dir.join("weather.json"),
            serde_json::to_vec(&forecast).ok()?,
        );
        Some(forecast)
    }
}

fn num(s: &str) -> Option<i32> {
    s.replace('−', "-")
        .parse()
        .ok()
        .filter(|n| (-75..=65).contains(n))
}
fn parse(page: &str, at: NaiveDateTime) -> Option<Forecast> {
    let clean = Regex::new(r"(?is)<script\b[^>]*>.*?</script>|<style\b[^>]*>.*?</style>")
        .ok()?
        .replace_all(page, "");
    let html = clean
        .replace("&nbsp;", " ")
        .replace('\u{a0}', " ")
        .replace("&minus;", "−");
    let fact=Regex::new(r"(?i)Ульяновск,\s*погода сейчас:\s*([^.<,]{1,65}?)(?:[.,]|\s+закончится)[^<]{0,400}?температура воздуха\s*([−+\-]?\d+)°").ok()?.captures(&html)?;
    let temp = num(&fact[2])?;
    let condition = fact[1]
        .trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{200c}')
        .to_owned();
    let current = html[fact.get(0)?.start()..].split('<').next()?;
    let field = |pattern: &str| {
        Regex::new(pattern)
            .ok()?
            .captures(current)?
            .get(1)
            .map(|v| v.as_str())
    };
    let mut details = Details {
        feels: field(r"(?i)ощущается как\s*([+−\-]?\d+)°").and_then(num),
        wind: field(r"(?i)скорость ветра\s*(\d{1,2}(?:[.,]\d)?)\s*м/с").map(String::from),
        pressure: field(r"(?i)давление\s*(\d{3})\s*мм").and_then(|v| v.parse().ok()),
        humidity: field(r"(?i)влажность\s*(\d{1,3})%")
            .and_then(|v| v.parse().ok())
            .filter(|v| *v <= 100),
        ..Details::default()
    };
    let night = Regex::new(r"Восход (\d\d:\d\d), Закат (\d\d:\d\d)")
        .ok()?
        .captures(&html)
        .map(|p| {
            details.daylight = Some((p[1].to_owned(), p[2].to_owned()));
            let t = at.format("%H:%M").to_string();
            t.as_str() < &p[1] || t.as_str() > &p[2]
        })
        .unwrap_or(!(6..20).contains(&at.hour()));
    let mut days = [Day {
        low: 99,
        high: -99,
        rain: false,
        snow: false,
        storm: false,
    }; 3];
    days[0].include(temp, &condition);
    // Yandex's summary percentages are humidity. Use the actual precipitation descriptions.
    let parts=Regex::new(r"(?i)(?:утром(?: температура воздуха)?|днём|вечером|ночью)\s*([+\-−]?\d+)°[^<]*?ощущается как ([^,<]*),\s*([^<]{1,90}?), скорость ветра").ok()?;
    for (i, d) in days.iter_mut().enumerate() {
        let date = at + Duration::days(i as i64);
        let pattern = format!(
            r"(?i)\b{} {}:\s*<br\s*/?>\s*утром",
            date.day(),
            MONTHS[date.month0() as usize]
        );
        let offset = Regex::new(&pattern).ok()?.find(&html)?.start();
        let section = html[offset..].split("</p>").next()?;
        let mut count = 0;
        for v in parts.captures_iter(section) {
            let temp = num(&v[1])?;
            d.include(temp, &v[3]);
            details.periods[i].push(Period {
                temp,
                feels: num(v[2].trim().trim_end_matches('°')),
                condition: v[3].trim().to_owned(),
            });
            count += 1;
        }
        if count != 4 {
            return None;
        }
    }
    if Regex::new("AppShortForecastDay_subtitle[^>]*>Сегодня<")
        .ok()?
        .is_match(&html)
    {
        for (i, t) in Regex::new(r"AppShortForecastDay_temperature[^>]*>([+\-−]?\d+)°<")
            .ok()?
            .captures_iter(&html)
            .take(6)
            .enumerate()
        {
            days[i / 2].include(num(&t[1])?, "");
        }
    }
    let mut last = 0;
    let mut day = 0;
    for cap in
        Regex::new(r"(?i)<p[^>]*>\s*(\d{2}):00:\s*([+\-−]?\d+)°,\s*([^<]{1,80}?), Ощущается как[^<]*?(?:Вероятность осадков (\d{1,3})%|</p>)")
            .ok()?
            .captures_iter(&html)
    {
        let hour = num(&cap[1])?;
        if hour < last {
            day += 1
        }
        if day > 1 {
            break;
        }
        last = hour;
        let degrees=num(&cap[2])?;
        if details.hours.len()<6 && hour<24 && (day>0 || hour>=at.hour() as i32){
            details.hours.push((hour as u8,degrees,cap.get(4).and_then(|s|s.as_str().parse().ok()).filter(|v|*v<=100)));
        }
        days[day].include(degrees, &cap[3]);
    }
    Some(Forecast {
        at,
        temp,
        condition,
        night,
        details,
        days,
    })
}

struct Request(*mut c_void);
impl Request {
    fn new(h: *mut c_void) -> Option<Self> {
        if h.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn download() -> Option<String> {
    // Synchronous WinHTTP runs only on the weather worker. Handles are closed in reverse order.
    unsafe {
        let session = Request::new(WinHttpOpen(
            w!("NeonTokyo/0.1"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 9500);
        let host = Request::new(WinHttpConnect(session.0, w!("yandex.ru"), 443, 0))?;
        let req = Request::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            w!("/pogoda/ru/ulyanovsk"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSendRequest(
            req.0,
            w!("Accept-Language: ru-RU,ru\r\n"),
            u32::MAX,
            null(),
            0,
            0,
            0,
        ) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        let mut buf = [0u8; 16384];
        let mut bytes = Vec::new();
        while bytes.len() < 6 * 1024 * 1024 {
            let mut count = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut count) == 0 {
                return None;
            }
            if count == 0 {
                return String::from_utf8(bytes).ok();
            }
            bytes.extend_from_slice(&buf[..count as usize]);
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_partial_forecast() {
        assert!(parse("bad data", now()).is_none());
    }
    #[test]
    fn year_rollover() {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 31)
            .unwrap()
            .and_hms_opt(21, 0, 0)
            .unwrap();
        let mut page = "Ульяновск, погода сейчас: Ясно. Температура воздуха −4°".to_string();
        for date in ["31 декабря", "1 января", "2 января"] {
            page += &format!("<p>{date}:");
            for part in [
                "утром температура воздуха −5",
                "днём +2",
                "вечером 0",
                "ночью −2",
            ] {
                page += &format!("<br />{part}°, ощущается как −2°, снег, скорость ветра 2 м/с");
            }
            page += "</p>";
        }
        let enriched=page.replace("Ясно. Температура воздуха −4°","Слабый снег закончится ночью, около 2:40, Температура воздуха -8°, ощущается как −13°. Скорость ветра 3 м/с, южный. Давление 762 мм рт. ст.. Влажность 68%. Восход 09:07, Закат 16:28");
        let extra = parse(
            &(enriched + "<p>21:00: -8°, снег, Ощущается как -13°. Вероятность осадков 90%</p>"),
            at,
        )
        .unwrap();
        assert_eq!(extra.details.feels, Some(-13));
        assert_eq!(extra.details.hours[0], (21, -8, Some(90)));
        assert_eq!(extra.details.pressure, Some(762));
        assert_eq!(extra.details.periods[2][1].feels, Some(-2));
        assert_eq!(extra.details.periods[1][0].temp, -5);
        assert_eq!(extra.condition, "Слабый снег");
        let f = parse(&page, at).unwrap();
        assert_eq!(
            (f.days[2].low, f.days[2].high, f.days[2].wet()),
            (-5, 2, "Снег")
        );
    }
}
