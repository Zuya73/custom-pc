use crate::{scenes, PanelMode, Rect};
use serde::{Deserialize, Serialize};
pub(crate) fn base_colors() -> [[u8; 3]; 3] {
    [[149, 173, 255], [179, 142, 255], [255, 87, 187]]
}
pub(crate) fn base_surface() -> [u8; 3] {
    [25, 15, 37]
}
pub(crate) fn base_text() -> [u8; 3] {
    [255; 3]
}
pub(crate) const fn default_start_columns() -> u8 {
    6
}
pub(crate) const fn default_halo() -> u8 {
    50
}
pub(crate) const fn default_eq() -> [u8; 3] {
    [100; 3]
}
pub(crate) const fn default_eq_y() -> u8 {
    80
}
pub(crate) const fn default_eq_span() -> u8 {
    90
}
pub(crate) const fn default_widget_zoom() -> [u8; 19] {
    [100; 19]
}
pub(crate) const fn default_widget_line() -> [u8; 19] {
    [14; 19]
}
pub(crate) const fn enabled() -> bool {
    true
}
pub(crate) const fn sixty() -> u32 {
    60
}
pub(crate) const fn full() -> u8 {
    100
}
pub(crate) const fn decay() -> u16 {
    128
}

pub(crate) const fn default_color() -> [u8; 3] {
    [179, 142, 255]
}
pub(crate) const fn default_radius() -> u8 {
    17
}
pub(crate) const fn thresholds() -> [i32; 3] {
    [90, 85, 70]
}
pub(crate) const fn default_grid() -> i32 {
    12
}
pub(crate) const fn default_width() -> i32 {
    44
}
pub(crate) const fn default_height() -> i32 {
    48
}
pub(crate) const fn default_margin() -> i32 {
    6
}
pub(crate) const fn default_widget_alpha() -> [u8; 19] {
    [100; 19]
}
pub(crate) const fn default_sound_volume() -> u8 {
    30
}
pub const FRAME_RATES: [u32; 6] = [30, 60, 90, 120, 144, 165];
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameOptions {
    pub hud: bool,
    pub economy: bool,
}
impl Settings {
    pub fn retain_scene_from(&mut self, current: &Self) {
        self.active_scene.clone_from(&current.active_scene);
    }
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
        if !key.ends_with(".exe") || !absolute_game_key(&key) {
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
#[cfg(windows)]
fn absolute_game_key(key: &str) -> bool {
    std::path::Path::new(key).is_absolute()
}
// Saved keys follow Windows syntax even when profiles are tested on Linux.
#[cfg(not(windows))]
fn absolute_game_key(key: &str) -> bool {
    if let Some(unc) = key.strip_prefix(r"\\") {
        return unc.split_once('\\').is_some_and(|(host, share)| {
            !host.is_empty() && !share.is_empty() && !share.starts_with('\\')
        });
    }
    matches!(key.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
}
pub(crate) fn game_key(path: &str) -> String {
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
    pub fn weather_on_dock(&self) -> bool {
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
        s.resize(100, area, true, |_| area);
        s
    }
}
