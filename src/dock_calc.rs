//! Bounded arithmetic and conversion only. Search text never goes to a shell.
#[path = "dock_rates.rs"]
mod rates;
use std::sync::OnceLock;
struct Expr<'a>(&'a [u8]);
impl Expr<'_> {
    fn eat(&mut self, c: u8) -> bool {
        self.0 = self.0.trim_ascii_start();
        if let Some(tail) = self.0.strip_prefix(&[c]) {
            self.0 = tail;
            true
        } else {
            false
        }
    }
    fn expr(&mut self, precedence: u8) -> Option<f64> {
        let mut x = if self.eat(b'(') {
            let x = self.expr(0)?;
            if !self.eat(b')') {
                return None;
            }
            x
        } else if self.eat(b'-') {
            -self.expr(3)?
        } else if self.eat(b'+') {
            self.expr(3)?
        } else {
            let n = self
                .0
                .iter()
                .take_while(|c| c.is_ascii_digit() || **c == b'.')
                .count();
            let x = std::str::from_utf8(&self.0[..n])
                .ok()?
                .parse::<f64>()
                .ok()?;
            self.0 = &self.0[n..];
            x
        };
        if self.eat(b'%') {
            x /= 100.;
        }
        loop {
            self.0 = self.0.trim_ascii_start();
            let Some(&op) = self.0.first() else { break };
            let p = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                b'^' => 3,
                _ => break,
            };
            if p < precedence {
                break;
            }
            self.0 = &self.0[1..];
            let y = self.expr(if p == 3 { p } else { p + 1 })?;
            x = match op {
                b'+' => x + y,
                b'-' => x - y,
                b'*' => x * y,
                b'/' => x / y,
                _ => x.powf(y),
            };
            if !x.is_finite() {
                return None;
            }
        }
        Some(x)
    }
}
fn calc(q: &str) -> Option<f64> {
    let mut input = Expr(q.as_bytes());
    let x = input.expr(0)?;
    (x.is_finite() && input.0.trim_ascii().is_empty()).then_some(x)
}
fn unit(s: &str) -> Option<(u8, f64, f64)> {
    Some(match s {
        "мм" | "mm" => (0, 0.001, 0.),
        "см" | "cm" => (0, 0.01, 0.),
        "м" | "m" => (0, 1., 0.),
        "км" | "km" => (0, 1000., 0.),
        "mi" | "миль" | "миля" => (0, 1609.344, 0.),
        "ft" | "фут" | "футов" => (0, 0.3048, 0.),
        "in" | "дюйм" | "дюймов" => (0, 0.0254, 0.),
        "г" | "g" => (1, 0.001, 0.),
        "кг" | "kg" => (1, 1., 0.),
        "т" | "t" => (1, 1000., 0.),
        "lb" | "lbs" | "фунт" | "фунтов" => (1, 0.45359237, 0.),
        "c" | "с°" | "°c" | "°с" => (2, 1., 0.),
        "f" | "°f" => (2, 5. / 9., -32. * 5. / 9.),
        "k" => (2, 1., -273.15),
        "с" | "сек" | "s" | "sec" => (3, 1., 0.),
        "мин" | "min" => (3, 60., 0.),
        "ч" | "h" => (3, 3600., 0.),
        "д" | "d" => (3, 86400., 0.),
        "б" | "b" => (4, 1., 0.),
        "кб" | "kb" => (4, 1e3, 0.),
        "мб" | "mb" => (4, 1e6, 0.),
        "гб" | "gb" => (4, 1e9, 0.),
        "тб" | "tb" => (4, 1e12, 0.),
        "киб" | "kib" => (4, 1024., 0.),
        "миб" | "mib" => (4, 1048576., 0.),
        "гиб" | "gib" => (4, 1073741824., 0.),
        "л" | "l" => (5, 1., 0.),
        "мл" | "ml" => (5, 0.001, 0.),
        "м/с" | "m/s" => (6, 1., 0.),
        "км/ч" | "km/h" => (6, 1. / 3.6, 0.),
        _ => return None,
    })
}
fn currency(s: &str) -> Option<String> {
    Some(
        match s {
            "руб" | "р" | "₽" | "рублей" | "рубля" | "рубль" => "RUB",
            "$" | "доллар" | "долларов" | "доллара" => "USD",
            "€" | "евро" => "EUR",
            "юань" | "юаней" => "CNY",
            "тенге" | "₸" => "KZT",
            _ if s.len() == 3 && s.bytes().all(|c| c.is_ascii_alphabetic()) => {
                return Some(s.to_ascii_uppercase())
            }
            _ => return None,
        }
        .into(),
    )
}
pub struct Answer {
    pub value: Option<String>,
    pub suffix: String,
    pub info: String,
}
impl Answer {
    fn new(value: Option<f64>, suffix: &str, info: &str) -> Self {
        let value = value.filter(|v| v.is_finite()).map(|x| {
            let text = if x == 0. {
                "0".into()
            } else if x.abs() < 1e-8 || x.abs() >= 1e14 {
                format!("{x:.8e}")
            } else {
                format!("{x:.10}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            };
            text.replace('.', ",")
        });
        Self {
            value,
            suffix: suffix.into(),
            info: info.into(),
        }
    }
}
#[derive(Default)]
pub struct Tool(rates::Bank);
impl Tool {
    pub fn tick(&mut self) -> bool {
        self.0.tick()
    }
    pub fn eval(&mut self, query: &str) -> Option<Answer> {
        if query.len() > 384 || query.chars().count() > 96 {
            return None;
        }
        let normalized = query
            .trim()
            .to_lowercase()
            .replace('−', "-")
            .replace('×', "*")
            .replace('÷', "/")
            .replace(',', ".");
        let q = normalized.trim_start_matches('=').trim();
        if !q.chars().any(|c| c.is_ascii_digit()) {
            return None;
        }
        if let Some(x) = calc(q) {
            return (normalized.starts_with('=')
                || q.contains(['+', '-', '*', '/', '(', ')', '^', '%']))
            .then(|| Answer::new(Some(x), "", "Калькулятор"));
        }
        static RE: OnceLock<regex::Regex> = OnceLock::new();
        let groups=RE.get_or_init(||regex::Regex::new(r"^([+-]?[0-9]+(?:\.[0-9]+)?)\s*([a-zа-я°₽$€₸/]+)\s+(?:(?:в|in|to|->|→)\s+)?([a-zа-я°₽$€₸/]+)$").unwrap()).captures(q)?;
        let n = groups[1].parse().ok()?;
        let (a, b) = (&groups[2], &groups[3]);
        if let (Some((g, k, d)), Some((g2, k2, d2))) = (unit(a), unit(b)) {
            return (g == g2)
                .then(|| Answer::new(Some((n * k + d - d2) / k2), b, "Конвертер единиц"));
        }
        let from = currency(a)?;
        let to = currency(b)?;
        let (value, info) = self.0.convert(n, &from, &to);
        Some(Answer::new(value, &to, &info))
    }
}
pub fn copy(value: &str, owner: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*},
    };
    let data = crate::layer::wide(value);
    unsafe {
        if owner.is_null() {
            return false;
        }
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h);
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
        GlobalUnlock(h);
        if OpenClipboard(owner) == 0 {
            GlobalFree(h);
            return false;
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(13, h).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(h);
        }
        ok
    }
}
#[test]
fn arithmetic_and_units() {
    let mut t = Tool::default();
    for (q, want) in [
        ("=(2+3)*5", "25"),
        ("2^3^2", "512"),
        ("−2^2", "-4"),
        ("10×2,5%", "0,25"),
        ("1,5 км в м", "1500"),
        ("32 °F в °C", "0"),
        ("1 GiB to MiB", "1024"),
        ("36 км/ч в м/с", "10"),
    ] {
        assert_eq!(t.eval(q).unwrap().value.as_deref(), Some(want), "{q}");
    }
    for q in ["2/0", "1 кг в км", "1 2", "cmd.exe", "16+", "1e5", "1/0+2"] {
        assert!(t.eval(q).is_none(), "{q}")
    }
}
