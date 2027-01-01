//! A portable visual layout is NOT a copy of settings.json.
//! Only typed numeric and boolean fields listed here can cross the boundary.
use super::{Rect, Settings, SCALES};
use serde::{Deserialize, Serialize};
use std::io::Read;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Design {
    gradient: Vec<[u8; 3]>,
    widget_accent: [Option<[u8; 3]>; 19],
    widget_radius: [Option<u8>; 19],
    widget_zoom: [u8; 19],
    widget_line: [u8; 19],
    widget_blur: [u8; 19],
    eq_position: u8,
    eq_y: u8,
    eq_span: u8,
    eq_dashboard: bool,
    // Accept old exports while never writing or using retired fields.
    #[serde(default, skip_serializing, rename = "island")]
    _legacy_top: bool,
    #[serde(default, skip_serializing, rename = "song_trail")]
    _legacy_trail: bool,
    dock_second: bool,
    dock_counts: bool,
    dock_launch: bool,
}
impl Design {
    pub(super) fn capture(s: &Settings) -> Self {
        Self {
            gradient: s.gradient.clone(),
            widget_accent: s.widget_accent,
            widget_radius: s.widget_radius,
            widget_zoom: s.widget_zoom,
            widget_line: s.widget_line,
            widget_blur: s.widget_blur,
            eq_position: s.eq_position,
            eq_y: s.eq_y,
            eq_span: s.eq_span,
            eq_dashboard: s.eq_dashboard,
            _legacy_top: false,
            _legacy_trail: false,
            dock_second: s.dock_second,
            dock_launch: s.dock_launch,
            dock_counts: s.dock_counts,
        }
    }
    pub(super) fn valid(&self) -> bool {
        matches!(self.gradient.len(), 0 | 2..=256)
            && self.widget_radius.iter().flatten().all(|n| *n <= 32)
            && self.widget_zoom.iter().all(|n| (80..=100).contains(n))
            && self.widget_line.iter().all(|n| *n <= 40)
            && self.widget_blur.iter().all(|n| *n <= 100)
            && self.eq_position <= 3
            && self.eq_y <= 100
            && (20..=100).contains(&self.eq_span)
    }
    pub(super) fn apply(&self, s: &mut Settings) {
        s.gradient.clone_from(&self.gradient);
        s.widget_accent = self.widget_accent;
        s.widget_radius = self.widget_radius;
        s.widget_zoom = self.widget_zoom;
        s.widget_line = self.widget_line;
        s.widget_blur = self.widget_blur;
        s.eq_position = self.eq_position;
        s.eq_y = self.eq_y;
        s.eq_span = self.eq_span;
        s.eq_dashboard = self.eq_dashboard;
        s.dock_second = self.dock_second;
        s.dock_counts = self.dock_counts;
        s.dock_launch = self.dock_launch;
    }
}

