//! Parse CBR daily XML and convert amounts without accessing the network or disk.
use std::collections::BTreeMap;

pub struct Rates {
    date: String,
    values: BTreeMap<String, f64>,
    pub cached: bool,
}
impl Rates {
    pub fn parse(data: &[u8], cached: bool) -> Option<Self> {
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
    pub fn date(&self) -> &str {
        &self.date
    }
    pub fn currency_count(&self) -> usize {
        self.values.len()
    }
    pub fn convert(&self, n: f64, from: &str, to: &str) -> Option<f64> {
        self.values
            .get(from)
            .zip(self.values.get(to))
            .map(|(a, b)| n * a / b)
    }
}
#[test]
fn conversions_respect_nominal_and_reject_partial_documents() {
    let xml=br#"<ValCurs Date="24.01.2025"><Valute ID="a"><CharCode>JPY</CharCode><Nominal>100</Nominal><Value>65,4</Value></Valute></ValCurs>"#;

    let rates = Rates::parse(xml, false).unwrap();
    assert_eq!(rates.convert(100., "JPY", "RUB"), Some(65.4));
    assert_eq!(rates.convert(10., "USD", "JPY"), None);
    assert!(Rates::parse(&xml[..80], true).is_none());
}
