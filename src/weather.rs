use chrono::{DateTime, Datelike, Duration, NaiveDateTime, Timelike};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{ffi::c_void, fs, path::Path, ptr::null, time::Instant};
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
pub const URL: &str = "https://yandex.ru/pogoda/ru";
pub fn now() -> NaiveDateTime {
    DateTime::from(std::time::SystemTime::now()).naive_utc()
}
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
#[path = "weather_city.rs"]
mod location;
pub use location::city_input;
impl Forecast {
    pub fn url(&self) -> String {
        location::url(&self.slug)
    }
    pub fn local_now(&self) -> NaiveDateTime {
        now() + Duration::seconds(i64::from(self.offset))
    }
    fn valid_at(&self, at: NaiveDateTime) -> bool {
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
    pub fn valid(&self) -> bool {
        self.valid_at(self.local_now())
    }
    pub fn cached() -> Option<Self> {
        Self::for_city(&crate::config::Settings::load(crate::layer::area()).weather_city)
    }
    pub fn for_city(choice: &str) -> Option<Self> {
        Self::read_cache(&crate::config::folder(), choice)
    }
    fn read_cache(dir: &Path, choice: &str) -> Option<Self> {
        let mut f: Self = serde_json::from_slice(&fs::read(dir.join("weather.json")).ok()?).ok()?;
        f.from_cache = true;
        (f.choice == choice && f.valid()).then_some(f)
    }
    fn store(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("weather-{}.tmp", std::process::id()));
        let target = dir.join("weather.json");
        let bytes = serde_json::to_vec(self)?;
        let result = fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, target));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    #[cfg(test)]
    pub fn fetch() -> Option<Self> {
        Self::update("").ok()
    }
    pub fn persist(&self) {
        let _ = self.store(&crate::config::folder());
    }
    pub fn update(choice: &str) -> Result<Self, Failure> {
        let slug = location::requested(choice).ok_or(Failure::City)?;
        let path = if slug.is_empty() {
            "/pogoda/ru".to_owned()
        } else {
            format!("/pogoda/ru/{slug}")
        };
        let body = retry(
            || download(&path),
            || std::thread::sleep(std::time::Duration::from_secs(2)),
        )
        .map_err(|e| {
            if !slug.is_empty() && e == Failure::Http(404) {
                Failure::City
            } else {
                e
            }
        })?;
        let offset = location::offset(&body).ok_or(Failure::Format)?;
        let at = now() + Duration::seconds(i64::from(offset));
        let mut f = parse(&body, at).ok_or(Failure::Format)?;
        f.offset = offset;
        f.choice = choice.to_owned();
        if !slug.is_empty() {
            f.slug = slug
        }
        f.valid_at(at).then_some(f).ok_or(Failure::Format)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Network(u32),
    Http(u32),
    Format,
    City,
}
impl Failure {
    fn last() -> Self {
        Self::Network(unsafe { windows_sys::Win32::Foundation::GetLastError() })
    }
    pub fn transient(self) -> bool {
        matches!(
            self,
            Self::Network(
                ERROR_WINHTTP_NAME_NOT_RESOLVED
                    | ERROR_WINHTTP_TIMEOUT
                    | ERROR_WINHTTP_CANNOT_CONNECT
                    | ERROR_WINHTTP_CONNECTION_ERROR
                    | ERROR_WINHTTP_RESEND_REQUEST
            )
        )
    }
    pub fn label(self) -> String {
        match self {
            Self::Network(ERROR_WINHTTP_NAME_NOT_RESOLVED) => {
                "Не удалось найти yandex.ru (DNS)".into()
            }
            Self::Network(ERROR_WINHTTP_TIMEOUT) => "Истекло время ожидания Яндекса".into(),
            Self::Network(code) => format!("Ошибка сети · {code}"),
            Self::Http(code) => format!("Яндекс · HTTP {code}"),
            Self::City => "Город не найден · укажите ссылку на Яндекс Погоду".into(),
            Self::Format => "Неполный ответ Яндекса".into(),
        }
    }
}
fn retry<T>(
    mut fetch: impl FnMut() -> Result<T, Failure>,
    pause: impl FnOnce(),
) -> Result<T, Failure> {
    match fetch() {
        Err(e) if e.transient() => {
            pause();
            fetch()
        }
        other => other,
    }
}

