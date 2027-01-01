//! Standalone photo wallpapers. Only local pictures are accepted by the
//! catalogue. Previews and the desktop use the same renderer and style.
mod catalog;
mod effects;
mod host;
mod runtime;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tiny_skia::Pixmap;
pub(crate) fn import(path: &std::path::Path) -> Result<(Vec<Scene>, usize), String> {
    let dest = catalog::import(path)?;
    let list = gallery(Some(&dest))?;
    let index = list
        .iter()
        .position(|s| s.path == dest)
        .ok_or("Не удалось открыть добавленное фото. Обновите библиотеку")?;
    Ok((list, index))
}
#[cfg(test)]
pub(crate) fn sample() -> Scene {
    Scene {
        path: PathBuf::new(),
        title: "Пример".into(),
        preview: None,
        active: true,
        controls: Style::default().controls(),
    }
}
pub(crate) use runtime::{disable, paused, playback, running, start};

pub(crate) struct Scene {
    pub title: String,
    pub preview: Option<Pixmap>,
    pub controls: Vec<Control>,
    pub active: bool,
    path: PathBuf,
}
impl Scene {
    pub(crate) fn same_photo(&self, other: &Self) -> bool {
        self.path == other.path
    }

    #[cfg(test)]
    pub(crate) fn named(mut self, title: String) -> Self {
        self.path = PathBuf::from(format!("{title}.jpg"));
        self.title = title;
        self
    }
}
pub(crate) struct Control {
    pub label: String,
    pub value: Value,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Switch(bool),
    Number {
        current: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    Color([u8; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Style {
    speed: u8,
    rain: u8,
    glow: u8,
    reflections: u8,
    brightness: u8,
    color: [u8; 3],
    auto_pause: bool,
    #[serde(default)]
    span: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            speed: 90,
            rain: 48,
            glow: 46,
            reflections: 45,
            brightness: 100,
            color: [230, 77, 202],
            auto_pause: true,
            span: false,
        }
    }
}
impl Style {
    fn controls(self) -> Vec<Control> {
        let number = |label: &str, v: u8, min: u8, max: u8| Control {
            label: label.into(),
            value: Value::Number {
                current: v.into(),
                min: min.into(),
                max: max.into(),
                step: 1.,
            },
        };
        vec![
            number("Скорость, %", self.speed, 25, 200),
            number("Дождь", self.rain, 0, 100),
            number("Свечение", self.glow, 0, 100),
            number("Рябь на воде", self.reflections, 0, 100),
            number("Яркость, %", self.brightness, 30, 130),
            Control {
                label: "Цвет подсветки".into(),
                value: Value::Color(self.color),
            },
            Control {
                label: "Пауза под развёрнутым окном".into(),
                value: Value::Switch(self.auto_pause),
            },
            Control {
                label: "Растянуть на все экраны".into(),
                value: Value::Switch(self.span),
            },
        ]
    }
    fn read(v: &[Value]) -> Option<Self> {
        use Value::*;
        let [Number { current: a, .. }, Number { current: b, .. }, Number { current: c, .. }, Number { current: d, .. }, Number { current: e, .. }, Color(color), Switch(auto_pause), Switch(span)] =
            v
        else {
            return None;
        };
        if [a, b, c, d, e].iter().any(|n| !n.is_finite()) {
            return None;
        }
        Some(
            Self {
                speed: *a as u8,
                rain: *b as u8,
                glow: *c as u8,
                reflections: *d as u8,
                brightness: *e as u8,
                color: *color,
                auto_pause: *auto_pause,
                span: *span,
            }
            .bounded(),
        )
    }
    fn bounded(mut self) -> Self {
        self.speed = self.speed.clamp(25, 200);
        self.rain = self.rain.min(100);
        self.glow = self.glow.min(100);
        self.reflections = self.reflections.min(100);
        self.brightness = self.brightness.clamp(30, 130);
        self
    }
    fn animated(self) -> bool {
        self.glow != 0 || self.rain != 0 || self.reflections != 0
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Profile {
    file: String,
    style: Style,
    enabled: bool,
    paused: bool,
}
impl Profile {
    fn path(&self) -> Option<PathBuf> {
        let name = std::path::Path::new(&self.file);
        if name.file_name()? != name.as_os_str() || self.file.contains([':', '/', '\\']) {
            return None;
        }
        Some(crate::config::folder().join("Wallpapers").join(name))
    }
    fn load() -> Self {
        let file = crate::config::folder().join("wallpaper.json");
        let mut p: Self = std::fs::metadata(&file)
            .ok()
            .filter(|m| m.len() <= 16384)
            .and_then(|_| std::fs::read(file).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        p.style = p.style.bounded();
        p
    }
    fn save(&self) -> std::io::Result<()> {
        let dir = crate::config::folder();
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("wallpaper.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, dir.join("wallpaper.json"))
    }
}
pub(crate) fn current() -> Option<PathBuf> {
    if running() {
        Profile::load().path()
    } else {
        None
    }
}
pub(crate) fn library() -> Result<Vec<Scene>, String> {
    gallery(None)
}
fn gallery(imported: Option<&std::path::Path>) -> Result<Vec<Scene>, String> {
    let profile = Profile::load();
    let path = profile.path();
    let mut list = catalog::library(path.as_deref(), imported)?;
    for scene in &mut list {
        let saved = Some(&scene.path) == path.as_ref();
        scene.active = saved && profile.enabled && running();
        scene.controls = if saved {
            profile.style
        } else {
            Style::default()
        }
        .controls();
    }
    Ok(list)
}
pub(crate) fn apply(scene: &Scene, values: &[Value]) -> Result<(), String> {
    let style = Style::read(values).ok_or("Проверьте параметры обоев")?;
    let file = scene
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Некорректное имя файла")?
        .to_owned();
    runtime::apply(Profile {
        file,
        style,
        enabled: true,
        paused: false,
    })
}

pub(crate) fn animated(values: &[Value]) -> bool {
    Style::read(values).is_some_and(Style::animated)
}

pub(crate) struct Preview {
    renderer: effects::Effects,
    time: f32,
}
impl Preview {
    pub(crate) fn new(source: &Pixmap) -> Option<Self> {
        Some(Self {
            renderer: effects::Effects::new(source, 512, 288)?,
            time: 0.,
        })
    }
    pub(crate) fn frame(&mut self, values: &[Value], dt: f32) -> Option<Pixmap> {
        let style = Style::read(values)?;
        self.time += dt * f32::from(style.speed) / 100.;
        Some(self.renderer.frame(&style, self.time).clone())
    }
}
