//! City selection stays local. Only a fixed HTTPS host and a single validated path segment
//! are used for both WinHTTP and opening a forecast in the browser.
use super::URL;
use chrono::DateTime;
use regex::Regex;

fn safe_slug(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && !s.ends_with('-')
}
pub(super) fn url(slug: &str) -> String {
    if safe_slug(slug) {
        format!("{URL}/{slug}")
    } else {
        URL.into()
    }
}
fn link_slug(s: &str) -> Option<&str> {
    let s = s
        .strip_prefix("https://yandex.ru/pogoda/ru/")
        .or_else(|| s.strip_prefix("https://yandex.ru/pogoda/"))?;
    let slug = s.split(['?', '#']).next()?.trim_end_matches('/');
    (safe_slug(slug) && !matches!(slug, "ru" | "maps" | "details" | "search" | "blog"))
        .then_some(slug)
}
pub fn city_input(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return Some(String::new());
    }
    if input.len() > 1024 || input.chars().any(char::is_control) {
        return None;
    }
    if let Some(slug) = link_slug(input) {
        return Some(url(slug));
    }
    if input.chars().count() > 80
        || !input.chars().any(char::is_alphabetic)
        || !input.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c,'а'..='я'|'А'..='Я'|'ё'|'Ё'|' '|'‑'|'-'|'’'|'\''|'.')
        })
    {
        return None;
    }
    let text = input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('‑', "-");
    safe_slug(&transliterate(&text)).then_some(text)
}
pub(super) fn requested(choice: &str) -> Option<String> {
    let choice = city_input(choice)?;
    if choice.is_empty() {
        return Some(choice);
    }
    Some(
        link_slug(&choice)
            .map(str::to_owned)
            .unwrap_or_else(|| transliterate(&choice)),
    )
}
fn transliterate(text: &str) -> String {
    let lower = text.to_lowercase().replace(' ', "-");
    match lower.as_str() {
        "москва" | "moskva" | "мск" => "moscow",
        "санкт-петербург" | "спб" | "питер" | "sankt-peterburg" => {
            "saint-petersburg"
        }
        "нижний-новгород" => "nizhny-novgorod",
        "екатеринбург" => "yekaterinburg",
        "ростов-на-дону" => "rostov-na-donu",
        "великий-новгород" => "veliky-novgorod",
        "йошкар-ола" => "yoshkar-ola",
        "набережные-челны" => "naberezhnye-chelny",
        "нижний-тагил" => "nizhny-tagil",
        "киев" => "kyiv",
        "лондон" => "london",
        "париж" => "paris",
        "нью-йорк" => "new-york",
        "берлин" => "berlin",
        "токио" => "tokyo",
        "ташкент" => "tashkent",
        _ => {
            let mut slug = String::new();
            for c in lower.chars() {
                slug.push_str(match c {
                    'а' => "a",
                    'б' => "b",
                    'в' => "v",
                    'г' => "g",
                    'д' => "d",
                    'е' | 'ё' => "e",
                    'ж' => "zh",
                    'з' => "z",
                    'и' => "i",
                    'й' => "y",
                    'к' => "k",
                    'л' => "l",
                    'м' => "m",
                    'н' => "n",
                    'о' => "o",
                    'п' => "p",
                    'р' => "r",
                    'с' => "s",
                    'т' => "t",
                    'у' => "u",
                    'ф' => "f",
                    'х' => "kh",
                    'ц' => "ts",
                    'ч' => "ch",
                    'ш' => "sh",
                    'щ' => "shch",
                    'ь' | 'ъ' | '\'' | '’' | '.' => "",
                    'ы' => "y",
                    'э' => "e",
                    'ю' => "yu",
                    'я' => "ya",
                    _ => {
                        slug.push(c);
                        continue;
                    }
                })
            }
            let mut slug = slug.replace("iy-", "y-");
            if slug.ends_with("iy") {
                slug.truncate(slug.len() - 2);
                slug.push('y');
            }
            return slug;
        }
    }
    .into()
}
pub(super) fn name(page: &str) -> Option<String> {
    // The automatic page can describe a district in the current-conditions sentence.
    // The structured locality and the local-time heading identify its parent town.
    for pattern in [
        r#""spatialCoverage"\s*:\s*\{\s*"@type"\s*:\s*"Place"\s*,\s*"name"\s*:\s*"([^"<>\\]{1,100})""#,
        r#"(?i)<time[^>]*>([^<,]{1,100}),[^<]{0,100}текущее локальное время"#,
        r#"(?i)(?:^|>)([^<>,]{1,100}),\s*погода сейчас:"#,
    ] {
        if let Some(m) = Regex::new(pattern).ok()?.captures(page) {
            let text = m[1].trim();
            if !text.is_empty() && !text.chars().any(char::is_control) {
                return Some(text.into());
            }
        }
    }
    None
}
pub(super) fn slug(page: &str) -> Option<String> {
    let loc = page.split_once(r#"\"locality\":{"#)?.1;
    let s = loc
        .get(..loc.len().min(1024))
        .unwrap_or(loc)
        .split('}')
        .next()?
        .split_once(r#"\"slug\":\""#)?
        .1
        .split_once('\\')?
        .0;
    safe_slug(s).then(|| s.to_owned())
}
pub(super) fn offset(page: &str) -> Option<i32> {
    for key in ["localTime", "displayTime"] {
        if let Some(v) = page
            .split_once(&format!(r#"\"{key}\":\""#))
            .and_then(|(_, v)| v.split_once('\\'))
            .and_then(|(v, _)| DateTime::parse_from_rfc3339(v).ok())
        {
            let seconds = v.offset().local_minus_utc();
            if (-12 * 3600..=14 * 3600).contains(&seconds) {
                return Some(seconds);
            }
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_city_prefers_locality_over_district_and_parses_offset() {
        let p = r#"<p>жилой район Центр, погода сейчас: Ясно.</p>
        "spatialCoverage":{"@type":"Place","name":"Ульяновск"}
        \"locality\":{\"id\":195,\"slug\":\"ulyanovsk\"},\"localTime\":\"2026-03-29T00:02:00+04:00\""#;
        assert_eq!(name(p).as_deref(), Some("Ульяновск"));
        assert_eq!(slug(p).as_deref(), Some("ulyanovsk"));
        assert_eq!(offset(p), Some(14400));
        assert_eq!(offset(&p.replace("+04:00", "-03:30")), Some(-12600));
        assert_eq!(offset(&p.replace("+04:00", "+05:45")), Some(20700));
        assert_eq!(offset(&p.replace("+04:00", "+18:00")), None);
        assert!(offset("captcha").is_none());
    }
    #[test]
    fn manual_input_only_uses_yandex_weather() {
        for (v, want) in [
            ("  ", ""),
            ("Санкт-Петербург", "saint-petersburg"),
            ("Ульяновск", "ulyanovsk"),
            ("  Нижний    Новгород ", "nizhny-novgorod"),
            ("Казань", "kazan"),
            (
                "https://yandex.ru/pogoda/ru/kazan/?secret=x#footer",
                "kazan",
            ),
            ("Ростов-на-Дону", "rostov-na-donu"),
        ] {
            assert_eq!(requested(v).as_deref(), Some(want));
        }
        for v in [
            "file:///c:/invalid",
            "https://yandex.ru.evil.invalid/pogoda/ru/kazan",
            "abc/../city",
            "https://yandex.ru/pogoda/ru/../bad",
            "https://yandex.ru/pogoda/ru/a%2Fb",
            "foo\r\ninjected",
            "---",
        ] {
            assert!(city_input(v).is_none());
            assert_eq!(url(v), URL);
        }
    }
}
