//! Public daily reference rates, https://www.cbr.ru/development/SXML/.
//! No amount, query or personal data is sent to the server.
use std::{
    collections::BTreeMap,
    ffi::c_void,
    fs,
    ptr::{null, null_mut},
    sync::mpsc::{channel, Receiver},
    time::Instant,
};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}
fn fetch() -> Option<Vec<u8>> {
    unsafe {
        let start = Instant::now();
        let http = Handle::new(WinHttpOpen(
            w!("NeonTokyo/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(http.0, 3000, 3500, 3500, 5000) == 0 {
            return None;
        }
        let host = Handle::new(WinHttpConnect(http.0, w!("www.cbr.ru"), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            w!("/scripts/XML_daily.asp"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ) == 0
            || status != 200
        {
            return None;
        }
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        while data.len() < 256 * 1024 && start.elapsed().as_secs() < 15 {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                return Some(data);
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
        None
    }
}
struct Rates {
    date: String,
    values: BTreeMap<String, f64>,
    cached: bool,
}
impl Rates {
    fn parse(data: &[u8], cached: bool) -> Option<Self> {
        // Only ASCII codes and decimal fields are needed in this Windows-1251 payload.
        let xml = String::from_utf8_lossy(data);
        let date = xml
            .split_once("<ValCurs ")?
            .1
            .split_once("Date=\"")?
            .1
            .split('"')
            .next()?;
        chrono::NaiveDate::parse_from_str(date, "%d.%m.%Y").ok()?;
        if !xml.contains("</ValCurs>") {
            return None;
        }
        let mut values = BTreeMap::new();
        values.insert("RUB".into(), 1.);
        for entry in xml.split("<Valute ").skip(1) {
            let item = entry.split_once("</Valute>")?.0;
            let field = |tag: &str| {
                item.split_once(&format!("<{tag}>"))?
                    .1
                    .split_once(&format!("</{tag}>"))
                    .map(|p| p.0.trim())
            };
            let code = field("CharCode")?;
            let n = field("Nominal")?.parse::<u32>().ok()?;
            let val = field("Value")?.replace(',', ".").parse::<f64>().ok()? / n as f64;
            if !val.is_finite()
                || val <= 0.
                || code.len() != 3
                || !code.bytes().all(|c| c.is_ascii_uppercase())
                || values.insert(code.to_owned(), val).is_some()
            {
                return None;
            }
        }
        (values.len() > 1).then(|| Self {
            date: date.into(),
            values,
            cached,
        })
    }
}
#[derive(Default)]
pub(super) struct Bank {
    data: Option<Rates>,
    pending: Option<Receiver<Option<Rates>>>,
    last: Option<Instant>,
}
impl Bank {
    pub fn tick(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(Some(rates)) => {
                self.data = Some(rates);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Ok(None) => {
                self.pending = None;
                if let Some(data) = &mut self.data {
                    data.cached = true;
                }
            }
            Err(_) => self.pending = None,
        }
        true
    }
    pub fn convert(&mut self, n: f64, from: &str, to: &str) -> (Option<f64>, String) {
        let retry = if self.data.as_ref().is_some_and(|d| !d.cached) {
            3600
        } else {
            120
        };
        if self.pending.is_none() && self.last.is_none_or(|t| t.elapsed().as_secs() >= retry) {
            self.last = Some(Instant::now());
            let (tx, rx) = channel();
            self.pending = Some(rx);
            std::thread::spawn(move || {
                let dir = crate::config::folder();
                let file = dir.join("cbr-daily.xml");
                if fs::metadata(&file).is_ok_and(|m| m.len() <= 256 * 1024) {
                    if let Some(old) = fs::read(&file).ok().and_then(|b| Rates::parse(&b, true)) {
                        let _ = tx.send(Some(old));
                    }
                }
                if let Some(bytes) = fetch() {
                    if let Some(new) = Rates::parse(&bytes, false) {
                        let temp = dir.join(format!(
                            "rates-{}-{:?}.tmp",
                            std::process::id(),
                            std::thread::current().id()
                        ));
                        let _ = fs::create_dir_all(&dir);
                        if fs::write(&temp, &bytes)
                            .and_then(|_| fs::rename(&temp, &file))
                            .is_err()
                        {
                            let _ = fs::remove_file(temp);
                        }
                        let _ = tx.send(Some(new));
                        return;
                    }
                }
                let _ = tx.send(None);
            });
        }
        let Some(data) = &self.data else {
            return (
                None,
                if self.pending.is_some() {
                    "Получаю курсы ЦБ РФ…"
                } else {
                    "Курсы ЦБ РФ недоступны"
                }
                .into(),
            );
        };
        let result = data
            .values
            .get(from)
            .zip(data.values.get(to))
            .map(|(a, b)| n * a / b);
        if result.is_none() {
            return (None, "Валюта вне списка ЦБ РФ".into());
        }
        (
            result,
            format!(
                "ЦБ РФ  ·  {}{}",
                data.date,
                if data.cached { "  ·  кэш" } else { "" }
            ),
        )
    }
}
#[test]
#[ignore = "reads the public daily exchange-rate XML without writing the cache"]
fn live_rates_read_only() {
    let xml = fetch().expect("CBR unavailable");
    let r = Rates::parse(&xml, false).expect("CBR format");
    assert!(
        r.values.contains_key("USD")
            && r.values.contains_key("EUR")
            && r.values.contains_key("CNY")
    );
    println!("CBR: {} currencies, date {}", r.values.len(), r.date);
}
#[test]
fn nominal_and_cache() {
    let xml=br#"<ValCurs Date="24.01.2025"><Valute ID="a"><CharCode>JPY</CharCode><Nominal>100</Nominal><Value>65,4</Value></Valute></ValCurs>"#;
    let mut bank = Bank {
        data: Rates::parse(xml, true),
        last: Some(Instant::now()),
        pending: None,
    };
    let (value, info) = bank.convert(100., "JPY", "RUB");
    assert_eq!(value, Some(65.4));
    assert!(info.contains("24.01.2025") && info.contains("кэш"));
    assert!(Rates::parse(&xml[..80], true).is_none());
}
