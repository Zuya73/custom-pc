use serde::{Deserialize, Serialize};
#[path = "cards_layout.rs"]
mod cards_layout;
fn base_colors() -> [[u8; 3]; 3] {
    [[149, 173, 255], [179, 142, 255], [255, 87, 187]]
}
fn base_surface() -> [u8; 3] {
    [25, 15, 37]
}
fn base_text() -> [u8; 3] {
    [255; 3]
}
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
// IDs are persisted in settings, profiles, themes and layouts. Keep removed
// slots vacant so old files cannot silently remap one card to another.
pub(crate) const CARD_IDS: [usize; 15] = [0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 16, 17];
const RETIRED_CARDS: [usize; 3] = [12, 14, 18];
pub const SCALES: [i32; 15] = [
    65, 75, 80, 85, 90, 95, 100, 105, 110, 115, 120, 125, 130, 140, 150,
];
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelMode {
    #[default]
    Custom,
    Stock,
    Classic,
}
const fn default_start_columns() -> u8 {
    6
}
const fn default_halo() -> u8 {
    50
}
const fn default_eq() -> [u8; 3] {
    [100; 3]
}
const fn default_eq_y() -> u8 {
    80
}
const fn default_eq_span() -> u8 {
    90
}
const fn default_widget_zoom() -> [u8; 19] {
    [100; 19]
}
const fn default_widget_line() -> [u8; 19] {
    [14; 19]
}
const fn enabled() -> bool {
    true
}
const fn sixty() -> u32 {
    60
}
const fn full() -> u8 {
    100
}
const fn decay() -> u16 {
    128
}