fn num(s: &str) -> Option<i32> {
    s.replace('−', "-")
        .parse()
        .ok()
        .filter(|n| (-75..=65).contains(n))
}
fn compass(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "северный" => "С",
        "северо-восточный" => "СВ",
        "восточный" => "В",
        "юго-восточный" => "ЮВ",
        "южный" => "Ю",
        "юго-западный" => "ЮЗ",
        "западный" => "З",
        "северо-западный" => "СЗ",
        _ => return None,
    })
}
fn parse(page: &str, at: NaiveDateTime) -> Option<Forecast> {
    let clean = Regex::new(r"(?is)<script\b[^>]*>.*?</script>|<style\b[^>]*>.*?</style>")
        .ok()?
        .replace_all(page, "");
    let html = clean
        .replace("&nbsp;", " ")
        .replace('\u{a0}', " ")
        .replace("&minus;", "−");
    let fact=Regex::new(r"(?i),\s*погода сейчас:\s*([^.<,]{1,65}?)(?:[.,]|\s+закончится)[^<]{0,400}?температура воздуха\s*([−+\-]?\d+)°").ok()?.captures(&html)?;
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
        direction: field(r"(?i)скорость ветра\s*\d{1,2}(?:[.,]\d)?\s*м/с,?\s+([а-яё-]{3,30})")
            .and_then(compass)
            .map(str::to_owned),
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
    let read_day = |i: usize, d: &mut Day| -> Option<Vec<Period>> {
        let mut periods = Vec::with_capacity(4);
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
            if !(-75..=65).contains(&temp) {
                return None;
            }
            periods.push(Period {
                temp,
                feels: num(v[2].trim().trim_end_matches('°')),
                condition: v[3].trim().to_owned(),
            });
            count += 1;
        }
        (count == 4).then_some(periods)
    };
    for (i, d) in days.iter_mut().enumerate() {
        details.periods[i] = read_day(i, d)?;
    }
    for (i, slot) in details.extended.iter_mut().enumerate() {
        let mut d = Day {
            low: 99,
            high: -99,
            rain: false,
            snow: false,
            storm: false,
        };
        if read_day(i + 3, &mut d).is_some() {
            *slot = Some(d)
        }
    }
    if Regex::new("AppShortForecastDay_subtitle[^>]*>Сегодня<")
        .ok()?
        .is_match(&html)
    {
        for (i, t) in Regex::new(r"AppShortForecastDay_temperature[^>]*>([+\-−]?\d+)°<")
            .ok()?
            .captures_iter(&html)
            .take(14)
            .enumerate()
        {
            if i < 6 {
                days[i / 2].include(num(&t[1])?, "");
            } else if let Some(v) = num(&t[1]).filter(|n| (-75..=65).contains(n)) {
                let slot = &mut details.extended[i / 2 - 3];
                if let Some(d) = slot {
                    d.include(v, "")
                }
            }
        }
    }
    let mut last = 0;
    let mut day = 0;
    for cap in
        Regex::new(r"(?i)<p[^>]*>\s*(?:[а-яё]{2,12},\s*)?(\d{2}):00:\s*([+\-−]?\d+)°,\s*([^<]{1,80}?), Ощущается как[^<]*?(?:Вероятность осадков (\d{1,3})%|</p>)")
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
        if details.hours.len()<24 && (0..24).contains(&hour) && (day>0 || hour>=at.hour() as i32) && !details.hours.iter().any(|(h,_,_)|*h==hour as u8){
            let chance=cap.get(4).and_then(|s|s.as_str().parse().ok()).filter(|v|*v<=100);
            details.hours.push((hour as u8,degrees,chance));
            details.hourly_conditions.push(cap[3].trim().to_owned());
        }
        days[day].include(degrees, &cap[3]);
    }
    Some(Forecast {
        city: location::name(page)?,
        slug: location::slug(page).unwrap_or_default(),
        choice: String::new(),
        offset: 0,
        from_cache: false,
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
    fn new(h: *mut c_void) -> Result<Self, Failure> {
        if h.is_null() {
            Err(Failure::last())
        } else {
            Ok(Self(h))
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
fn download(path: &str) -> Result<String, Failure> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let started = Instant::now();
    // Synchronous WinHTTP runs only on the weather worker. Handles are closed in reverse order.
    unsafe {
        let session = Request::new(WinHttpOpen(
            w!("NeonTokyo/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 4500, 5000, 5000, 8500) == 0 {
            return Err(Failure::last());
        }
        let host = Request::new(WinHttpConnect(session.0, w!("yandex.ru"), 443, 0))?;
        let req = Request::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            path.as_ptr(),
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
            return Err(Failure::last());
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(Failure::last());
        }
        if status != 200 {
            return Err(Failure::Http(status));
        }
        let mut buf = [0u8; 16384];
        let mut bytes = Vec::new();
        while bytes.len() < 6 * 1024 * 1024 {
            if started.elapsed().as_secs() >= 20 {
                return Err(Failure::Network(ERROR_WINHTTP_TIMEOUT));
            }
            let mut count = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut count) == 0 {
                return Err(Failure::last());
            }
            if count == 0 {
                return String::from_utf8(bytes).map_err(|_| Failure::Format);
            }
            bytes.extend_from_slice(&buf[..count as usize]);
        }
        Err(Failure::Format)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses live Yandex Weather data for four locations"]
    fn live_city_forecasts() {
        for (choice, city, offset) in [
            ("", "", 0),
            ("Казань", "Казань", 3),
            ("Владивосток", "Владивосток", 10),
            ("https://yandex.ru/pogoda/ru/almaty?via=test", "Алматы", 5),
        ] {
            let f = Forecast::update(choice).unwrap_or_else(|e| panic!("{choice}: {e:?}"));
            assert!(f.valid() && f.details.periods.iter().all(|day| day.len() == 4));
            assert_eq!(f.at.date(), f.local_now().date());
            if !choice.is_empty() {
                assert_eq!(f.city, city);
                assert_eq!(f.offset, offset * 3600);
                assert_eq!(
                    f.url(),
                    format!("{URL}/{}", location::requested(choice).unwrap())
                );
            }
            eprintln!(
                "{} {} UTC{:+} {}",
                f.city,
                f.at.format("%d.%m %H:%M"),
                f.offset / 3600,
                f.url()
            );
        }
    }
    #[test]
    fn retries_only_temporary_network_errors_once() {
        let dns = Failure::Network(ERROR_WINHTTP_NAME_NOT_RESOLVED);
        let mut attempts = 0;
        let mut pauses = 0;
        assert_eq!(
            retry(
                || {
                    attempts += 1;
                    if attempts == 1 {
                        Err(dns)
                    } else {
                        Ok(42)
                    }
                },
                || pauses += 1
            ),
            Ok(42)
        );
        assert_eq!((attempts, pauses), (2, 1));
        attempts = 0;
        assert_eq!(
            retry::<()>(
                || {
                    attempts += 1;
                    Err(dns)
                },
                || pauses += 1
            ),
            Err(dns)
        );
        assert_eq!((attempts, pauses), (2, 2));
        for err in [
            Failure::Http(429),
            Failure::Http(403),
            Failure::Format,
            Failure::Network(ERROR_WINHTTP_SECURE_FAILURE),
        ] {
            assert_eq!(
                retry::<()>(|| Err(err), || panic!("unexpected retry")),
                Err(err)
            );
        }
    }
    #[test]
    fn cache_replace_expiry_and_corruption() {
        let dir = std::env::temp_dir().join(format!(
            "neon-test-{}-{}",
            std::process::id(),
            now().and_utc().timestamp_micros()
        ));
        fs::create_dir(&dir).unwrap();
        let mut f = Forecast {
            city: "Тест".into(),
            slug: "test".into(),
            choice: String::new(),
            offset: 0,
            from_cache: false,
            at: now(),
            temp: -1,
            condition: "Снег".into(),
            night: false,
            days: [Day {
                low: -5,
                high: 0,
                rain: false,
                snow: true,
                storm: false,
            }; 3],
            details: Details::default(),
        };
        f.store(&dir).unwrap();
        assert_eq!(Forecast::read_cache(&dir, "").unwrap().temp, -1);
        assert!(Forecast::read_cache(&dir, "Москва").is_none());
        f.temp = 0;
        f.store(&dir).unwrap();
        let loaded = Forecast::read_cache(&dir, "").unwrap();
        assert_eq!(loaded.temp, 0);
        assert!(loaded.from_cache);
        assert!(!loaded.valid_at(f.at - Duration::seconds(1)));
        assert!(!loaded.valid_at(f.at + Duration::hours(6)));
        f.at -= Duration::days(1);
        f.store(&dir).unwrap();
        assert!(Forecast::read_cache(&dir, "").is_none());
        let path = dir.join("weather.json");
        fs::write(&path, b"{").unwrap();
        assert!(Forecast::read_cache(&dir, "").is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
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
        let mut week = page.clone();
        let last = page.split_once("<p>2 января").unwrap().1;
        for i in 3..=6 {
            week += &format!("<p>{i} января{last}")
        }
        let full = parse(&week, at).unwrap();
        assert!(full
            .details
            .extended
            .iter()
            .flatten()
            .all(|d| d.wet() == "Снег" && d.low == -5 && d.high == 2));
        assert_eq!(full.details.extended.iter().flatten().count(), 4);
        assert!(parse(&page, at)
            .unwrap()
            .details
            .extended
            .iter()
            .all(Option::is_none));
        let enriched=page.replace("Ясно. Температура воздуха −4°","Слабый снег закончится ночью, около 2:40, Температура воздуха -8°, ощущается как −13°. Скорость ветра 3 м/с, южный. Давление 762 мм рт. ст.. Влажность 68%. Восход 09:07, Закат 16:28");
        let extra = parse(
            &(enriched + "<p>21:00: -8°, снег, Ощущается как -13°. Вероятность осадков 90%</p><p>22:00: -6°, пасмурно, Ощущается как -9°.</p><p>пятница, 00:00: -3°, снег, Ощущается как -4°. Вероятность осадков 70%</p>"),
            at,
        )
        .unwrap();
        assert_eq!(extra.details.feels, Some(-13));
        assert_eq!(extra.details.hours[0], (21, -8, Some(90)));
        assert_eq!(extra.details.hours[1], (22, -6, None));
        assert_eq!(extra.details.hours[2], (0, -3, Some(70)));
        assert_eq!(
            extra.details.hourly_conditions,
            ["снег", "пасмурно", "снег"]
        );
        assert_eq!(extra.details.pressure, Some(762));
        assert_eq!(extra.details.direction.as_deref(), Some("Ю"));
        assert_eq!(compass("Северо-западный"), Some("СЗ"));
        assert_eq!(compass("Давление"), None);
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
