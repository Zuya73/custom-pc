use crate::{Rect, Settings};
use std::fs;
use std::path::PathBuf;

pub fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("NeonTokyoRust")
}
impl Settings {
    pub fn load(area: Rect, work_for: impl Fn(Rect) -> Rect) -> Self {
        let Ok(bytes) = fs::read(folder().join("settings.json")) else {
            return Self::new(area);
        };
        Self::decode(&bytes, area, work_for).unwrap_or_else(|| Self::new(area))
    }
    pub fn save(&self) -> std::io::Result<()> {
        if self.active_scene.is_some() {
            let mut s = self.clone();
            s.restore_scene();
            return s.write_file("settings");
        }
        self.write_file("settings")
    }
    pub fn save_profile(&self, slot: usize) -> std::io::Result<()> {
        self.write_file(&format!("profile-{slot}"))
    }
    pub fn profile(slot: usize, area: Rect, work_for: impl Fn(Rect) -> Rect) -> Option<Self> {
        Self::decode(
            &fs::read(folder().join(format!("profile-{slot}.json"))).ok()?,
            area,
            work_for,
        )
    }
    fn write_file(&self, name: &str) -> std::io::Result<()> {
        let path = folder();
        fs::create_dir_all(&path)?;
        fs::write(
            path.join(format!("{name}.tmp")),
            serde_json::to_vec_pretty(self)?,
        )?;
        fs::rename(
            path.join(format!("{name}.tmp")),
            path.join(format!("{name}.json")),
        )
    }
}