macro_rules! layout {
 ($($name:ident:$ty:ty),* $(,)?)=>{
 #[derive(Serialize,Deserialize)]
 #[serde(deny_unknown_fields)]
 pub(super) struct Layout {
    #[serde(default)] design:Option<Box<Design>>,
    #[serde(default,skip_serializing,rename="player_bars")] _legacy_bars:bool,
    #[serde(default,skip_serializing,rename="music_art")] _legacy_art:u8,
    #[serde(default,skip_serializing,rename="cover_blur")] _legacy_blur:bool,
    neon_composition:u8, frame:[i32;2], panels:[[i32;2];4], extras:[Option<[i32;2]>;15],
    $($name:$ty),*
 }
 impl Layout{
    pub(super) fn capture(s:&Settings, area:Rect)->Self{
        let origin=|r:Rect|[r.x-area.x,r.y-area.y];
        Self{neon_composition:1,_legacy_bars:false,_legacy_art:0,_legacy_blur:false,design:Some(Box::new(Design::capture(s))), frame:[area.w,area.h],panels:s.panels.map(origin),extras:s.extra_pos.map(|r|r.map(origin)),$($name:s.$name),*}
    }
    fn copy_fields(&self,s:&mut Settings){$(s.$name=self.$name;)*}
 }
 }
}
layout!(
  accent:u8,custom_color:[u8;3],radius:u8,card_opacity:u8,acrylic:bool,
  theme_colors:[[u8;3];3],theme_override:bool,theme_surface:[u8;3],theme_text:[u8;3],theme_shadow:u8,theme_edge:bool,theme_flow:bool,
  scale:i32,extra:[bool;15],hidden:[bool;4],locked:[bool;4],column:[bool;19],stacks:[u8;19],
  widget_scale:[u8;19],widget_font:[u8;19],widget_glow:[u8;19],widget_alpha:[u8;19],widget_details:bool,
  grid:bool,grid_step:i32,snap:bool,slot_gap:u8,magnetic:bool,
  dock_width:i32,dock_height:i32,dock_margin:i32,dock_zoom:bool,dock_temps:bool,dock_badges:bool,dock_effects:bool,dock_dividers:bool,dock_icons:u8,dock_progress:bool,
  start_columns:u8,start_scale:u8,start_side:u8,show_weather:bool,
  gauge:bool,metric_order:u8,adaptive_contrast:bool,clock_style:u8,clock_12h:bool,short_date:bool,relative_days:bool,
  animations:bool,motion_speed:u8,motion_curve:u8,halo:u8,focus_border:bool,ambient_edges:bool,
  music_pulse:bool,bass_cards:bool,
  spectrum_count:u16,spectrum_width:u8,spectrum_gap:u8,spectrum_color:bool,spectrum_rgb:[u8;3],
  spectrum_style:u8,spectrum_height:u8,spectrum_opacity:u8,sensitivity:u8,spectrum_decay:u16,spectrum_auto:bool,eq_gain:[u8;3],
);
impl Layout {
    pub(super) fn read(input: impl Read) -> Option<Box<Self>> {
        const LIMIT: u64 = 65536;
        let mut bytes = Vec::new();
        input.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        let item: Box<Self> = serde_json::from_slice(&bytes).ok()?;
        (item.neon_composition == 1
            && item.design.as_ref().is_none_or(|d| d.valid())
            && SCALES.contains(&item.scale)
            && item.frame.iter().all(|n| (1..=100_000).contains(n))
            && item
                .panels
                .iter()
                .chain(item.extras.iter().flatten())
                .flatten()
                .all(|x| x.unsigned_abs() <= 100_000))
        .then_some(item)
    }
    pub(super) fn apply(&self, cfg: &Settings, area: Rect) -> Option<Settings> {
        self.apply_with(cfg, area, crate::layer::work_for)
    }

