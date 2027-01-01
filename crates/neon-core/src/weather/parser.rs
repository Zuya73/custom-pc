use super::{location, Day, Details, Forecast, Period, MONTHS};
use chrono::{Datelike, Duration, NaiveDateTime, Timelike};
use regex::Regex;
fn num(s: &str) -> Option<i32> {
    s.replace('−', "-")
        .parse()
        .ok()
        .filter(|n| (-75..=65).contains(n))
}
fn compass(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "северный" | "с" => "С",
        "северо-восточный" | "св" => "СВ",
        "восточный" | "в" => "В",
        "юго-восточный" | "юв" => "ЮВ",
        "южный" | "ю" => "Ю",
        "юго-западный" | "юз" => "ЮЗ",
        "западный" | "з" => "З",
        "северо-западный" | "сз" => "СЗ",
        _ => return None,
    })
}
fn wind_now(current: &str, html: &str) -> Option<(String, Option<String>)> {
    let pattern = Regex::new(
        r"(?i)\b(?:скорость ветра|ветер)\s*(\d{1,2}(?:[.,]\d{1,2})?)\s*(?:м\x{2060}?/\x{2060}?с|метров в секунду)\b(?:,?\s+([а-яё-]{1,30}))?",
    ).ok()?;
    let fields = pattern.captures(current).or_else(|| {
        // Restrict the fallback to the current conditions sentence. The
        // same page contains wind speeds for later hours and other days.
        let paragraph = Regex::new(
            r"(?i)<p\b[^>]*>\s*сейчас в\s+[^<]{1,200}?ощущается как\s*[+−\-]?\d+°[.,]\s*(ветер\s+[^<]{1,65}?),\s*влажность",
        ).ok()?.captures(html)?;
        pattern.captures(paragraph.get(1)?.as_str())
    })?;
    Some((
        fields[1].to_owned(),
        fields
            .get(2)
            .and_then(|s| compass(s.as_str()))
            .map(str::to_owned),
    ))
}
pub(super) fn parse(page: &str, at: NaiveDateTime) -> Option<Forecast> {
    let clean = Regex::new(r"(?is)<script\b[^>]*>.*?</script>|<style\b[^>]*>.*?</style>")
        .ok()?
        .replace_all(page, "");
    let html = clean
        .replace("&nbsp;", " ")
        .replace('\u{a0}', " ")
        .replace("&minus;", "−");
    let fact = Regex::new(
        r"(?i),\s*погода сейчас:\s*([^.<,]{1,65}?)(?:[.,]|\s+закончится)[^<]{0,400}?температура воздуха\s*([−+\-]?\d+)°",
    ).ok()?.captures(&html)?;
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
    let (wind, direction) = match wind_now(current, &html) {
        Some((speed, dir)) => (Some(speed), dir),
        None => (None, None),
    };
    let mut details = Details {
        feels: field(r"(?i)ощущается как\s*([+−\-]?\d+)°").and_then(num),
        wind,
        direction,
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
    let parts = Regex::new(
        r"(?i)(?:утром(?: температура воздуха)?|днём|вечером|ночью)\s*([+\-−]?\d+)°[^<]*?ощущается как ([^,<]*),\s*([^<]{1,90}?), скорость ветра",
    ).ok()?;
    let read_day = |i: usize, d: &mut Day| -> Option<Vec<Period>> {
        let mut periods = Vec::with_capacity(4);
        let date = at.checked_add_signed(Duration::days(i as i64))?;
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
    let hourly = Regex::new(
        r"(?i)<p[^>]*>\s*(?:[а-яё]{2,12},\s*)?(\d{2}):00:\s*([+\-−]?\d+)°,\s*([^<]{1,80}?), Ощущается как[^<]*?(?:Вероятность осадков (\d{1,3})%|</p>)",
    ).ok()?;
    for cap in hourly.captures_iter(&html) {
        let hour = num(&cap[1])?;
        if hour < last {
            day += 1
        }
        if day > 1 {
            break;
        }
        last = hour;
        let degrees = num(&cap[2])?;
        if details.hours.len() < 24
            && (0..24).contains(&hour)
            && (day > 0 || hour >= at.hour() as i32)
            && !details.hours.iter().any(|(h, _, _)| *h == hour as u8)
        {
            let chance = cap
                .get(4)
                .and_then(|s| s.as_str().parse().ok())
                .filter(|v| *v <= 100);
            details.hours.push((hour as u8, degrees, chance));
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_wind_uses_only_present_conditions() {
        let later = "<p>Вечером ветер 9 м/с, СЗ, влажность 70%</p>";
        assert_eq!(wind_now("", later), None);
        let now = "<p>Сейчас в Ульяновске пасмурно, ощущается как −22°. Ветер 1,7 м/с, ЮВ, влажность 100%</p>";
        assert_eq!(wind_now("", now), Some(("1,7".into(), Some("ЮВ".into()))));
        for unit in ["м/с", "м\u{2060}/\u{2060}с", "Метров в секунду"] {
            let current = format!("Скорость ветра 0,85 {unit}, северный.");
            assert_eq!(
                wind_now(&current, now),
                Some(("0,85".into(), Some("С".into())))
            );
        }
    }
    #[test]
    fn no_partial_forecast() {
        assert!(parse("bad data", NaiveDateTime::default()).is_none());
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
        let enriched = page.replace(
            "Ясно. Температура воздуха −4°",
            concat!(
                "Слабый снег закончится ночью, около 2:40, Температура воздуха -8°, ощущается как −13°. ",
                "Скорость ветра 3 м/с, южный. Давление 762 мм рт. ст.. Влажность 68%. Восход 09:07, Закат 16:28"
            ),
        );
        let extra = parse(
            &(enriched
                + concat!(
                    "<p>21:00: -8°, снег, Ощущается как -13°. Вероятность осадков 90%</p>",
                    "<p>22:00: -6°, пасмурно, Ощущается как -9°.</p>",
                    "<p>пятница, 00:00: -3°, снег, Ощущается как -4°. Вероятность осадков 70%</p>"
                )),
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
