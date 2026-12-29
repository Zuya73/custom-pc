use super::*;
use crate::config::Settings;
use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    static BASS:Cell<(Option<Instant>,u8)>=const{Cell::new((None,0))};
}
pub(crate) fn alpha(cfg: &Settings, i: usize) -> u8 {
    let base = (u16::from(cfg.widget_alpha[i].clamp(40, 100)) * 255 + 50) / 100;
    let base = base.max(crate::efficiency::minimum(i) as u16);
    let attenuation = BASS.get().1;
    ((base * (255 - u16::from(attenuation)) + 127) / 255) as u8
}
// Modulate the already-uploaded premultiplied surface, not the glyphs or cover.
pub(crate) fn bass(levels: &crate::audio::Levels, cfg: &Settings) -> bool {
    let (due, last) = BASS.get();
    if !cfg.bass_cards || !crate::ui::animations_enabled() {
        BASS.set((None, 0));
        return last != 0;
    }
    let now = Instant::now();
    if due.is_some_and(|t| t > now) {
        return false;
    }
    let low = levels
        .iter()
        .take(10)
        .copied()
        .fold(0., f32::max)
        .clamp(0., 1.);
    let target = if low > 0.04 {
        ((1. - low) * 28.).round() as u8
    } else {
        0
    };
    let next = if target > last {
        target.min(last + 6)
    } else {
        last.saturating_sub(12).max(target)
    };
    BASS.set((Some(now + Duration::from_millis(55)), next));
    last != next
}
impl Fonts {
    pub(crate) fn for_card(&self, cfg: &Settings, i: usize) -> Self {
        let choice = cfg.widget_font[i];
        if !cfg.font_file.is_empty() {
            if let Some(face) = user_font(&cfg.font_file) {
                let mut out = self.card_options(cfg, choice);
                out.light = face.clone();
                out.semibold = face;
                return out;
            }
        }
        self.card_options(cfg, choice)
    }
    fn card_options(&self, cfg: &Settings, choice: u8) -> Self {
        Self {
            options: CardOptions {
                clock_12h: cfg.clock_12h,
                clock_style: cfg.clock_style,
                short_date: cfg.short_date,
                relative_days: cfg.relative_days,
                hide_cover: cfg.hide_cover,
                cover_blur: cfg.cover_blur,
                player_bars: cfg.player_bars,
                gauge: cfg.gauge,
                metric_order: cfg.metric_order,
            },
            light: if choice == 1 {
                self.semibold.clone()
            } else {
                self.light.clone()
            },
            semibold: if choice == 2 {
                self.light.clone()
            } else {
                self.semibold.clone()
            },
        }
    }
}

pub(crate) fn user_font(path: &str) -> Option<std::sync::Arc<fontdue::Font>> {
    type Face = std::sync::Arc<fontdue::Font>;
    static FONT: std::sync::Mutex<(String, Option<Face>)> =
        std::sync::Mutex::new((String::new(), None));
    let read = || -> Option<Face> {
        let p = std::path::Path::new(path);
        if !p.is_absolute()
            || path.starts_with(['\\', '/'])
            || !path.to_lowercase().ends_with(".ttf")
        {
            return None;
        }
        let meta = p.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
            return None;
        }
        let bytes = std::fs::read(p).ok()?;
        let f = std::panic::catch_unwind(|| fontdue::Font::from_bytes(bytes, Default::default()))
            .ok()?
            .ok()?;
        "АяЁё0123456789°C"
            .chars()
            .all(|c| f.lookup_glyph_index(c) != 0)
            .then(|| f.into())
    };
    if let Ok(cache) = FONT.lock() {
        if cache.0 == path {
            return cache.1.clone();
        }
    }
    let face = read();
    if let Ok(mut cache) = FONT.lock() {
        *cache = (path.to_owned(), face.clone())
    }
    face
}
