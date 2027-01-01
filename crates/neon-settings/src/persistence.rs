use crate::{Rect, Settings};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

pub fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("NeonTokyoRust")
}
// Hold the source separately from the editable model. Replacing the whole
// model with a profile, scene or undo snapshot must not grant write access.
pub struct SettingsFile {
    path: PathBuf,
    original: Option<Vec<u8>>,
    repaired: bool,
}

const LIMIT: u64 = 4 * 1024 * 1024;
fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(Some(bytes))
}

impl SettingsFile {
    pub fn open(area: Rect, work_for: impl Fn(Rect) -> Rect) -> io::Result<(Self, Settings)> {
        Self::open_at(folder().join("settings.json"), area, work_for)
    }

    fn open_at(
        path: PathBuf,
        area: Rect,
        work_for: impl Fn(Rect) -> Rect,
    ) -> io::Result<(Self, Settings)> {
        let original = read(&path)?;
        let (settings, repaired) = match &original {
            None => (Settings::new(area), false),
            Some(bytes) => {
                Settings::decode_with_repair(bytes, area, work_for).ok_or(ErrorKind::InvalidData)?
            }
        };
        Ok((
            Self {
                path,
                original,
                repaired,
            },
            settings,
        ))
    }

    pub fn save(&mut self, settings: &Settings) -> io::Result<()> {
        let bytes = if settings.active_scene.is_some() {
            let mut s = settings.clone();
            s.restore_scene();
            serde_json::to_vec_pretty(&s)?
        } else {
            serde_json::to_vec_pretty(settings)?
        };
        // A failed read, external replacement or deletion is not a request
        // to reset the user's settings. Keep the last successful revision.
        if read(&self.path)? != self.original {
            return Err(ErrorKind::AlreadyExists.into());
        }
        if self.original.as_ref() != Some(&bytes) {
            // Only keep the most recent damaged layout. A preview or failed
            // load never writes a backup and cannot overwrite the original.
            if self.repaired {
                let raw = self.original.as_deref().ok_or(ErrorKind::InvalidData)?;
                write(&self.path.with_extension("before-repair.json"), raw)?;
            }
            write(&self.path, &bytes)?;
            self.original = Some(bytes);
            self.repaired = false;
        }
        Ok(())
    }
}

impl Settings {
    // Read-only previews can use defaults without acquiring a writable file.
    pub fn load(area: Rect, work_for: impl Fn(Rect) -> Rect) -> Self {
        SettingsFile::open(area, work_for)
            .map(|(_, settings)| settings)
            .unwrap_or_else(|_| Self::new(area))
    }
    pub fn save_profile(&self, slot: usize) -> io::Result<()> {
        write(
            &folder().join(format!("profile-{slot}.json")),
            &serde_json::to_vec_pretty(self)?,
        )
    }
    pub fn profile(slot: usize, area: Rect, work_for: impl Fn(Rect) -> Rect) -> Option<Self> {
        Self::decode(
            &read(&folder().join(format!("profile-{slot}.json"))).ok()??,
            area,
            work_for,
        )
    }
}

fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    fs::create_dir_all(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = path.with_extension(format!("{}-{stamp}.tmp", std::process::id()));
    let mut f = File::create_new(&tmp)?;
    let written = f.write_all(bytes);
    drop(f);
    let result = written.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn with_file(test: impl FnOnce(&Path)) {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("neon-settings-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        test(&path);
        if path.is_file() {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    fn open(path: &Path) -> io::Result<(SettingsFile, Settings)> {
        let a = Rect::new(0, 0, 1920, 1080);
        SettingsFile::open_at(path.into(), a, |_| a)
    }

    #[test]
    fn only_a_missing_file_starts_with_writable_defaults() {
        with_file(|path| {
            let (mut file, mut settings) = open(path).unwrap();
            assert!(!path.exists());
            settings.accent = 4;
            file.save(&settings).unwrap();
            assert_eq!(open(path).unwrap().1.accent, 4);
            settings.accent = 8;
            file.save(&settings).unwrap();
            assert_eq!(open(path).unwrap().1.accent, 8);
            fs::remove_file(path).unwrap();
            fs::create_dir(path).unwrap();
            assert!(open(path).is_err());
            assert!(file.save(&settings).is_err());
            fs::remove_dir(path).unwrap();
        });
    }

    #[test]
    fn repaired_dimensions_keep_the_city_and_a_copy_before_stock_save() {
        with_file(|path| {
            let backup = path.with_extension("before-repair.json");
            let (_, mut cfg) = open(path).unwrap();
            cfg.weather_city = "Казань".into();
            cfg.panels[0].w = 0;
            let original = serde_json::to_vec(&cfg).unwrap();
            fs::write(path, &original).unwrap();
            let (mut file, mut recovered) = open(path).unwrap();
            assert!(!backup.exists());
            recovered.panel_mode = crate::PanelMode::Stock;
            file.save(&recovered).unwrap();
            assert_eq!(fs::read(&backup).unwrap(), original);
            let (_, saved) = open(path).unwrap();
            assert_eq!(saved.weather_city, "Казань");
            assert!(saved.panels[0].w > 0);
            recovered.weather_city.clear();
            file.save(&recovered).unwrap();
            assert_eq!(fs::read(&backup).unwrap(), original);
            fs::remove_file(backup).unwrap();
        });
    }

    #[test]
    fn unreadable_and_changed_files_are_not_overwritten() {
        with_file(|path| {
            let (mut file, settings) = open(path).unwrap();
            for bytes in [b"".as_slice(), b"{", b"{}", b"null", b"\xff"] {
                fs::write(path, bytes).unwrap();
                assert!(matches!(open(path), Err(e) if e.kind() == ErrorKind::InvalidData));
                assert!(file.save(&settings).is_err());
                assert_eq!(fs::read(path).unwrap(), bytes);
            }
            fs::remove_file(path).unwrap();
            file.save(&settings).unwrap();
            let (mut newer, mut cfg) = open(path).unwrap();
            cfg.accent = 7;
            newer.save(&cfg).unwrap();
            assert!(file.save(&settings).is_err());
            assert_eq!(open(path).unwrap().1.accent, 7);
            fs::remove_file(path).unwrap();
            assert!(newer.save(&cfg).is_err());
            assert!(!path.exists());
        });
    }

    #[test]
    fn oversized_settings_cannot_replace_a_readable_file() {
        with_file(|path| {
            let (mut file, mut cfg) = open(path).unwrap();
            file.save(&cfg).unwrap();
            let original = fs::read(path).unwrap();
            cfg.font_file = "x".repeat(LIMIT as usize);
            assert!(file.save(&cfg).is_err());
            assert_eq!(fs::read(path).unwrap(), original);
            File::create(path).unwrap().set_len(LIMIT + 1).unwrap();
            assert!(matches!(open(path), Err(e) if e.kind() == ErrorKind::InvalidData));
        });
    }

    #[test]
    fn saving_during_a_scene_preserves_the_base_and_explicit_edits() {
        with_file(|path| {
            let (mut file, mut settings) = open(path).unwrap();
            let accent = settings.accent;
            settings.bind_scene("Game.exe".into());
            assert!(crate::SceneScheduler::default().tick(
                &mut settings,
                std::time::Instant::now(),
                || Some("Game.exe".into())
            ));
            assert_ne!(settings.accent, accent);
            settings.fps = 144;
            file.save(&settings).unwrap();
            let saved = open(path).unwrap().1;
            assert_eq!(saved.accent, accent);
            assert_eq!(saved.fps, 144);
            assert!(settings.active_scene.is_some());
        });
    }
}
