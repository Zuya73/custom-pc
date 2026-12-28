use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("NeonTokyoRust")
}

#[derive(Copy, Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn fit(self, a: Self) -> Self {
        Self {
            x: self.x.clamp(a.x, (a.right() - self.w).max(a.x)),
            y: self.y.clamp(a.y, (a.bottom() - self.h).max(a.y)),
            ..self
        }
    }
}
pub const SCALES: [i32; 15] = [
    65, 75, 80, 85, 90, 95, 100, 105, 110, 115, 120, 125, 130, 140, 150,
];
#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    pub panels: [Rect; 3],
    pub locked: [bool; 3],
    pub scale: i32,
    pub dock: bool,
    pub islands: bool,
    pub logo: bool,
    pub start: bool,
    pub overflow: bool,
    pub audio: bool,
    pub media_only: bool,
}
impl Settings {
    pub fn new(area: Rect) -> Self {
        let mut s = Settings {
            panels: [Rect::default(); 3],
            locked: [false; 3],
            scale: 100,
            dock: true,
            islands: true,
            logo: true,
            start: true,
            overflow: true,
            audio: true,
            media_only: false,
        };
        s.resize(100, area, true);
        s
    }
    pub fn load(area: Rect) -> Self {
        let Ok(bytes) = fs::read(folder().join("settings.json")) else {
            return Self::new(area);
        };
        let Ok(mut s) = serde_json::from_slice::<Self>(&bytes) else {
            return Self::new(area);
        };
        if !SCALES.contains(&s.scale)
            || s.panels.iter().any(|r| {
                r.x.unsigned_abs() > 100_000
                    || r.y.unsigned_abs() > 100_000
                    || r.w < 1
                    || r.w > 2000
                    || r.h < 1
                    || r.h > 2000
            })
        {
            return Self::new(area);
        }
        s.resize(s.scale, area, false);
        s
    }
    pub fn save(&self) -> std::io::Result<()> {
        let path = folder();
        fs::create_dir_all(&path)?;
        fs::write(path.join("settings.tmp"), serde_json::to_vec_pretty(self)?)?;
        fs::rename(path.join("settings.tmp"), path.join("settings.json"))
    }
    pub fn resize(&mut self, scale: i32, area: Rect, align: bool) {
        let first = self.panels[0];
        let step = first.h - (self.scale * 3 + 50) / 100;
        let together = align
            || self
                .panels
                .iter()
                .enumerate()
                .all(|(i, r)| r.x == first.x && r.y == first.y + i as i32 * step);
        self.scale = scale;
        let w = (412 * scale + 50) / 100;
        let h = (154 * scale + 50) / 100;
        let step = h - (scale * 3 + 50) / 100;
        let mut x = first.x;
        let mut y = first.y;
        if align || first.right() >= area.right() - 2 {
            x = area.right() - w
        }
        if align {
            y = area.y
        }
        y = y.min(area.bottom() - h - 2 * step).max(area.y);
        for (i, r) in self.panels.iter_mut().enumerate() {
            let (left, top) = if together {
                (x, y + i as i32 * step)
            } else {
                (
                    if r.right() >= area.right() - 2 {
                        area.right() - w
                    } else {
                        r.x
                    },
                    if r.bottom() >= area.bottom() - 2 {
                        area.bottom() - h
                    } else {
                        r.y
                    },
                )
            };
            *r = Rect::new(left, top, w, h).fit(area);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resizing() {
        let a = Rect::new(0, 0, 2560, 1392);
        let mut s = Settings::new(a);
        for p in SCALES {
            s.resize(p, a, false);
            for (i, r) in s.panels.iter().enumerate() {
                assert_eq!(r.right(), a.right());
                assert_eq!(r.w, s.panels[0].w);
                assert_eq!(r.y, i as i32 * (r.h - (3 * p + 50) / 100));
            }
        }
    }
    #[test]
    fn separate() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(a);
        s.panels[1].x = 77;
        s.resize(115, a, false);
        assert_eq!(s.panels[1].x, 77);
    }
}
