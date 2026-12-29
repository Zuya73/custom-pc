//! Explicit local associations. Store only the portable visual layout, never full settings.
use crate::{
    config::{self, Rect, Settings},
    music::Track,
    settings_ui::{self, Command},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    sync::mpsc::{channel, Receiver},
    time::{Duration, Instant},
};

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Map {
    last: String,
    layouts: BTreeMap<String, Value>,
}
impl Map {
    fn load() -> Option<Self> {
        let p = config::folder().join("bindings.json");
        if !p.try_exists().ok()? {
            return Some(Self::default());
        }
        if fs::metadata(&p).ok()?.len() > 2_097_152 {
            return None;
        }
        serde_json::from_slice(&fs::read(p).ok()?).ok()
    }
    fn save(&self) -> Option<()> {
        let dir = config::folder();
        let bytes = serde_json::to_vec(self).ok()?;
        if bytes.len() > 2_097_152 {
            return None;
        }
        fs::create_dir_all(&dir).ok()?;
        let p = dir.join("bindings.tmp");
        fs::write(&p, bytes).ok()?;
        fs::rename(p, dir.join("bindings.json")).ok()
    }
    fn target(&self, s: &Settings, game: &str, artist: &str, wall: &str) -> Option<String> {
        [
            (s.auto_game, "game", game),
            (s.auto_artist, "artist", artist),
            (s.auto_wall, "wall", wall),
        ]
        .into_iter()
        .filter(|(on, _, v)| *on && !v.is_empty())
        .map(|(_, k, v)| format!("{k}:{}", v.trim().to_lowercase()))
        .find(|k| self.layouts.contains_key(k))
    }
}
#[derive(Default)]
pub struct Profiles {
    map: Option<Map>,
    active: Option<String>,
    prior: Option<(Settings, Settings)>,
    pending: Option<Receiver<Option<String>>>,
    wall: String,
    next_wall: Option<Instant>,
    due: Option<Instant>,
    action: Option<Receiver<Result<String, String>>>,
    audio: crate::dock::GameAudio,
}
impl Profiles {
    pub fn command(&mut self, cmd: Command, s: &Settings, area: Rect, t: &Track) {
        if self.action.is_some() {
            return;
        }
        let bytes = settings_ui::capture_layout(s, area);
        let artist = t.artist.trim().to_lowercase();
        let active = self.active.clone();
        let (tx, rx) = channel();
        self.action = Some(rx);
        std::thread::spawn(move || {
            let change = || -> Result<String, String> {
                let mut m = Map::load().ok_or("Не удалось прочитать привязки")?;
                let msg = if cmd == Command::Unbind {
                    let key = active.unwrap_or_else(|| m.last.clone());
                    if m.layouts.remove(&key).is_none() {
                        return Err("Нет привязки для удаления".into());
                    }
                    if m.last == key {
                        m.last.clear()
                    }
                    "Привязка удалена"
                } else {
                    let key = match cmd {
                        Command::BindWallpaper => format!(
                            "wall:{}",
                            crate::backdrop::wallpaper_id()
                                .ok_or("Нет активных обоев Wallpaper Engine")?
                        ),
                        Command::BindArtist if !artist.is_empty() => format!("artist:{artist}"),
                        Command::BindGame => {
                            let Some(p) = settings_ui::choose_game() else {
                                return Ok(String::new());
                            };
                            format!("game:{}", p.to_lowercase())
                        }
                        _ => return Err("Сначала включи трек с исполнителем".into()),
                    };
                    m.last.clone_from(&key);
                    m.layouts.insert(
                        key,
                        serde_json::from_slice(&bytes).map_err(|_| "Ошибка сохранения")?,
                    );
                    "Оформление привязано"
                };
                m.save().ok_or("Не удалось записать привязку")?;
                Ok(msg.into())
            };
            let _ = tx.send(change());
        });
    }
    pub fn active(&self) -> bool {
        self.prior.is_some()
    }
    pub fn poll(&mut self) -> Option<String> {
        let result = match self.action.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err("Ошибка привязки".into()),
        };
        self.action = None;
        if result.is_ok() {
            self.map = None;
            self.next_wall = None;
            self.due = None;
        }
        Some(result.unwrap_or_else(|e| e))
    }
    // Preserve user edits made while a temporary profile was active.
    pub fn persistent(&self, s: &Settings) -> Settings {
        let Some((before, applied)) = &self.prior else {
            return s.clone();
        };
        let merge = || -> Option<Settings> {
            let mut current = serde_json::to_value(s).ok()?;
            let old = serde_json::to_value(before).ok()?;
            let set = serde_json::to_value(applied).ok()?;
            for (k, v) in current.as_object_mut()? {
                restore_field(v, &set[k], &old[k]);
            }
            let mut cfg: Settings = serde_json::from_value(current).ok()?;
            cfg.active_scene.clone_from(&s.active_scene);
            Some(cfg)
        };
        merge().unwrap_or_else(|| s.clone())
    }
    pub fn update(&mut self, s: &mut Settings, area: Rect, t: &Track) -> bool {
        let now = Instant::now();
        if self.due.is_some_and(|d| now < d) {
            return false;
        }
        self.due = Some(now + Duration::from_millis(750));
        if !(s.auto_artist || s.auto_wall || s.auto_game || s.audio_games) {
            self.audio.sync(false);
            return self.transition(None, s, area);
        }
        if s.auto_wall {
            if let Some(rx) = &self.pending {
                if let Ok(value) = rx.try_recv() {
                    self.pending = None;
                    self.wall = value.unwrap_or_default()
                }
            } else if self.next_wall.is_none_or(|v| now >= v) {
                let (tx, rx) = channel();
                self.pending = Some(rx);
                self.next_wall = Some(now + Duration::from_secs(12));
                std::thread::spawn(move || {
                    let _ = tx.send(crate::backdrop::wallpaper_id());
                });
            }
        }
        let game = if s.auto_game || s.audio_games {
            config::scenes::foreground_path().unwrap_or_default()
        } else {
            String::new()
        };
        let map = self
            .map
            .get_or_insert_with(|| Map::load().unwrap_or_default());
        self.audio.sync(
            s.audio_games
                && !game.is_empty()
                && (s.game_for(&game).is_some()
                    || map
                        .layouts
                        .contains_key(&format!("game:{}", game.to_lowercase()))),
        );
        let target = map.target(s, &game, if t.playing { &t.artist } else { "" }, &self.wall);
        self.transition(target, s, area)
    }
    fn transition(&mut self, target: Option<String>, s: &mut Settings, area: Rect) -> bool {
        if self.active == target {
            return false;
        }
        let mut base = self.persistent(s);
        base.restore_scene();
        self.active = target;
        self.prior = None;
        let next = self
            .active
            .as_ref()
            .and_then(|k| self.map.as_ref()?.layouts.get(k))
            .and_then(|v| settings_ui::apply_layout(&base, area, &serde_json::to_vec(v).ok()?));
        if let Some(next) = next {
            self.prior = Some((base, next.clone()));
            *s = next;
        } else {
            *s = base
        }
        true
    }
}
fn restore_field(current: &mut Value, set: &Value, before: &Value) {
    if set == before {
        return;
    }
    if *current == *set {
        *current = before.clone();
        return;
    }
    if let (Value::Array(a), Value::Array(b), Value::Array(c)) = (current, set, before) {
        if a.len() == b.len() && a.len() == c.len() {
            for ((x, y), z) in a.iter_mut().zip(b).zip(c) {
                restore_field(x, y, z)
            }
        }
    }
}
pub fn bench(cfg: Settings) -> Result<String, String> {
    let f = crate::draw::Fonts::load().ok_or("Шрифты недоступны")?;
    crate::palette::select(&cfg, None, None);
    let mut times = Vec::new();
    for i in 0..44 {
        let now = Instant::now();
        std::hint::black_box(crate::extras::card_sample(&f, &cfg, i % 4));
        if i >= 4 {
            times.push(now.elapsed().as_secs_f64() * 1000.)
        }
    }
    times.sort_by(f64::total_cmp);
    Ok(format!(
        "Отрисовка карточки · {:.2} мс · p95 {:.2} мс",
        times[19], times[37]
    ))
}
#[test]
fn priority_restore_and_user_change() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut s = Settings::new(area);
    let mut p = Profiles::default();
    let mut m = Map::default();
    s.auto_wall = true;
    s.auto_artist = true;
    s.auto_game = true;
    let mut alt = s.clone();
    alt.radius = 12;
    alt.gradient = vec![[1, 2, 3], [4, 5, 6]];
    for k in ["wall:a", "artist:b", "game:c"] {
        m.layouts.insert(
            k.into(),
            serde_json::from_slice(&settings_ui::capture_layout(&alt, area)).unwrap(),
        );
    }
    let key = m.target(&s, "C", "b", "a");
    assert_eq!(key.as_deref(), Some("game:c"));
    assert_eq!(m.target(&s, "d", "B", "a").as_deref(), Some("artist:b"));
    p.map = Some(m);
    assert!(p.transition(key, &mut s, area));
    assert_eq!(s.gradient, alt.gradient);
    s.radius = 5;
    assert!(p.transition(None, &mut s, area));
    assert_eq!(s.radius, 5);
    assert!(s.gradient.is_empty());
}

#[test]
#[ignore = "measure synthetic card rendering with Windows fonts"]
fn report_card_latency() {
    let mut s = Settings::new(Rect::new(0, 0, 2560, 1392));
    println!("median default: {}", bench(s.clone()).unwrap());
    s.widget_zoom.fill(85);
    s.widget_blur.fill(80);
    s.gradient = vec![[221, 44, 165], [84, 198, 233], [149, 120, 255]];
    println!("median custom: {}", bench(s).unwrap());
}
