//! Windows adapter: user settings, wall clock, cache and WinHTTP live here.
mod cache;
mod transport;

use chrono::{DateTime, NaiveDateTime};
use neon_core::weather::CityRequest;
#[cfg(test)]
pub use neon_core::weather::Period;
pub use neon_core::weather::{Details, Forecast, DAYS, MONTHS, URL};
pub use transport::Failure;

pub fn now() -> NaiveDateTime {
    DateTime::from(std::time::SystemTime::now()).naive_utc()
}
pub fn local_now(f: &Forecast) -> NaiveDateTime {
    f.local_at(now())
}
pub fn valid(f: &Forecast) -> bool {
    refresh_in_seconds(f, local_now(f)).is_some()
}
// A worker can finish while the UI is suspended. Its queued result must
// not reset the 15-minute refresh timer after a long sleep. Disk cache
// validity remains separate and allows six hours of explicitly offline data.
pub(crate) fn refresh_in_seconds(f: &Forecast, local: NaiveDateTime) -> Option<u64> {
    if f.from_cache || !f.valid_at(local) {
        return None;
    }
    // Measure the interval from the observation, not delivery to the UI.
    let remaining = 900 - (local - f.at).num_seconds();
    (remaining > 0).then_some(remaining as u64)
}
pub fn cached() -> Option<Forecast> {
    for_city(
        &crate::config::Settings::load(crate::layer::area(), crate::layer::work_for).weather_city,
    )
}
pub fn for_city(choice: &str) -> Option<Forecast> {
    cache::read(&crate::config::folder(), choice)
}
pub fn persist(f: &Forecast) {
    let _ = cache::store(f, &crate::config::folder());
}
pub fn update(choice: &str) -> Result<Forecast, Failure> {
    let city = CityRequest::new(choice).ok_or(Failure::City)?;
    let body = transport::get(&city)?;
    city.parse(&body, now()).ok_or(Failure::Format)
}
#[cfg(test)]
pub fn fetch() -> Option<Forecast> {
    update("").ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suspended_response_cannot_restart_a_full_refresh_interval() {
        let day = serde_json::json!({"low":-4,"high":2,"rain":false,"snow":true,"storm":false});
        let mut f: Forecast = serde_json::from_value(serde_json::json!({
            "city":"Казань","at":"2027-01-02T10:00:00","offset":10800,"temp":0,
            "condition":"Снег","night":false,"days":[day,day,day]
        }))
        .unwrap();
        let before = f.at + chrono::Duration::seconds(899);
        assert_eq!(refresh_in_seconds(&f, f.at), Some(900));
        assert_eq!(refresh_in_seconds(&f, before), Some(1));
        assert_eq!(
            refresh_in_seconds(&f, f.at + chrono::Duration::minutes(15)),
            None
        );
        assert!(f.valid_at(f.at + chrono::Duration::hours(2)));
        f.from_cache = true;
        assert_eq!(refresh_in_seconds(&f, before), None);
    }
    #[test]
    #[ignore = "Uses live Yandex Weather data for four locations"]
    fn live_city_forecasts() {
        for (choice, city, offset) in [
            ("", "", 0),
            ("Казань", "Казань", 3),
            ("Владивосток", "Владивосток", 10),
            ("https://yandex.ru/pogoda/ru/almaty?via=test", "Алматы", 5),
        ] {
            let f = update(choice).unwrap_or_else(|e| panic!("{choice}: {e:?}"));
            assert!(valid(&f) && f.details.periods.iter().all(|day| day.len() == 4));
            assert_eq!(f.at.date(), local_now(&f).date());
            if !choice.is_empty() {
                assert_eq!(f.city, city);
                assert_eq!(f.offset_seconds(), offset * 3600);
                assert_eq!(
                    f.url(),
                    format!("{URL}/{}", CityRequest::new(choice).unwrap().slug())
                );
            }
            eprintln!(
                "{} {} UTC{:+} {} wind={:?} {:?}",
                f.city,
                f.at.format("%d.%m %H:%M"),
                f.offset_seconds() / 3600,
                f.url(),
                f.details.wind,
                f.details.direction
            );
        }
    }
}
