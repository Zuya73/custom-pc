use crate::{model::*, Rect, CARD_IDS, SCALES};
use neon_core::desktop::{RETIRED_CARDS, THEMES};
impl Settings {
    pub(crate) fn decode(
        bytes: &[u8],
        area: Rect,
        work_for: impl Fn(Rect) -> Rect,
    ) -> Option<Self> {
        Self::decode_with_repair(bytes, area, work_for).map(|(settings, _)| settings)
    }

    pub(crate) fn decode_with_repair(
        bytes: &[u8],
        area: Rect,
        work_for: impl Fn(Rect) -> Rect,
    ) -> Option<(Self, bool)> {
        let mut repaired = false;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let mut value = serde_json::from_slice::<serde_json::Value>(bytes).ok()?;
        // Bounds are derived from scale. A bad or missing dimension must not
        // discard the position, the other cards, or unrelated preferences.
        for field in ["panels", "extra_pos"] {
            if let Some(items) = value
                .get_mut(field)
                .and_then(serde_json::Value::as_array_mut)
            {
                for rect in items
                    .iter_mut()
                    .filter_map(serde_json::Value::as_object_mut)
                {
                    for key in ["w", "h"] {
                        if !rect
                            .get(key)
                            .and_then(serde_json::Value::as_i64)
                            .is_some_and(|n| (1..=2000).contains(&n))
                        {
                            repaired = true;
                            rect.insert(key.into(), 0.into());
                        }
                    }
                }
            }
        }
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
            || s.panels
                .iter()
                .any(|r| r.x.unsigned_abs() > 100_000 || r.y.unsigned_abs() > 100_000)
        {
            return None;
        }
        s.normalize(area, work_for);
        Some((s, repaired))
    }
    pub fn retire_cards(&mut self) {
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
    pub fn normalize(&mut self, area: Rect, work_for: impl Fn(Rect) -> Rect) {
        self.retire_cards();
        self.weather_city = neon_core::weather::city_input(&self.weather_city).unwrap_or_default();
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
            if p.is_some_and(|r| r.x.unsigned_abs() > 100_000 || r.y.unsigned_abs() > 100_000) {
                *p = None;
            }
        }
        for i in 0..self.panels.len() + self.extra_pos.len() {
            if let Some(mut r) = self.card_rect(i) {
                if !(1..=2000).contains(&r.w) || !(1..=2000).contains(&r.h) {
                    (r.w, r.h) = self.card_size(i);
                    self.put_card(i, r);
                }
            }
        }
        if self.accent as usize >= THEMES.len() {
            self.accent = 0
        }
        if self.spectrum_style > 4 {
            self.spectrum_style = 0
        }
        self.resize(self.scale, area, false, work_for);
    }
}
