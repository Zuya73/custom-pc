//! Profiles are saved by explicit command. Windows provides a stable
//! identifier per endpoint/session and an instance ID for the live controls.
use super::*;
type Preset = std::collections::BTreeMap<String, u8>;
pub(super) fn capture(rows: &[Row]) -> Preset {
    let mut preset = Preset::new();
    for row in rows {
        if let Some(key) = &row.identity {
            if rows
                .iter()
                .filter(|r| r.identity.as_ref() == Some(key))
                .count()
                == 1
            {
                preset.insert(key.clone(), row.level);
            }
        }
    }
    preset
}
pub(super) fn path(slot: usize) -> std::path::PathBuf {
    crate::config::folder().join(format!("volume-{}.json", slot.min(2)))
}
fn save(slot: usize, data: &Preset) -> std::io::Result<()> {
    let path = path(slot);
    let temp = path.with_extension("tmp");
    std::fs::create_dir_all(crate::config::folder())?;
    std::fs::write(&temp, serde_json::to_vec(data)?)?;
    std::fs::rename(temp, path)
}
fn restore(rows: &[Row], preset: &Preset, sender: &Sender<Request>) -> usize {
    let current = capture(rows);
    let mut applied = 0;
    for row in rows {
        let Some(key) = row.identity.as_ref() else {
            continue;
        };
        if !current.contains_key(key) {
            continue;
        }
        let Some(&v) = preset.get(key).filter(|n| **n <= 100) else {
            continue;
        };
        if sender
            .send(Request {
                id: row.id.clone(),
                change: Change::Set(v),
            })
            .is_ok()
        {
            applied += 1
        }
    }
    applied
}
impl Mixer {
    pub(crate) fn profile_click(&mut self, x: i32, y: i32) -> bool {
        let top = self.height() - 143;
        if (top..top + 36).contains(&y) {
            for i in 0..3 {
                let l = 18 + 109 * i;
                if (l..l + 101).contains(&x) {
                    self.slot = i as usize;
                    self.message = None;
                    return true;
                }
            }
        }
        if !(top + 44..top + 80).contains(&y) {
            return false;
        }
        let note = match x {
            18..=172 => {
                let levels = capture(&self.rows);
                if levels.is_empty() {
                    "Нет уникальных сеансов".to_owned()
                } else if save(self.slot, &levels).is_ok() {
                    format!("Сохранено уровней: {}", levels.len())
                } else {
                    "Не удалось сохранить".to_owned()
                }
            }
            183..=337 => {
                let data: Preset = std::fs::read(path(self.slot))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default();
                if data.is_empty() {
                    "Профиль пока пуст".to_owned()
                } else {
                    let n = restore(&self.rows, &data, &self.send);
                    format!("Найдено сеансов: {n} из {}", data.len())
                }
            }
            _ => return false,
        };
        self.message = Some((note, Instant::now()));
        true
    }
}
#[test]
fn profiles_never_match_another_device_or_ambiguous_instances() {
    let row = |id: &str, key: &str| Row {
        id: id.to_owned(),
        name: "music".into(),
        identity: Some(key.into()),
        active: true,
        level: 67,
        muted: true,
    };
    let base = capture(&[row("1", "device-a")]);
    let (tx, rx) = channel();
    assert_eq!(restore(&[row("1", "device-b")], &base, &tx), 0);
    assert_eq!(
        restore(&[row("1", "device-a"), row("2", "device-a")], &base, &tx),
        0
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(restore(&[row("3", "device-a")], &base, &tx), 1);
    let r = rx.recv().unwrap();
    assert_eq!(r.id, "3");
    assert!(matches!(r.change, Change::Set(67)));
}