const fn default_color() -> [u8; 3] {
    [179, 142, 255]
}
const fn default_radius() -> u8 {
    17
}
const fn thresholds() -> [i32; 3] {
    [90, 85, 70]
}
const fn default_grid() -> i32 {
    12
}
#[path = "scenes.rs"]
pub(crate) mod scenes;
pub use scenes::{auto_scene, SCENES};
const fn default_width() -> i32 {
    44
}
const fn default_height() -> i32 {
    48
}
const fn default_margin() -> i32 {
    6
}
const fn default_widget_alpha() -> [u8; 19] {
    [100; 19]
}
const fn default_sound_volume() -> u8 {
    30
}
pub const FRAME_RATES: [u32; 6] = [30, 60, 90, 120, 144, 165];
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameOptions {
    pub hud: bool,
    pub economy: bool,
}
impl Settings {
    pub fn game_defaults(&self) -> GameOptions {
        GameOptions {
            hud: self.game_hud,
            economy: self.game_mode,
        }
    }
    pub fn game_for(&self, path: &str) -> Option<GameOptions> {
        self.game_profiles.get(&game_key(path)).copied()
    }
    pub fn set_game(&mut self, path: &str, options: Option<GameOptions>) -> bool {
        let key = game_key(path);
        if !key.ends_with(".exe") || !std::path::Path::new(&key).is_absolute() {
            return false;
        }
        match options {
            Some(value) => {
                self.game_profiles.insert(key, value);
                true
            }
            None => self.game_profiles.remove(&key).is_some(),
        }
    }
}
fn game_key(path: &str) -> String {
    path.trim_matches('"').replace('/', "\\").to_lowercase()
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Settings {
    #[serde(default = "enabled")]
    pub dock_second: bool,
    #[serde(default = "enabled")]
    pub dock_launch: bool,
    #[serde(default = "enabled")]
    pub dock_counts: bool,
    #[serde(default)]
    pub start_history: bool,
    #[serde(default = "enabled")]
    pub dock_favorites: bool,
    #[serde(default)]
    pub eq_position: u8,
    #[serde(default)]
    pub eq_dashboard: bool,
    #[serde(default)]
    pub protected: Option<Rect>,
    #[serde(default = "default_eq_y")]
    pub eq_y: u8,
    #[serde(default = "default_eq_span")]
    pub eq_span: u8,
    #[serde(default)]
    pub auto_wall: bool,
    #[serde(default)]
    pub auto_game: bool,
    #[serde(default)]
    pub audio_games: bool,
    #[serde(default)]
    pub clear_desktop: bool,
    #[serde(default)]
    pub icon_zoom: bool,
    #[serde(default)]
    pub folder_peek: bool,
    #[serde(default)]
    pub game_servers: [String; 2],
    #[serde(default)]
    pub gradient: Vec<[u8; 3]>,
    #[serde(default)]
    pub widget_accent: [Option<[u8; 3]>; 19],
    #[serde(default)]
    pub widget_radius: [Option<u8>; 19],
    #[serde(default = "default_widget_zoom")]
    pub widget_zoom: [u8; 19],
    #[serde(default = "default_widget_line")]
    pub widget_line: [u8; 19],
    #[serde(default)]
    pub widget_blur: [u8; 19],
    #[serde(default)]
    pub font_file: String,

    #[serde(default = "enabled")]
    pub dock_dividers: bool,
    #[serde(default = "enabled")]
    pub dock_wheel: bool,
    #[serde(default = "enabled")]
    pub dock_progress: bool,
    #[serde(default)]
    pub dock_quiet: bool,
    #[serde(default)]
    pub dock_icons: u8,
    #[serde(default = "default_start_columns")]
    pub start_columns: u8,
    #[serde(default)]
    pub clock_style: u8,
    #[serde(default)]
    pub magnetic: bool,
    #[serde(default = "enabled")]
    pub wallpaper_preview: bool,
    #[serde(default)]
    pub window_zones: u8,
    #[serde(default)]
    pub usb_osd: bool,
    #[serde(default)]
    pub caret_osd: bool,
    #[serde(default = "enabled")]
    pub neon_menus: bool,
    #[serde(default)]
    pub sound_style: u8,
    #[serde(default = "full")]
    pub motion_speed: u8,
    #[serde(default)]
    pub motion_curve: u8,
    #[serde(default = "default_halo")]
    pub halo: u8,
    #[serde(default)]
    pub ambient_edges: bool,
    #[serde(default)]
    pub spectrum_auto: bool,
    #[serde(default)]
    pub slot_gap: u8,
    #[serde(default = "default_eq")]
    pub eq_gain: [u8; 3],
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default = "enabled")]
    pub dock_zoom: bool,
    #[serde(default)]
    pub dock_temps: bool,
    #[serde(default = "enabled")]
    pub dock_badges: bool,
    #[serde(default)]
    pub dock_set: u8,
    #[serde(default = "full")]
    pub start_scale: u8,
    #[serde(default)]
    pub start_side: u8,
    #[serde(default)]
    pub widget_scale: [u8; 19],
    #[serde(default)]
    pub column: [bool; 19],
    #[serde(default)]
    pub widget_details: bool,
    #[serde(default)]
    pub gauge: bool,
    #[serde(default)]
    pub metric_order: u8,
    #[serde(default)]
    pub widget_interval: [u8; 19],
    #[serde(default = "enabled")]
    pub pause_covered: bool,
    #[serde(default)]
    pub adaptive_contrast: bool,
    #[serde(default = "base_colors")]
    pub theme_colors: [[u8; 3]; 3],
    #[serde(default)]
    pub theme_override: bool,
    #[serde(default)]
    pub theme_target: u8,
    #[serde(default = "base_surface")]
    pub theme_surface: [u8; 3],
    #[serde(default = "base_text")]
    pub theme_text: [u8; 3],
    #[serde(default)]
    pub theme_shadow: u8,
    #[serde(default = "enabled")]
    pub theme_edge: bool,
    #[serde(default)]
    pub theme_flow: bool,
    #[serde(default)]
    pub spectrum_count: u16,
    #[serde(default)]
    pub spectrum_width: u8,
    #[serde(default)]
    pub spectrum_gap: u8,
    #[serde(default)]
    pub spectrum_color: bool,
    #[serde(default = "default_color")]
    pub spectrum_rgb: [u8; 3],
    #[serde(default)]
    pub clock_12h: bool,
    #[serde(default)]
    pub short_date: bool,
    #[serde(default)]
    pub relative_days: bool,
    #[serde(default)]
    pub game_profiles: std::collections::BTreeMap<String, GameOptions>,
    #[serde(default = "enabled")]
    pub dock_effects: bool,
    #[serde(default = "enabled")]
    pub focus_border: bool,
    #[serde(default)]
    pub sound_fx: bool,
    #[serde(default = "default_sound_volume")]
    pub sound_volume: u8,
    #[serde(default = "enabled")]
    pub file_shelf: bool,
    #[serde(default = "enabled")]
    pub music_pulse: bool,
    #[serde(default = "enabled")]
    pub sync_refresh: bool,
    #[serde(default)]
    pub explorer_style: bool,

    #[serde(default)]
    pub game_hud: bool,
    #[serde(default)]
    pub bass_cards: bool,
    #[serde(default)]
    pub stacks: [u8; 19],
    #[serde(default)]
    pub widget_font: [u8; 19],
    #[serde(default)]
    pub widget_glow: [u8; 19],
    #[serde(default = "default_widget_alpha")]
    pub widget_alpha: [u8; 19],
    #[serde(default = "enabled")]
    pub caps_osd: bool,
    #[serde(default = "enabled")]
    pub language_osd: bool,
    #[serde(default)]
    pub desktop_toggle: bool,
    #[serde(default)]
    pub desktop_glow: bool,
    #[serde(default)]
    pub desktop_icons: bool,
    #[serde(default)]
    pub shortcuts: bool,
    #[serde(default)]
    pub clipboard_history: bool,
    #[serde(default = "default_width")]
    pub dock_width: i32,
    #[serde(default = "default_height")]
    pub dock_height: i32,
    #[serde(default = "default_margin")]
    pub dock_margin: i32,
    #[serde(default)]
    pub scene: u8,
    #[serde(default)]
    pub auto_scenes: bool,
    #[serde(default)]
    pub scene_apps: [String; 6],
    #[serde(skip)]
    pub(crate) active_scene: Option<Box<scenes::Restore>>,
    #[serde(default = "enabled")]
    pub volume_osd: bool,
    #[serde(default = "enabled")]
    pub game_mode: bool,
    #[serde(default)]
    pub neon_cursors: bool,
    #[serde(default)]
    pub system_cursors: bool,
    #[serde(default)]
    pub switcher: bool,
    #[serde(default = "enabled")]
    pub live_wallpaper: bool,
    #[serde(default)]
    pub extra: [bool; 15],
    #[serde(default)]
    pub extra_pos: [Option<Rect>; 15],
    #[serde(default)]
    pub grid: bool,
    #[serde(default = "default_grid")]
    pub grid_step: i32,
    #[serde(default)]
    pub snap: bool,
    #[serde(default)]
    pub auto_update: bool,
    #[serde(default = "enabled")]
    pub release_notifications: bool,
    #[serde(default = "enabled")]
    pub acrylic: bool,
    #[serde(default = "default_color")]
    pub custom_color: [u8; 3],
    #[serde(default = "default_radius")]
    pub radius: u8,
    #[serde(default = "full")]
    pub card_opacity: u8,
    #[serde(default = "thresholds")]
    pub temp_limits: [i32; 3],
    #[serde(default = "enabled")]
    pub animations: bool,
    #[serde(default = "enabled")]
    pub notifications: bool,
    #[serde(default = "sixty")]
    pub fps: u32,
    #[serde(default)]
    pub spectrum_style: u8,
    #[serde(default = "full")]
    pub spectrum_height: u8,
    #[serde(default = "full")]
    pub spectrum_opacity: u8,
    #[serde(default = "full")]
    pub sensitivity: u8,
    #[serde(default = "decay")]
    pub spectrum_decay: u16,
    #[serde(default)]
    pub accent: u8,
    #[serde(default = "enabled")]
    pub show_weather: bool,
    #[serde(default)]
    pub weather_city: String,
    #[serde(default)]
    pub hidden: [bool; 4],
    #[serde(default)]
    pub win_key: bool,
    #[serde(default)]
    pub panel_mode: PanelMode,
    pub panels: [Rect; 4],
    pub locked: [bool; 4],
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
    // A covered card or an inactive stack page is still enabled.
    pub(crate) fn weather_on_dock(&self) -> bool {
        self.show_weather && self.hidden[2]
    }

    pub fn new(area: Rect) -> Self {
        let mut s = Settings {
            dock_dividers: true,
            dock_wheel: true,
            dock_progress: true,
            dock_quiet: false,
            dock_icons: 0,
            start_columns: 6,
            clock_style: 0,
            magnetic: false,
            wallpaper_preview: true,
            window_zones: 0,
            usb_osd: false,
            caret_osd: false,
            neon_menus: true,
            sound_style: 0,
            motion_speed: 100,
            motion_curve: 0,
            halo: 50,
            ambient_edges: false,
            spectrum_auto: false,
            slot_gap: 0,
            eq_gain: [100; 3],
            dock_second: true,
            dock_launch: true,
            dock_counts: true,
            start_history: false,
            dock_favorites: true,
            eq_position: 0,
            eq_dashboard: false,
            protected: None,
            eq_y: 80,
            eq_span: 90,
            auto_wall: false,
            auto_game: false,
            audio_games: false,
            clear_desktop: false,
            icon_zoom: false,
            folder_peek: false,
            game_servers: Default::default(),
            gradient: Default::default(),
            widget_accent: Default::default(),
            widget_radius: Default::default(),
            widget_zoom: [100; 19],
            widget_line: [14; 19],
            widget_blur: Default::default(),
            font_file: Default::default(),
            favorites: Vec::new(),
            dock_zoom: true,
            dock_temps: false,
            dock_badges: true,
            dock_set: 0,
            start_scale: 100,
            start_side: 0,
            widget_scale: [0; 19],
            column: [false; 19],
            widget_details: false,
            gauge: false,
            metric_order: 0,
            widget_interval: [0; 19],
            pause_covered: true,
            adaptive_contrast: false,
            theme_colors: base_colors(),
            theme_override: false,
            theme_target: 0,
            theme_surface: base_surface(),
            theme_text: [255; 3],
            theme_shadow: 0,
            theme_edge: true,
            theme_flow: false,
            spectrum_count: 0,
            spectrum_width: 0,
            spectrum_gap: 0,
            spectrum_color: false,
            spectrum_rgb: default_color(),
            clock_12h: false,
            short_date: false,
            relative_days: false,
            dock_effects: true,
            focus_border: true,
            sound_fx: false,
            sound_volume: default_sound_volume(),
            file_shelf: true,
            music_pulse: true,
            sync_refresh: true,
            explorer_style: false,
            game_hud: false,
            game_profiles: Default::default(),
            bass_cards: false,
            stacks: [0; 19],
            widget_font: [0; 19],
            widget_glow: [0; 19],
            widget_alpha: default_widget_alpha(),
            caps_osd: true,
            language_osd: true,
            desktop_toggle: false,
            desktop_glow: false,
            desktop_icons: false,
            shortcuts: false,
            clipboard_history: false,
            dock_width: default_width(),
            dock_height: default_height(),
            dock_margin: default_margin(),
            auto_scenes: false,
            scene: 0,
            scene_apps: Default::default(),
            active_scene: None,
            volume_osd: true,
            game_mode: true,
            neon_cursors: false,
            system_cursors: false,
            switcher: false,
            live_wallpaper: true,
            extra: [false; 15],
            extra_pos: [None; 15],
            grid: false,
            grid_step: default_grid(),
            snap: false,
            auto_update: false,
            release_notifications: true,
            acrylic: true,
            custom_color: default_color(),
            radius: default_radius(),
            card_opacity: full(),
            temp_limits: thresholds(),
            animations: enabled(),
            notifications: true,
            fps: sixty(),
            spectrum_style: 0,
            spectrum_height: full(),
            spectrum_opacity: full(),
            sensitivity: full(),
            spectrum_decay: decay(),
            accent: 0,
            show_weather: enabled(),
            weather_city: String::new(),
            hidden: [false, false, false, true],
            win_key: false,
            panel_mode: PanelMode::Custom,
            panels: [Rect::default(); 4],
            locked: [false; 4],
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
    pub fn load_desktop(area: Rect) -> Self {
        Self::load(area)
    }
    pub fn load(area: Rect) -> Self {
        let Ok(bytes) = fs::read(folder().join("settings.json")) else {
            return Self::new(area);
        };
        Self::decode(&bytes, area).unwrap_or_else(|| Self::new(area))
    }
    fn decode(bytes: &[u8], area: Rect) -> Option<Self> {
        let mut value = serde_json::from_slice::<serde_json::Value>(bytes).ok()?;
        if let Some(p) = value
            .get_mut("panels")
            .and_then(serde_json::Value::as_array_mut)
            .filter(|v| v.len() == 3)
        {
            if let Ok(mut r) = serde_json::from_value::<Rect>(p[2].clone()) {
                r.y = r.y.saturating_add(r.h.saturating_sub((r.h / 51).max(1)));
                p.push(serde_json::json!(r));
            }
        }
        if let Some(l) = value
            .get_mut("locked")
            .and_then(serde_json::Value::as_array_mut)
            .filter(|v| v.len() == 3)
        {
            l.push(false.into())
        }
        for (field, default) in [
            ("extra", serde_json::Value::Bool(false)),
            ("extra_pos", serde_json::Value::Null),
        ] {
            if let Some(items) = value
                .get_mut(field)
                .and_then(serde_json::Value::as_array_mut)
                .filter(|v| v.len() < 15)
            {
                items.resize(15, default);
            }
        }
        let mut s = serde_json::from_value::<Self>(value).ok()?;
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
            return None;
        }
        s.normalize(area);
        Some(s)
    }
    pub(crate) fn retire_cards(&mut self) {
        self.favorites.retain(|key| {
            !key.ends_with("@3")
                && !matches!(
                    key.as_str(),
                    "Card(3)"
                        | "Lock(3)"
                        | "Cover"
                        | "Invoke(BindArtist)"
                        | "New(30)"
                        | "New(31)"
                        | "New(32)"
                        | "New(33)"
                        | "New(100)"
                        | "New(101)"
                        | "New(170)"
                        | "New(171)"
                        | "New(172)"
                        | "New(191)"
                        | "Extra(8)"
                        | "Extra(10)"
                        | "Extra(14)"
                )
        });
        // Keep slot 3 reserved so older layouts retain all other card IDs.
        self.hidden[3] = true;
        self.locked[3] = false;
        for i in std::iter::once(3).chain(RETIRED_CARDS) {
            if i >= 4 {
                self.extra[i - 4] = false;
                self.extra_pos[i - 4] = None;
            }
            self.column[i] = false;
            self.stacks[i] = 0;
            self.widget_scale[i] = 0;
            self.widget_interval[i] = 0;
            self.widget_accent[i] = None;
            self.widget_radius[i] = None;
            self.widget_zoom[i] = default_widget_zoom()[i];
            self.widget_line[i] = default_widget_line()[i];
            self.widget_blur[i] = 0;
            self.widget_font[i] = 0;
            self.widget_glow[i] = 0;
            self.widget_alpha[i] = default_widget_alpha()[i];
        }
    }
    pub(crate) fn normalize(&mut self, area: Rect) {
        self.retire_cards();
        self.weather_city = crate::weather::city_input(&self.weather_city).unwrap_or_default();
        self.protected = self.protected.filter(|r| {
            r.x.unsigned_abs() < 100000
                && r.y.unsigned_abs() < 100000
                && (1..=65535).contains(&r.w)
                && (1..=65535).contains(&r.h)
        });
        self.eq_position = self.eq_position.min(3);
        self.eq_y = self.eq_y.min(100);
        self.eq_span = self.eq_span.clamp(20, 100);
        self.gradient.truncate(256);
        if self.gradient.len() < 2 {
            self.gradient.clear();
        }
        for i in CARD_IDS {
            self.widget_line[i] = self.widget_line[i].min(40);
            self.widget_zoom[i] = self.widget_zoom[i].clamp(80, 100);
            self.widget_blur[i] = self.widget_blur[i].min(100);
            self.widget_radius[i] = self.widget_radius[i].map(|v| v.min(32));
        }
        for server in &mut self.game_servers {
            if server.len() > 256 {
                server.clear();
            }
        }
        if self.font_file.len() > 4096 {
            self.font_file.clear();
        }

        self.dock_icons = self.dock_icons.min(5);
        self.start_columns = self.start_columns.clamp(4, 8);
        self.clock_style = self.clock_style.min(4);
        self.window_zones = self.window_zones.min(3);
        self.sound_style = self.sound_style.min(2);
        self.motion_speed = self.motion_speed.clamp(50, 200);
        self.motion_curve = self.motion_curve.min(2);
        self.halo = self.halo.min(100);
        self.slot_gap = self.slot_gap.min(24);
        for gain in &mut self.eq_gain {
            *gain = (*gain).min(200);
        }
        self.favorites.truncate(64);
        self.dock_set = self.dock_set.min(4);
        self.start_side = self.start_side.min(2);
        self.start_scale = self.start_scale.clamp(80, 120);
        self.metric_order = self.metric_order.min(3);
        self.theme_target = self.theme_target.min(4);
        self.theme_shadow = self.theme_shadow.min(100);
        self.spectrum_count = self.spectrum_count.min(512);
        self.spectrum_width = self.spectrum_width.min(12);
        self.spectrum_gap = self.spectrum_gap.min(20);
        for i in CARD_IDS {
            if self.widget_scale[i] != 0 {
                self.widget_scale[i] = self.widget_scale[i].clamp(65, 150);
            }
            self.widget_interval[i] = self.widget_interval[i].min(60);
        }
        self.sound_volume = self.sound_volume.min(100);
        for i in CARD_IDS {
            self.stacks[i] = self.stacks[i].min(4);
            self.widget_font[i] = self.widget_font[i].min(2);
            self.widget_glow[i] = self.widget_glow[i].min(100);
            self.widget_alpha[i] = self.widget_alpha[i].clamp(40, 100);
        }
        self.scene = self.scene.min(5);
        self.dock_width = self.dock_width.clamp(38, 58);
        self.dock_height = self.dock_height.clamp(40, 48);
        self.dock_margin = self.dock_margin.clamp(0, 28);
        if !FRAME_RATES.contains(&self.fps) {
            self.fps = sixty()
        }
        self.spectrum_height = self.spectrum_height.clamp(30, 100);
        self.spectrum_opacity = self.spectrum_opacity.clamp(20, 100);
        self.sensitivity = self.sensitivity.clamp(50, 200);
        self.spectrum_decay = self.spectrum_decay.clamp(60, 300);
        self.grid_step = self.grid_step.clamp(4, 48);
        self.radius = self.radius.min(32);
        self.card_opacity = self.card_opacity.clamp(40, 100);
        for n in &mut self.temp_limits {
            *n = (*n).clamp(35, 110)
        }
        for p in &mut self.extra_pos {
            if p.is_some_and(|r| {
                r.x.unsigned_abs() > 100_000
                    || r.y.unsigned_abs() > 100_000
                    || !(1..=2000).contains(&r.w)
                    || !(1..=2000).contains(&r.h)
            }) {
                *p = None
            }
        }
        if self.accent as usize >= crate::palette::THEMES.len() {
            self.accent = 0
        }
        if self.spectrum_style > 4 {
            self.spectrum_style = 0
        }
        self.resize(self.scale, area, false);
    }
    // Grid coordinates are monitor-local, including monitors left of the primary.
    // Nearby edges override grid alignment, but only within eight physical pixels.
    pub fn snap_widget(&self, index: usize, mut r: Rect, work: Rect) -> Rect {
        if self.grid {
            let step = self.grid_step.clamp(4, 48);
            let near = |n: i32| (n + step / 2).div_euclid(step) * step;
            r.x = work.x + near(r.x - work.x);
            r.y = work.y + near(r.y - work.y);
        }
        if self.snap {
            let mut dx = 9i32;
            let mut dy = 9i32;
            let nearest = |d: &mut i32, n: i32| {
                if n.abs() < d.abs() {
                    *d = n
                }
            };
            nearest(&mut dx, work.x - r.x);
            nearest(&mut dx, work.right() - r.right());
            nearest(&mut dy, work.y - r.y);
            nearest(&mut dy, work.bottom() - r.bottom());
            let main = self
                .panels
                .iter()
                .enumerate()
                .filter(|(i, _)| !self.hidden[*i])
                .map(|(i, p)| (i, *p));
            let extra = self
                .extra_pos
                .iter()
                .enumerate()
                .filter(|(i, _)| self.extra[*i])
                .filter_map(|(i, p)| p.map(|r| (i + 4, r)));
            let gap = (self.scale * 3 + 50) / 100;
            for (i, p) in main.chain(extra) {
                if i == index
                    || (self.column[i] && self.column.get(index) == Some(&true))
                    || (self.stacks[i] != 0 && self.stacks.get(index) == Some(&self.stacks[i]))
                    || p.x >= work.right()
                    || p.y >= work.bottom()
                    || p.right() <= work.x
                    || p.bottom() <= work.y
                {
                    continue;
                }
                if p.bottom() + 8 >= r.y && r.bottom() + 8 >= p.y {
                    for x in [p.x, p.right() - r.w, p.right(), p.x - r.w] {
                        nearest(&mut dx, x - r.x)
                    }
                }
                if p.right() + 8 >= r.x && r.right() + 8 >= p.x {
                    for y in [p.y, p.bottom() - r.h, p.bottom() - gap, p.y - r.h + gap] {
                        nearest(&mut dy, y - r.y)
                    }
                }
            }
            if dx.abs() <= 8 {
                r.x += dx
            }
            if dy.abs() <= 8 {
                r.y += dy
            }
        }
        self.avoid(index, r.fit(work), work)
    }
    pub fn card_point(&self, i: usize, r: Rect, p: (i32, i32)) -> (i32, i32) {
        let zoom = self.widget_zoom[i].clamp(80, 100) as f32 / 100.;
        let inv =
            |v: i32, n: i32| ((v as f32 - n as f32 * 0.5) / zoom + n as f32 * 0.5).floor() as i32;
        (inv(p.0 - r.x, r.w), inv(p.1 - r.y, r.h))
    }
    pub fn avoid(&self, _i: usize, r: Rect, work: Rect) -> Rect {
        let Some(p) = self.protected else { return r };
        let clear = |v: Rect| {
            v.x >= p.right() || v.y >= p.bottom() || v.right() <= p.x || v.bottom() <= p.y
        };
        if clear(r) {
            return r;
        }
        [
            Rect { x: p.x - r.w, ..r },
            Rect { x: p.right(), ..r },
            Rect { y: p.y - r.h, ..r },
            Rect { y: p.bottom(), ..r },
        ]
        .into_iter()
        .map(|v| v.fit(work))
        .filter(|&v| clear(v))
        .min_by_key(|v| (v.x - r.x).abs() + (v.y - r.y).abs())
        .unwrap_or(r)
    }
    pub fn align_grid(&mut self) {
        let mut layout = self.clone();
        layout.grid = true;
        layout.snap = false;
        let mut placed: Vec<(Rect, Rect)> = Vec::new();
        // Keep locked cards in place. If rounding would cover a neighbour,
        // try one grid step on the same axis before falling back.
        let mut cards: Vec<(usize, Rect)> = self
            .panels
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, _)| !self.hidden[*i])
            .collect();
        cards.extend(
            self.extra_pos
                .iter()
                .enumerate()
                .filter(|(i, _)| self.extra[*i])
                .filter_map(|(i, p)| p.map(|r| (i + 4, r))),
        );
        cards.sort_by_key(|(i, _)| !self.locked.get(*i).copied().unwrap_or(false));
        let overlaps = |a: Rect, b: Rect| {
            a.x + 5 < b.right()
                && b.x + 5 < a.right()
                && a.y + 5 < b.bottom()
                && b.y + 5 < a.bottom()
        };
        for &(i, r) in &cards {
            let mut next = r;
            if !self.locked.get(i).copied().unwrap_or(false) {
                let work = crate::layer::work_for(r);
                let base = layout.snap_widget(i, r, work);
                let step = self.grid_step;
                for (dx, dy) in [(0, 0), (0, step), (0, -step), (step, 0), (-step, 0)] {
                    let t = layout.avoid(
                        i,
                        Rect::new(base.x + dx, base.y + dy, r.w, r.h).fit(work),
                        work,
                    );
                    if !placed
                        .iter()
                        .any(|&(old, new)| overlaps(t, new) && !overlaps(r, old))
                    {
                        next = t;
                        break;
                    }
                }
            }
            if i < 4 {
                self.panels[i] = next
            } else {
                self.extra_pos[i - 4] = Some(next)
            }
            placed.push((r, next));
        }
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
    pub fn profile(slot: usize, area: Rect) -> Option<Self> {
        Self::decode(
            &fs::read(folder().join(format!("profile-{slot}.json"))).ok()?,
            area,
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
    pub fn resize(&mut self, scale: i32, area: Rect, align: bool) {
        let areas = if align || self.panels.iter().all(|r| r.fit(area) == *r) {
            [area; 4]
        } else {
            self.panels.map(|r| {
                if r.fit(area) == r {
                    area
                } else {
                    crate::layer::work_for(r)
                }
            })
        };
        self.resize_in(scale, areas, align);
        self.arrange_cards(area);
    }
    fn resize_in(&mut self, scale: i32, areas: [Rect; 4], align: bool) {
        let area = areas[0];
        let first = self.panels[0];
        let step = first.h - (self.scale * 3 + 50) / 100;
        let paired = self.panels[..3].iter().enumerate().all(|(i, r)| {
            r.x == first.x - (i / 2) as i32 * first.w && r.y == first.y + (i % 2) as i32 * step
        });
        let together = areas[..3].iter().all(|a| *a == area)
            && (paired
                || align
                || self.panels[..3]
                    .iter()
                    .enumerate()
                    .all(|(i, r)| r.x == first.x && r.y == first.y + i as i32 * step));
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
        let rows = if h + 2 * step > area.h && 2 * w <= area.w {
            2
        } else {
            3
        };
        if rows == 2 {
            x = x.max(area.x + w);
        }
        y = y.min(area.bottom() - h - (rows - 1) * step).max(area.y);
        for (i, r) in self.panels.iter_mut().enumerate() {
            let area = areas[i];
            let (left, top) = if together {
                (x - (i as i32 / rows) * w, y + (i as i32 % rows) * step)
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
    fn dock_weather_requires_a_disabled_widget() {
        let mut s = Settings::new(Rect::new(0, 0, 2560, 1392));
        for stack in [0, 1] {
            s.stacks[2] = stack;
            for (panel, hidden, expected) in [
                (true, false, false),
                (true, true, true),
                (false, true, false),
                (false, false, false),
            ] {
                s.show_weather = panel;
                s.hidden[2] = hidden;
                assert_eq!(s.weather_on_dock(), expected);
            }
        }
    }

    #[test]
    fn resizing() {
        let a = Rect::new(0, 0, 2560, 1392);
        let mut s = Settings::new(a);
        for p in SCALES {
            s.resize(p, a, false);
            for (i, r) in s.panels[..3].iter().enumerate() {
                assert_eq!(r.right(), a.right());
                assert_eq!(r.w, s.panels[0].w);
                assert_eq!(r.y, i as i32 * (r.h - (3 * p + 50) / 100));
            }
        }
    }
    #[test]
    fn short_display_uses_two_columns_and_returns_to_one() {
        let a = Rect::new(0, 0, 1366, 660);
        let mut s = Settings::new(a);
        s.resize(150, a, false);
        assert!(s.panels[2].right() <= s.panels[0].x);
        assert_eq!(s.panels[0].y, s.panels[2].y);
        s.resize(100, a, false);
        assert!(s.panels[..3].iter().all(|p| p.right() == a.right()));
        assert!(s.panels[2].bottom() <= a.bottom());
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
#[cfg(test)]
mod desktop_tests {
    use super::*;
    #[test]
    fn version_one_one_keeps_all_twelve_legacy_cards() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut old = serde_json::to_value(Settings::new(a)).unwrap();
        for key in [
            "widget_font",
            "widget_glow",
            "widget_alpha",
            "stacks",
            "focus_border",
            "file_shelf",
            "music_pulse",
            "sync_refresh",
            "game_hud",
            "bass_cards",
            "dock_effects",
            "sound_volume",
        ] {
            old.as_object_mut().unwrap().remove(key);
        }
        old["extra"] = serde_json::to_value([true; 12]).unwrap();
        old["extra_pos"] = serde_json::to_value([Some(Rect::new(75, 93, 412, 154)); 12]).unwrap();
        let s = Settings::decode(&serde_json::to_vec(&old).unwrap(), a).unwrap();
        for (i, &enabled) in s.extra[..12].iter().enumerate() {
            assert_eq!(enabled, CARD_IDS.contains(&(i + 4)));
        }
        assert_eq!(s.extra[12..], [false; 3]);
        assert_eq!(s.extra_pos[11].unwrap().x, 75);
        assert!(s.extra_pos[12].is_none());
        assert_eq!(s.widget_alpha, [100; 19]);
        assert!(
            s.focus_border && s.dock_effects && s.file_shelf && s.music_pulse && s.sync_refresh
        );
        assert!(!s.game_hud && !s.bass_cards);
        assert_eq!(s.sound_volume, 30);
    }
    #[test]
    fn previous_extra_cards_and_switches_migrate() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut value = serde_json::to_value(Settings::new(a)).unwrap();
        value["extra"] = serde_json::json!([true, false, true]);
        value["extra_pos"] = serde_json::json!([null, null, Rect::new(80, 40, 412, 154)]);
        for key in ["game_mode", "volume_osd", "switcher", "neon_cursors"] {
            value.as_object_mut().unwrap().remove(key);
        }
        let s = Settings::decode(&serde_json::to_vec(&value).unwrap(), a).unwrap();
        assert_eq!(&s.extra[..3], &[true, false, true]);
        assert!(!s.extra[3..].contains(&true));
        assert_eq!(s.extra_pos[2].unwrap().x, 80);
        assert!(s.game_mode && s.volume_osd && !s.switcher && !s.neon_cursors);
    }
    #[test]
    fn version_one_migration_preserves_extra_and_clamps_geometry() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut old = serde_json::to_value(Settings::new(area)).unwrap();
        for key in [
            "caps_osd",
            "language_osd",
            "desktop_toggle",
            "desktop_glow",
            "desktop_icons",
            "shortcuts",
            "clipboard_history",
            "dock_width",
            "dock_height",
            "dock_margin",
            "scene",
            "auto_scenes",
            "scene_apps",
        ] {
            old.as_object_mut().unwrap().remove(key);
        }
        old["extra"] = serde_json::json!([false, true, false, true, false, true]);
        old["extra_pos"] =
            serde_json::json!([null, null, null, null, null, Rect::new(203, 112, 412, 154)]);
        let cfg = Settings::decode(&serde_json::to_vec(&old).unwrap(), area).unwrap();
        assert_eq!(cfg.extra_pos[5].unwrap().x, 203);
        assert!(cfg.extra[5] && !cfg.extra[6..].contains(&true));
        assert!(cfg.language_osd && cfg.caps_osd);
        assert!(
            !cfg.desktop_glow
                && !cfg.desktop_toggle
                && !cfg.desktop_icons
                && !cfg.clipboard_history
                && !cfg.shortcuts
                && !cfg.auto_scenes
        );
        assert_eq!(
            (cfg.dock_width, cfg.dock_height, cfg.dock_margin),
            (44, 48, 6)
        );
        old["dock_width"] = 100.into();
        old["dock_height"] = 1.into();
        old["dock_margin"] = (-3).into();
        let cfg = Settings::decode(&serde_json::to_vec(&old).unwrap(), area).unwrap();
        assert_eq!(
            (cfg.dock_width, cfg.dock_height, cfg.dock_margin),
            (58, 40, 0)
        );
    }
    #[test]
    fn snapping_is_opt_in_and_monitor_relative() {
        let a = Rect::new(-1600, 20, 1600, 900);
        let mut s = Settings::new(a);
        let r = Rect::new(-1591, 29, 400, 150);
        assert_eq!(s.snap_widget(0, r, a), r);
        s.grid = true;
        s.grid_step = 12;
        assert_eq!(s.snap_widget(0, r, a), Rect::new(-1588, 32, 400, 150));
        s.grid = false;
        s.snap = true;
        let near = Rect::new(-1594, 26, 400, 150);
        assert_eq!(s.snap_widget(0, near, a), Rect::new(-1600, 20, 400, 150));
        let neighbor = s.panels[1];
        let moved = Rect::new(neighbor.x - 400 + 4, neighbor.y - 2, 400, 150);
        assert_eq!(s.snap_widget(0, moved, a).right(), neighbor.x);
    }
    #[test]
    fn secondary_coordinates_survive_scaling() {
        let a = Rect::new(0, 0, 1920, 1080);
        let b = Rect::new(-1600, 0, 1600, 900);
        let mut s = Settings::new(a);
        s.panels[1] = Rect::new(-412, 32, 412, 154);
        s.resize_in(120, [a, b, a, a], false);
        assert_eq!(s.panels[1].right(), 0);
        assert_eq!(s.panels[1].y, 32);
        assert_eq!(s.panels[2].right(), 1920);
        s.resize(100, a, true);
        assert!(s.panels[..3].iter().all(|r| r.right() == 1920));
    }
    #[test]
    fn migration_preserves_legacy_positions_and_bounds_values() {
        let a = Rect::new(0, 0, 1920, 1080);
        let s = Settings::new(a);
        let mut json = serde_json::to_value(&s).unwrap();
        let obj = json.as_object_mut().unwrap();
        for field in [
            "hidden",
            "spectrum_height",
            "show_weather",
            "weather_city",
            "animations",
        ] {
            obj.remove(field);
        }
        obj.insert("spectrum_style".into(), 200.into());
        obj.insert("spectrum_decay".into(), 0.into());
        let saved = Settings::decode(&serde_json::to_vec(&json).unwrap(), a).unwrap();
        assert_eq!(saved.panels, s.panels);
        assert_eq!(saved.spectrum_style, 0);
        assert_eq!(saved.spectrum_decay, 60);
        assert_eq!(saved.spectrum_height, 100);
        assert!(saved.show_weather && saved.animations);
        assert!(saved.weather_city.is_empty());
        json["weather_city"] = "Нижний Новгород".into();
        let restored = Settings::decode(&serde_json::to_vec(&json).unwrap(), a).unwrap();
        assert_eq!(restored.weather_city, "Нижний Новгород");
    }
}

#[test]
fn separate_game_paths_survive_roundtrip() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    let original = cfg.game_defaults();
    let a = GameOptions {
        hud: true,
        economy: false,
    };
    let b = GameOptions {
        hud: false,
        economy: true,
    };
    assert!(cfg.set_game(r"C:\games\foo\game.exe", Some(a)));
    assert!(cfg.set_game(r"D:\games\foo\game.exe", Some(b)));
    let mut cfg = Settings::decode(&serde_json::to_vec(&cfg).unwrap(), area).unwrap();
    assert_eq!(cfg.game_for("c:/GAMES/FOO/GAME.EXE"), Some(a));
    assert_eq!(cfg.game_for("d:/games/foo/game.exe"), Some(b));
    assert!(cfg.set_game("C:/games/foo/game.exe", None));
    assert_eq!(cfg.game_for("C:/games/foo/game.exe"), None);
    assert_eq!(cfg.game_defaults(), original);
    assert_eq!(cfg.game_profiles.len(), 1);
    assert!(!cfg.set_game("game.exe", Some(a)));
}

#[test]
fn protected_area_and_scaled_hits() {
    let a = Rect::new(-1920, 0, 1920, 1080);
    let mut s = Settings::new(a);
    let mut v = Rect::new(-1550, 100, 412, 154);
    s.protected = Some(Rect::new(-1200, 0, 800, 540));
    v = s.snap_widget(3, v, a);
    assert_eq!(v.right(), -1200);
    assert_eq!(s.card_point(3, v, (v.x + 140, v.y + 84)), (140, 84));
    s.widget_zoom[3] = 80;
    assert_eq!(
        s.card_point(3, v, (v.x + 206 + 40, v.y + 77 + 32)),
        (256, 117)
    );
}

#[test]
fn previously_enabled_fourth_slot_is_retired_without_resetting_the_desktop() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut previous = Settings::new(area);
    previous.hidden = [false, true, false, false];
    previous.panels[0].x = 232;
    previous.locked[3] = true;
    previous.stacks[3] = 2;
    previous.widget_scale[3] = 110;
    previous.favorites = [
        "Card(3)", "Lock(3)", "Extra(3)", "New(102)", "Card(2)", "Zoom@3",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut old = serde_json::to_value(&previous).unwrap();
    old["expand_player"] = true.into();
    old["auto_artist"] = true.into();
    let current = Settings::decode(&serde_json::to_vec(&old).unwrap(), area).unwrap();
    assert_eq!(current.hidden, [false, true, false, true]);
    assert_eq!(current.panels[0], previous.panels[0]);
    assert!(!current.can_drag(3, false) && !current.locked[3]);
    assert_eq!((current.stacks[3], current.widget_scale[3]), (0, 0));
    assert_eq!(current.favorites, ["Extra(3)", "New(102)", "Card(2)"]);
    let exported = serde_json::to_value(&current).unwrap();
    assert!(exported.get("expand_player").is_none() && exported.get("auto_artist").is_none());
}
#[test]
fn old_widget_slots_do_not_shift_or_reappear_after_loading() {
    let area = Rect::new(0, 0, 2560, 1392);
    let mut previous = Settings::new(area);
    previous.extra.fill(true);
    previous.favorites = [
        "Extra(8)",
        "Extra(9)",
        "Extra(10)",
        "Extra(14)",
        "Extra(13)",
    ]
    .map(str::to_owned)
    .to_vec();
    for i in 4..19 {
        previous.extra_pos[i - 4] = Some(Rect::new(50 * i as i32, 200, 412, 154));
        previous.widget_alpha[i] = 60 + i as u8;
    }
    for i in RETIRED_CARDS {
        previous.column[i] = true;
        previous.stacks[i] = 2;
        previous.widget_zoom[i] = 80;
    }
    let current = Settings::decode(&serde_json::to_vec(&previous).unwrap(), area).unwrap();
    assert_eq!(current.favorites, ["Extra(9)", "Extra(13)"]);
    assert_eq!(current.extra.iter().filter(|&&b| b).count(), 12);
    for i in CARD_IDS.into_iter().skip(3) {
        assert!(current.extra[i - 4]);
        assert_eq!(current.extra_pos[i - 4], previous.extra_pos[i - 4]);
        assert_eq!(current.widget_alpha[i], previous.widget_alpha[i]);
    }
    for i in RETIRED_CARDS {
        assert!(!current.can_drag(i, false));
        assert!(!current.extra[i - 4] && !current.column[i]);
        assert!(current.extra_pos[i - 4].is_none());
        assert_eq!(current.stacks[i], 0);
        assert_eq!(current.widget_alpha[i], 100);
        assert_eq!(current.widget_zoom[i], 100);
    }
    let again = Settings::decode(&serde_json::to_vec(&current).unwrap(), area).unwrap();
    assert!(again == current);
}
