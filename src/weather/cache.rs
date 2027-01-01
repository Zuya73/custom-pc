//! Replace the last valid forecast atomically in the application data directory.
use super::{now, Forecast};
use std::{fs, io::Read, path::Path};

// Loading runs on the UI thread when the selected town changes. Real
// forecasts are a few KiB; never allocate based on a corrupted file size.
const MAX_CACHE: u64 = 128 * 1024;

pub(super) fn read(dir: &Path, choice: &str) -> Option<Forecast> {
    let mut bytes = Vec::new();
    fs::File::open(dir.join("weather.json"))
        .ok()?
        .take(MAX_CACHE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_CACHE {
        return None;
    }
    Forecast::from_cache_bytes(&bytes, choice, now())
}
pub(super) fn store(forecast: &Forecast, dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("weather-{}.tmp", std::process::id()));
    let target = dir.join("weather.json");
    let bytes = serde_json::to_vec(forecast)?;
    let result = fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, target));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    #[test]
    fn cache_replace_expiry_and_corruption() {
        let dir = std::env::temp_dir().join(format!(
            "neon-test-{}-{}",
            std::process::id(),
            now().and_utc().timestamp_micros()
        ));
        fs::create_dir(&dir).unwrap();
        let day = serde_json::json!({"low":-5,"high":0,"rain":false,"snow":true,"storm":false});
        let mut f: Forecast = serde_json::from_value(serde_json::json!({
            "city":"Тест","slug":"test","at":now(),"temp":-1,
            "condition":"Снег","night":false,"days":[day,day,day]
        }))
        .unwrap();
        store(&f, &dir).unwrap();
        assert_eq!(read(&dir, "").unwrap().temp, -1);
        assert!(read(&dir, "Москва").is_none());
        f.temp = 0;
        store(&f, &dir).unwrap();
        let loaded = read(&dir, "").unwrap();
        assert_eq!(loaded.temp, 0);
        assert!(loaded.from_cache);
        let mut oversized = serde_json::to_vec(&f).unwrap();
        oversized.resize(MAX_CACHE as usize + 1, b' ');
        fs::write(dir.join("weather.json"), oversized).unwrap();
        assert!(read(&dir, "").is_none());
        assert!(!loaded.valid_at(f.at - Duration::seconds(1)));
        assert!(!loaded.valid_at(f.at + Duration::hours(6)));
        f.at -= Duration::days(1);
        store(&f, &dir).unwrap();
        assert!(read(&dir, "").is_none());
        let path = dir.join("weather.json");
        fs::write(&path, b"{").unwrap();
        assert!(read(&dir, "").is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
