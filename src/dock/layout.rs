use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Geometry {
    pub(super) pitch: i32,
    pub(super) height: i32,
    pub(super) margin: i32,
    pub(super) scale: u8,
    pub(super) side: u8,
    pub(super) set: u8,
    pub(super) zoom: bool,
    pub(super) temps: bool,
    pub(super) weather: bool,
    pub(super) quiet: bool,
    pub(super) wheel: bool,
    pub(super) dividers: bool,
    pub(super) progress: bool,
    pub(super) icons: u8,
    pub(super) columns: u8,
    pub(super) halo: u8,
    pub(super) second: bool,
    pub(super) favorites: bool,
    pub(super) history: bool,
    pub(super) launch: bool,
    pub(super) counts: bool,
}
impl Default for Geometry {
    fn default() -> Self {
        Self {
            pitch: 44,
            height: 48,
            margin: 6,
            scale: 100,
            side: 0,
            set: 0,
            zoom: true,
            temps: false,
            weather: false,
            quiet: false,
            wheel: true,
            dividers: true,
            progress: true,
            icons: 0,
            columns: 6,
            halo: 50,
            second: true,
            favorites: true,
            history: false,
            launch: true,
            counts: true,
        }
    }
}
impl Geometry {
    pub(super) fn from_cfg(cfg: &crate::config::Settings) -> Self {
        Self {
            pitch: cfg.dock_width.clamp(38, 58),
            height: cfg.dock_height.clamp(40, 48),
            margin: cfg.dock_margin.clamp(0, 28),
            scale: cfg.start_scale.clamp(80, 120),
            side: cfg.start_side.min(2),
            set: cfg.dock_set.min(4),
            zoom: cfg.dock_zoom,
            temps: cfg.dock_temps,
            weather: cfg.weather_on_dock(),
            quiet: cfg.dock_quiet,
            wheel: cfg.dock_wheel,
            dividers: cfg.dock_dividers,
            progress: cfg.dock_progress,
            icons: cfg.dock_icons.min(5),
            columns: cfg.start_columns.clamp(4, 8),
            halo: cfg.halo.min(100),
            second: cfg.dock_second,
            favorites: cfg.dock_favorites,
            history: cfg.start_history,
            launch: cfg.dock_launch,
            counts: cfg.dock_counts,
        }
    }
    pub(super) fn thermal(self, width: i32) -> bool {
        self.temps && width >= 960
    }
    pub(super) fn limit(self, width: i32) -> usize {
        let width = if self.thermal(width) {
            width - 176
        } else {
            width
        };
        let width = if self.second || self.favorites {
            width - 76
        } else {
            width
        };
        ((width - 2 * (264 + self.margin) - 108) / self.pitch).clamp(1, 40) as usize
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Layout {
    pub(super) geo: Geometry,
    // Physical Explorer rectangle, with all horizontal controls laid out
    // in the original 48-high design grid.
    pub(super) bar: Rect,
    pub(super) logical_width: i32,
    pub(super) dock: i32,
    pub(super) count: usize,
    pub(super) tray: i32,
    pub(super) show_weather: bool,
}
impl Layout {
    pub(super) fn supported(bar: Rect) -> bool {
        matches!(bar.h, 48 | 60 | 72 | 84 | 96) && Self::width(bar) >= 800 && bar.y >= H + 10
    }
    pub(super) fn width(bar: Rect) -> i32 {
        (bar.w * 48 + bar.h / 2) / bar.h
    }
    pub(super) fn px(self, n: i32) -> i32 {
        (n * self.bar.h + 24) / 48
    }
    #[cfg(test)]
    pub(super) fn new(bar: Rect, count: usize) -> Self {
        Self::configured(bar, count, Geometry::default())
    }
    pub(super) fn configured(bar: Rect, count: usize, geo: Geometry) -> Self {
        let logical_width = Self::width(bar);
        let count = count.min(geo.limit(logical_width));
        let mut layout = Self {
            bar,
            count,
            logical_width,
            geo,
            dock: (logical_width - 108 - count as i32 * geo.pitch) / 2,
            tray: logical_width - 254 - geo.margin,
            show_weather: false,
        };
        layout.dock = layout.fit_dock_x(layout.dock);
        layout
    }
    // The limit always admits at least one app. Reserve the right tab and
    // sensors even on narrow screens and while sliding in a wider dock.
    pub(super) fn fit_dock_x(self, x: i32) -> i32 {
        let sensors = if self.geo.thermal(self.logical_width) {
            88
        } else {
            0
        };
        let tab = if self.geo.second { 38 } else { 0 };
        let width = 108 + self.count as i32 * self.geo.pitch;
        x.min(self.tray - sensors - tab - width - 4)
    }
    pub(super) fn hit(&self, p: POINT) -> Option<Hit> {
        let x = p.x - self.bar.x;
        if p.y < self.bar.y || p.y >= self.bar.bottom() || x < 0 || x >= self.bar.w {
            return None;
        }
        let x = x * self.logical_width / self.bar.w;
        if self.show_weather && self.logical_width >= 920 && x < 200 {
            return Some(Hit::Weather);
        }
        if x >= self.tray && x < self.tray + 254 {
            return Some(Hit::Tray(match x - self.tray {
                0..=37 => 0,
                38..=72 => 1,
                73..=107 => 2,
                108..=142 => 3,
                143..=177 => 5,
                _ => 4,
            }));
        }
        for favorite in [true, false] {
            if self.tab(favorite).is_some_and(|l| (l..l + 34).contains(&x)) {
                return Some(Hit::Shelf(favorite));
            }
        }
        let offset = x - self.dock - 10;
        if (0..88).contains(&offset) {
            return Some(Hit::Dock((offset / 44) as usize));
        }
        let app = offset - 88;
        (app >= 0 && app < self.geo.pitch * self.count as i32)
            .then_some(Hit::Dock(2 + (app.max(0) / self.geo.pitch) as usize))
    }
    pub(super) fn tab(self, favorite: bool) -> Option<i32> {
        if favorite {
            self.geo.favorites.then_some(self.dock - 38)
        } else {
            self.geo
                .second
                .then_some(self.dock + 108 + self.count as i32 * self.geo.pitch + 4)
        }
    }
    pub(super) fn menu(self) -> Rect {
        // On e.g. 1080p at 175%, fit Start to the available work area.
        let gap = self.px(10);
        self.menu_in(work_for(self.bar), gap)
    }
    pub(super) fn menu_in(self, work: Rect, gap: i32) -> Rect {
        let h = (self.px(H) * self.geo.scale as i32 / 100)
            .min(self.bar.y - work.y - gap)
            .min((self.bar.w - 2 * gap) * H / W)
            .max(1);
        let w = (W * h + H / 2) / H;
        Rect::new(
            self.bar.x
                + match self.geo.side {
                    1 => gap,
                    2 => self.bar.w - w - gap,
                    _ => (self.bar.w - w) / 2,
                },
            self.bar.y - h - gap,
            w,
            h,
        )
    }
}
pub(super) fn menu_point(r: Rect, p: POINT) -> (i32, i32) {
    (
        ((p.x - r.x) * W).div_euclid(r.w),
        ((p.y - r.y) * H).div_euclid(r.h),
    )
}