    fn apply_with(
        &self,
        cfg: &Settings,
        area: Rect,
        work_for: impl Fn(Rect) -> Rect,
    ) -> Option<Settings> {
        let mut s = cfg.clone();
        self.copy_fields(&mut s);
        s.gradient.clear();
        if let Some(design) = &self.design {
            design.apply(&mut s);
        }
        s.retire_cards();
        let place = |[x, y]: [i32; 2], i| {
            let (w, h) = s.card_size(i);
            // Secondary coordinates are already relative to the primary origin.
            // Only keep them if a physical monitor still contains the card.
            if x + w <= 0 || y + h <= 0 || x >= self.frame[0] || y >= self.frame[1] {
                let saved = Rect::new(area.x + x, area.y + y, w, h);
                let work = work_for(saved);
                if work != area && saved.fit(work) == saved {
                    return saved;
                }
            }
            let adapt = |v: i32, old: i32, new: i32, size: i32| {
                let p = v as f64 / (old - size).max(1) as f64;
                (p.clamp(0., 1.) * (new - size).max(0) as f64).round() as i32
            };
            Rect::new(
                area.x + adapt(x, self.frame[0], area.w, w),
                area.y + adapt(y, self.frame[1], area.h, h),
                w,
                h,
            )
        };
        let panels = std::array::from_fn(|i| place(self.panels[i], i));
        s.extra_pos = std::array::from_fn(|i| self.extras[i].map(|p| place(p, i + 4)));
        s.panels = panels;
        s.retire_cards();
        let mut checked = s.clone();
        checked.normalize(area, &work_for);
        // Normalization may arrange positions, but should never have to repair
        // untrusted control values. Never store a partially imported layout.
        let mut original = checked.clone();
        self.copy_fields(&mut original);
        original.retire_cards();
        if original != checked {
            return None;
        }
        s.arrange_cards(area, work_for);
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts_keep_secondary_positions_only_while_reachable() {
        let area = Rect::new(0, 0, 2560, 1392);
        let base = Settings::new(area);
        for screen in [
            Rect::new(-1920, -160, 1920, 1032),
            Rect::new(2560, 0, 1920, 1032),
        ] {
            let mut s = base.clone();
            s.panels[1] = Rect::new(screen.x + 82, screen.y + 120, 412, 154);
            s.extra[0] = true;
            s.extra_pos[0] = Some(Rect::new(screen.x + 82, screen.y + 420, 412, 154));
            let layout = Layout::capture(&s, area);
            let restored = layout
                .apply_with(
                    &base,
                    area,
                    |r| if r.fit(screen) == r { screen } else { area },
                )
                .unwrap();
            assert_eq!(restored.panels[1], s.panels[1]);
            assert_eq!(restored.extra_pos[0], s.extra_pos[0]);
            let single = layout.apply_with(&base, area, |_| area).unwrap();
            for r in [single.panels[1], single.extra_pos[0].unwrap()] {
                assert_eq!(r.fit(area), r);
            }
        }
    }

    #[test]
    fn legacy_cards_do_not_reappear_on_layout_import() {
        let area = Rect::new(0, 0, 1920, 1080);
        let s = Settings::new(area);
        let mut doc = serde_json::to_value(Layout::capture(&s, area)).unwrap();
        assert!(doc.get("music_art").is_none());
        assert!(doc["design"].get("island").is_none());
        doc["music_art"] = 2.into();
        doc["cover_blur"] = true.into();
        doc["player_bars"] = true.into();
        doc["design"]["island"] = true.into();
        doc["design"]["song_trail"] = true.into();
        doc["hidden"][3] = false.into();
        doc["widget_alpha"][3] = 65.into();
        for id in [12, 13, 14, 15, 18] {
            doc["extra"][id - 4] = true.into();
            doc["extras"][id - 4] = serde_json::json!([100, 300]);
            doc["widget_alpha"][id] = 75.into();
            doc["design"]["widget_radius"][id] = 13.into();
        }
        let applied = Layout::read(doc.to_string().as_bytes())
            .unwrap()
            .apply(&s, area)
            .unwrap();
        assert!(applied.hidden[3]);
        assert_eq!(applied.widget_alpha[3], s.widget_alpha[3]);
        for id in [12, 14, 18] {
            assert!(!applied.extra[id - 4]);
            assert!(applied.extra_pos[id - 4].is_none());
            assert_eq!(applied.widget_alpha[id], s.widget_alpha[id]);
            assert!(applied.widget_radius[id].is_none());
        }
        for id in [13, 15] {
            assert!(applied.extra[id - 4]);
            assert_eq!(applied.widget_alpha[id], 75);
            assert_eq!(applied.widget_radius[id], Some(13));
        }
    }
    #[test]
    fn layout_only_and_screen_relative() {
        let a = Rect::new(-2560, 0, 2560, 1440);
        let mut s = Settings::new(a);
        s.set_game("C:/private/game.exe", Some(s.game_defaults()));
        s.scene_apps[0] = "private".into();
        s.auto_update = true;
        s.system_cursors = true;
        s.widget_alpha[4] = 67;
        s.start_columns = 7;
        s.eq_gain = [100, 90, 120];
        let layout = Layout::capture(&s, a);
        let mut doc = serde_json::to_value(layout).unwrap();
        let data = doc.to_string();
        for forbidden in [
            "private",
            "auto_update",
            "system_cursors",
            "game_profiles",
            "scene_apps",
            "favorites",
        ] {
            assert!(!data.contains(forbidden));
        }
        let b = Rect::new(0, 0, 1920, 1080);
        let mut target = Settings::new(b);
        target.scene_apps[0] = "my.app".into();
        let applied = Layout::read(data.as_bytes())
            .unwrap()
            .apply(&target, b)
            .unwrap();
        assert_eq!(applied.scene_apps, target.scene_apps);
        assert_eq!(applied.auto_update, target.auto_update);
        assert!(applied.panels.iter().all(|r| r.fit(b) == *r));
        assert_eq!(applied.widget_alpha[4], 67);
        assert_eq!(applied.start_columns, 7);
        assert_eq!(applied.eq_gain, s.eq_gain);
        doc["scene_apps"] = serde_json::json!(["bad.exe"]);
        assert!(Layout::read(doc.to_string().as_bytes()).is_none());
        doc.as_object_mut().unwrap().remove("scene_apps");
        doc["start_columns"] = 0.into();
        assert!(Layout::read(doc.to_string().as_bytes())
            .unwrap()
            .apply(&target, b)
            .is_none());
    }
}
