//! Alternate physical-key lookup only. No keyboard changes or translated paths.
const US: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,.";
const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю";

pub fn alternate(query: &str) -> Option<String> {
    let cyrillic = query.chars().any(|c| ('а'..='я').contains(&c) || c == 'ё');
    let latin = query.chars().any(|c| c.is_ascii_lowercase());
    // Mixed-language names, numeric queries and symbols are kept literal.
    if latin == cyrillic {
        return None;
    }
    let (from, to) = if latin { (US, RU) } else { (RU, US) };
    Some(
        query
            .chars()
            .map(|c| {
                let c = if latin {
                    match c {
                        '{' => '[',
                        '}' => ']',
                        ':' => ';',
                        '"' => '\'',
                        '<' => ',',
                        '>' => '.',
                        '~' => '`',
                        _ => c,
                    }
                } else {
                    c
                };
                from.chars()
                    .zip(to.chars())
                    .find_map(|(a, b)| (c == a).then_some(b))
                    .unwrap_or(c)
            })
            .collect(),
    )
}
pub fn rank(name: &str, query: &str) -> Option<u8> {
    if name == query {
        Some(0)
    } else if name.starts_with(query) {
        Some(1)
    } else if name.split_whitespace().any(|w| w.starts_with(query)) {
        Some(2)
    } else if query.split_whitespace().all(|w| name.contains(w)) {
        Some(3)
    } else {
        None
    }
}
pub fn score(name: &str, query: &str, other: Option<&str>) -> Option<u8> {
    rank(name, query).or_else(|| rank(name, other?).map(|priority| priority + 4))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_directions_and_punctuation() {
        for (en, ru) in [
            ("telegram", "еудупкфь"),
            ("zyltrc gjujlf", "яндекс погода"),
            ("ghbdtn 2", "привет 2"),
            (",hfepth", "браузер"),
        ] {
            assert_eq!(alternate(en).as_deref(), Some(ru));
            assert_eq!(alternate(ru).as_deref(), Some(en));
        }
        assert_eq!(alternate(US).as_deref(), Some(RU));
        assert_eq!(alternate(RU).as_deref(), Some(US));
    }
    #[test]
    fn literal_first_and_no_duplicate() {
        assert_eq!(score("telegram desktop", "еуду", Some("tele")), Some(5));
        assert_eq!(score("еуду telegram", "еуду", Some("tele")), Some(1));
        assert_eq!(score("яндекс погода", "gju zyl", Some("пог янд")), Some(7));
        for q in ["", "2 * 2", "...", "telegram русский"] {
            assert_eq!(alternate(q), None);
        }
    }
    #[test]
    fn search_order() {
        assert_eq!(rank("telegram", "telegram"), Some(0));
        assert_eq!(rank("telegram desktop", "tele"), Some(1));
        assert_eq!(rank("яндекс погода", "пог"), Some(2));
        assert_eq!(rank("visual studio code", "code vis"), Some(3));
        assert_eq!(rank("telegram", "studio"), None);
    }
}
