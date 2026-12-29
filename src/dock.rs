// Explorer keeps the work area, task switching, system tray and native Win key.
// Never hide, resize or clip Explorer in custom mode.
#[path = "dock_flyout.rs"]
mod flyout;
pub use flyout::mixer::{
    bridge::{GameAudio, MixFeed},
    Row as MixRow,
};
#[path = "dock_deck.rs"]
mod deck;
#[path = "dock_flight.rs"]
mod flight;
#[path = "dock_gallery.rs"]
mod gallery;
#[path = "dock_preview.rs"]
pub(crate) mod preview;
use crate::{
    config::Rect,
    dock_apps::{self, Apps},
    dock_draw as art,
    draw::{self, Fonts},
    launcher::{Launcher, H, W},
    layer::*,
    weather::Forecast,
};
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Dock(usize),
    Tray(usize),
    Weather,
    Shelf(bool),
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Geometry {
    pitch: i32,
    height: i32,
    margin: i32,
    scale: u8,
    side: u8,
    set: u8,
    zoom: bool,
    temps: bool,
    weather: bool,
    quiet: bool,
    wheel: bool,
    dividers: bool,
    progress: bool,
    icons: u8,
    columns: u8,
    halo: u8,
    second: bool,
    favorites: bool,
    history: bool,
    launch: bool,
    counts: bool,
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
    fn from_cfg(cfg: &crate::config::Settings) -> Self {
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
    fn thermal(self, width: i32) -> bool {
        self.temps && width >= 960
    }
    fn limit(self, width: i32) -> usize {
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
struct Layout {
    geo: Geometry,
    // Physical Explorer rectangle, with all horizontal controls laid out
    // in the original 48-high design grid.
    bar: Rect,
    logical_width: i32,
    dock: i32,
    count: usize,
    tray: i32,
    show_weather: bool,
}
impl Layout {
    fn supported(bar: Rect) -> bool {
        matches!(bar.h, 48 | 60 | 72 | 84 | 96) && Self::width(bar) >= 800 && bar.y >= H + 10
    }
    fn width(bar: Rect) -> i32 {
        (bar.w * 48 + bar.h / 2) / bar.h
    }
    fn px(self, n: i32) -> i32 {
        (n * self.bar.h + 24) / 48
    }
    #[cfg(test)]
    fn new(bar: Rect, count: usize) -> Self {
        Self::configured(bar, count, Geometry::default())
    }
    fn configured(bar: Rect, count: usize, geo: Geometry) -> Self {
        let logical_width = Self::width(bar);
        let count = count.min(geo.limit(logical_width));
        Self {
            bar,
            count,
            logical_width,
            geo,
            dock: (logical_width - 108 - count as i32 * geo.pitch) / 2,
            tray: logical_width - 254 - geo.margin,
            show_weather: false,
        }
    }
    fn hit(&self, p: POINT) -> Option<Hit> {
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
    fn tab(self, favorite: bool) -> Option<i32> {
        if favorite {
            self.geo.favorites.then_some(self.dock - 38)
        } else {
            self.geo
                .second
                .then_some(self.dock + 108 + self.count as i32 * self.geo.pitch + 4)
        }
    }
    fn menu(self) -> Rect {
        // On e.g. 1080p at 175%, fit Start to the available work area.
        let gap = self.px(10);
        self.menu_in(work_for(self.bar), gap)
    }
    fn menu_in(self, work: Rect, gap: i32) -> Rect {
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
fn menu_point(r: Rect, p: POINT) -> (i32, i32) {
    (
        ((p.x - r.x) * W).div_euclid(r.w),
        ((p.y - r.y) * H).div_euclid(r.h),
    )
}

// Convert only dirty surfaces. Keep animation-only frames on the existing DIB
// and transfer 100% images directly without allocating or resampling.
pub(crate) fn fit_image(img: Pixmap, r: Rect) -> Pixmap {
    if img.width() == r.w as u32 && img.height() == r.h as u32 {
        return img;
    }
    let mut dst = Pixmap::new(r.w as u32, r.h as u32).unwrap();
    let t = Transform::from_scale(
        r.w as f32 / img.width() as f32,
        r.h as f32 / img.height() as f32,
    );
    let paint = PixmapPaint {
        quality: tiny_skia::FilterQuality::Bicubic,
        ..Default::default()
    };
    dst.draw_pixmap(0, 0, img.as_ref(), &paint, t, None);
    dst
}
fn language() -> String {
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let locale = GetKeyboardLayout(thread) as usize as u32 & 0xffff;
        let mut buf = [0; 85];
        let n =
            windows_sys::Win32::Globalization::LCIDToLocaleName(locale, buf.as_mut_ptr(), 85, 0);
        if n < 3 {
            return "··".into();
        }
        String::from_utf16_lossy(&buf[..2]).to_uppercase()
    }
}
fn open(uri: &str) {
    unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide(uri).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}
fn hotkey(keys: &[u16]) {
    // Generate only a complete user-requested Windows shell accelerator.
    unsafe {
        if [VK_LWIN, VK_RWIN, VK_CONTROL, VK_MENU, VK_SHIFT]
            .iter()
            .any(|k| GetAsyncKeyState(*k as i32) < 0)
        {
            return;
        }
        let inputs: Vec<_> = keys
            .iter()
            .chain(keys.iter().rev())
            .enumerate()
            .map(|(i, k)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: *k,
                        dwFlags: if i < keys.len() { 0 } else { KEYEVENTF_KEYUP },
                        ..std::mem::zeroed()
                    },
                },
            })
            .collect();
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}
fn part(dst: &mut Pixmap, src: &Pixmap, x: i32) {
    dst.draw_pixmap(
        x,
        0,
        src.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    )
}
// Keep the transparent tray separate from the opaque wallpaper strip. A hover
// must never composite over the previous frame or rebuild the weather bitmap.
struct Backdrop {
    base: Pixmap,
    tray: Option<(Option<usize>, bool, Pixmap)>,
}
impl Backdrop {
    fn compose(
        &mut self,
        x: i32,
        fonts: &Fonts,
        hit: Option<Hit>,
        progress: f32,
        language: &str,
        expanded: bool,
    ) -> Pixmap {
        let mut frame = self.base.clone();
        let hover = match hit {
            Some(Hit::Tray(i)) => Some(i),
            _ => None,
        };
        if hover.is_some() && progress < 1. {
            let tray = art::tray(fonts, hover, progress, language, expanded);
            part(&mut frame, &tray, x);
        } else {
            if self
                .tray
                .as_ref()
                .is_none_or(|(last, open, _)| *last != hover || *open != expanded)
            {
                self.tray = Some((
                    hover,
                    expanded,
                    art::tray(fonts, hover, 1., language, expanded),
                ));
            }
            if let Some((_, _, tray)) = &self.tray {
                part(&mut frame, tray, x);
            }
        }
        frame
    }
}
pub struct Dock {
    host: HWND,
    host_pid: u32,
    pub acrylic: bool,
    glass: crate::glass::Glass,
    bar: Layer,
    menu: Layer,
    overflow: crate::overflow::Popup,
    expanded: bool,
    maximized: bool,
    tip: Layer,
    preview: gallery::Gallery,
    deck: deck::Deck,
    flight: flight::Flight,
    effects: bool,
    flyout: flyout::Flyout,
    grab: Option<(HWND, usize, bool)>,
    original_slot: usize,
    apps: Apps,
    launcher: Launcher,
    geo: Geometry,
    layout: Layout,
    slide: Option<(Instant, i32, i32)>,
    enabled: bool,
    dirty: bool,
    open: bool,
    initial_focus: HWND,
    menu_dirty: bool,
    backdrop: Option<Backdrop>,
    motion: art::Motion,
    hover: Option<Hit>,
    hov_time: Instant,
    shown_tip: bool,
    changed: Instant,
    // Use the last presented opacity for reversals. Recomputing a full opening
    // or closing ramp from its endpoint flashes when Start is tapped twice.
    menu_from: f32,
    menu_amount: f32,
    polled: Instant,
    menu_mouse: Option<(i32, i32)>,
    opening: bool,
    closing: bool,
    weather: Option<art::WeatherChip>,
    minute: chrono::NaiveDateTime,
    language: String,
    windows: Option<Vec<(usize, String)>>,
    thermal: [Option<i32>; 2],
    pending_drop: Option<std::sync::mpsc::Receiver<bool>>,
}
// None means hidden. A visible chip without a forecast still opens the automatic location page.
// Compare the name on each tick, including when two cities have identical observations.
fn sync_weather(
    chip: &mut Option<art::WeatherChip>,
    enabled: bool,
    forecast: Option<&Forecast>,
    refresh: bool,
) -> bool {
    if !enabled {
        return chip.take().is_some();
    }
    if !refresh
        && chip.as_ref().is_some_and(|prev| {
            prev.temp == forecast.map(|f| f.temp)
                && prev.city == forecast.map_or("", |f| f.city.trim())
                && prev.cached == forecast.is_some_and(|f| f.from_cache)
                && prev.condition == forecast.map_or("", |f| f.condition.as_str())
        })
    {
        return false;
    }
    let next = art::WeatherChip::from_forecast(forecast);
    if chip.as_ref() == Some(&next) {
        return false;
    }
    *chip = Some(next);
    true
}

fn same_tip(hover: Option<Hit>, old: &[dock_apps::App], next: &[dock_apps::App]) -> bool {
    let Some(Hit::Dock(i @ 2..)) = hover else {
        return hover.is_some();
    };
    old.get(i - 2)
        .zip(next.get(i - 2))
        .is_some_and(|(a, b)| a.same_slot(b) && a.name == b.name && a.running == b.running)
}
fn menu_opacity(from: f32, open: bool, progress: f32) -> f32 {
    if open {
        from + (1. - from) * progress
    } else {
        from * (1. - progress)
    }
}
impl Dock {
    pub fn new() -> Self {
        Self::for_monitor(false)
    }
    fn for_monitor(secondary: bool) -> Self {
        let now = Instant::now();
        let menu = Layer::new("Neon · Приложения", true);
        let mut launcher = Launcher::new();
        launcher.bind(menu.hwnd);
        unsafe {
            windows_sys::Win32::UI::Shell::DragAcceptFiles(menu.hwnd, 1);
        }
        unsafe {
            SetWindowLongPtrW(menu.hwnd, GWLP_USERDATA, 1);
            let style = GetWindowLongPtrW(menu.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(menu.hwnd, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE as isize));
        }
        Self {
            host: null_mut(),
            host_pid: 0,
            acrylic: true,
            glass: Default::default(),
            bar: drop_bar(secondary),
            menu,
            overflow: crate::overflow::Popup::new(),
            expanded: false,
            maximized: false,
            tip: Layer::new("Neon · Метка", false),
            preview: Default::default(),
            deck: Default::default(),
            flight: Default::default(),
            effects: true,
            flyout: flyout::Flyout::new(),
            grab: None,
            original_slot: 0,
            apps: Apps::new(),
            launcher,
            geo: Geometry::default(),
            layout: Layout::default(),
            slide: None,
            enabled: false,
            dirty: true,
            open: false,
            initial_focus: null_mut(),
            menu_dirty: true,
            backdrop: None,
            motion: art::Motion::new(),
            hover: None,
            hov_time: now,
            shown_tip: false,
            changed: now,
            menu_from: 0.,
            menu_amount: 0.,
            polled: now - Duration::from_secs(1),
            menu_mouse: None,
            opening: false,
            closing: false,
            weather: None,
            minute: draw::local(),
            language: language(),
            windows: None,
            thermal: [None, None],
            pending_drop: None,
        }
    }
    pub fn configure(&mut self, cfg: &crate::config::Settings) {
        self.geo = Geometry::from_cfg(cfg);
        self.effects = cfg.dock_effects;
    }
    pub fn confirm_power(&mut self, action: usize, fonts: &Fonts) {
        if !(28..=30).contains(&action) {
            return;
        }
        if !self.enabled {
            crate::ui::power_action(action);
            return;
        }
        if !self.open {
            self.toggle(false, fonts);
        }
        self.launcher.confirm_power(action);
        self.menu_dirty = true;
        self.paint_menu(fonts);
    }
    pub fn outputs(&mut self) {
        if self.enabled {
            self.close();
            self.overflow.hide();
            self.preview.hide();
            self.tip.hide();
        }
        self.flyout.outputs();
    }
    pub fn prefetch(&mut self) {
        if let Some(bar) = bounds(find("Shell_TrayWnd")) {
            self.apps
                .request_data(self.geo.limit(Layout::width(bar)), self.geo.progress);
            self.polled = Instant::now() + Duration::from_millis(240);
        }
    }
    pub fn temperatures(&mut self, cpu: Option<i32>, gpu: Option<i32>) {
        let next = [cpu, gpu].map(|t| t.filter(|v| (-20..=150).contains(v)));
        if next != self.thermal {
            self.thermal = next;
            if self.geo.thermal(self.layout.logical_width) {
                self.dirty = true;
                self.backdrop = None;
            }
        }
    }
    pub fn speed(&mut self, rates: Option<(f64, f64)>) {
        self.flyout.speed(rates)
    }
    pub fn notify(&mut self, message: &str) {
        self.flyout.notify(message);
    }
    pub fn invalidate(&mut self) {
        self.backdrop = None;
        self.launcher.invalidate();
        self.deck.invalidate();
        self.motion.invalidate();
        self.dirty = true;
        self.menu_dirty = true;
        self.flyout.invalidate();
    }
    pub fn hide(&mut self) {
        self.deck.hide();
        self.flight.hide();
        self.windows = None;
        self.up();
        self.flyout.hide();
        self.enabled = false;
        self.slide = None;
        self.open = false;
        self.opening = false;
        self.closing = false;
        self.menu_amount = 0.;
        self.glass.hide();
        self.menu.hide();

        self.overflow.hide();
        self.bar.hide();
        self.preview.hide();
        self.tip.hide();
        self.shown_tip = false;
        self.hover = None;
    }
    pub fn is_menu(&self, h: HWND) -> bool {
        h == self.menu.hwnd
    }
    pub fn handle(&self) -> HWND {
        self.bar.hwnd
    }
    pub fn is_bar(&self, h: HWND) -> bool {
        h == self.bar.hwnd
    }
    fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        if let Some(kind) = self.launcher.pending_panel.take() {
            self.flyout.toggle(kind);
        }
        crate::feedback::play(crate::feedback::Cue::Close);
        self.opening = false;
        self.dirty = true;
        self.changed = Instant::now();
        self.menu_from = self.menu_amount;
        self.hov_time = self.changed;
        self.closing = self.menu_from > 0. && self.effects && crate::ui::animations_enabled();
        if !self.closing {
            self.menu_amount = 0.;
            self.glass.hide();
            self.menu.hide()
        }
    }
    pub fn toggle(&mut self, search: bool, fonts: &Fonts) {
        self.deck.hide();
        if !self.enabled {
            return;
        }
        if self.open && !search {
            self.close();
            return;
        }
        self.overflow.hide();
        self.flyout.hide();
        self.launcher.tick();
        self.launcher.show(search);
        self.launcher.select_group(self.geo.set as usize);
        self.open = true;
        self.closing = false;
        self.menu_dirty = true;
        self.changed = Instant::now();
        self.menu_from = self.menu_amount;
        self.opening = self.menu_from < 1. && self.effects && crate::ui::animations_enabled();
        self.preview.hide();
        self.tip.hide();
        self.shown_tip = false;
        self.dirty = true;
        self.paint_menu(fonts);
        if visible(self.menu.hwnd) {
            crate::feedback::play(crate::feedback::Cue::Open);
        }
        unsafe {
            self.initial_focus = GetForegroundWindow();
            SetForegroundWindow(self.menu.hwnd);
            if GetForegroundWindow() == self.menu.hwnd {
                self.initial_focus = null_mut();
                SetFocus(self.menu.hwnd);
            }
        }
    }
    fn preview_app(&self) -> Option<&dock_apps::App> {
        let Hit::Dock(i) = self.hover? else {
            return None;
        };
        self.apps.list().get(i.checked_sub(2)?)
    }
    pub fn key(&mut self, h: HWND, key: u32) {
        if self.deck.owns(h) {
            match key {
                27 => self.deck.hide(),
                0x21 | 0x22 => self.deck.scroll(key == 0x21),
                _ => {}
            }
            return;
        }
        if self.preview.owns(h) {
            if key == 27 {
                self.preview.hide();
                self.tip.hide();
            } else if matches!(key, 0x21 | 0x22) {
                self.preview.cycle(key == 0x21);
            }
            return;
        }
        if self.overflow.owns(h) {
            self.overflow.key(key);
            return;
        }
        if self.geo.wheel
            && self.is_bar(h)
            && self.enabled
            && self.grab.is_none()
            && matches!(key, 0x21 | 0x22)
        {
            if let Some(Hit::Dock(i)) = self.layout.hit(cursor()) {
                if let Some(a) = i.checked_sub(2).and_then(|j| self.apps.list().get(j)) {
                    self.preview.hide();
                    self.tip.hide();
                    self.shown_tip = false;
                    self.hov_time = Instant::now();
                    a.cycle_window(key == 0x21);
                    self.polled = Instant::now();
                }
                return;
            }
        }
        if self.flyout.owns(h) && key == 27 {
            self.flyout.hide();
            return;
        }
        if matches!(key, 0x21 | 0x22)
            && (self.flyout.owns(h)
                || self.is_bar(h) && self.layout.hit(cursor()) == Some(Hit::Tray(2)))
        {
            if self.is_bar(h) && !self.flyout.owns(h) {
                self.flyout.ensure_volume();
            }
            self.flyout.wheel(key == 0x21);
            return;
        }
        if self.open && self.is_menu(h) && self.launcher.key(key) {
            self.close()
        }
    }
    pub fn character(&mut self, h: HWND, ch: char) {
        if self.open && self.is_menu(h) && !ch.is_control() {
            self.launcher.character(ch)
        }
    }
    fn slot(&self, h: HWND, p: POINT) -> Option<usize> {
        if self.is_bar(h) {
            if let Some(Hit::Dock(i)) = self.layout.hit(p) {
                return i.checked_sub(2);
            }
        } else if self.is_menu(h) && self.open {
            let r = bounds(h)?;
            let (x, y) = menu_point(r, p);
            return self.launcher.pin(x, y);
        }
        None
    }
    pub fn tray_press(&mut self, h: HWND, p: POINT, right: bool) {
        if self.overflow.owns(h) {
            self.overflow.press(p, right)
        } else if self.overflow.visible()
            && !(self.is_bar(h) && self.layout.hit(p) == Some(Hit::Tray(0)))
        {
            self.overflow.hide();
        }
    }
    pub fn down(&mut self, h: HWND, p: POINT) {
        if self.deck.owns(h) {
            self.deck.down(h, p);
            return;
        }
        if self.preview.owns(h) {
            self.preview.down(p);
            return;
        }
        if self.is_menu(h) && self.open {
            if let Some(r) = bounds(h) {
                let (x, y) = menu_point(r, p);
                self.launcher.press(x, y);
            }
        }
        self.flyout.down(h, p);
        if self.enabled && self.is_bar(h) {
            if let Some(Hit::Dock(i)) = self.layout.hit(p) {
                self.motion.press(Some(i));
                self.dirty = true;
            }
        }
        if !self.enabled {
            return;
        }
        if let Some(i) = self.slot(h, p) {
            self.original_slot = i;
            self.grab = Some((h, i, false));
            if self.open {
                self.launcher.drag_state(true);
            }
            unsafe {
                SetCapture(h);
            }
            self.preview.hide();
            self.tip.hide();
            self.shown_tip = false;
        }
    }
    pub fn drag(&mut self, p: POINT) {
        self.deck.drag(p, self.layout.bar);
        self.flyout.drag(p);
        if let Some((h, from, _)) = self.grab {
            if let Some(to) = self.slot(h, p).filter(|to| *to != from) {
                self.apps.reorder(from, to);
                self.motion.reorder(from, to, self.layout.count);
                self.grab = Some((h, to, true));
                self.dirty = true;
                self.menu_dirty = true;
            }
        }
    }
    pub fn up(&mut self) {
        self.deck.up();
        self.motion.press(None);
        self.launcher.release();
        self.launcher.drag_state(false);
        self.preview.up();
        self.flyout.up();
        if let Some((h, _, changed)) = self.grab.take() {
            if changed {
                self.apps.save_order();
            }
            self.hov_time = Instant::now();
            if unsafe { GetCapture() } == h {
                unsafe {
                    ReleaseCapture();
                }
            }
        }
    }
    pub fn click(&mut self, h: HWND, p: POINT, fonts: &Fonts) {
        if self.deck.owns(h) {
            self.deck_click(p);
            self.dirty = true;
            return;
        }
        if self.preview.owns(h) {
            if let Some(Hit::Dock(i)) = self.hover {
                if let Some(app) = i.checked_sub(2).and_then(|i| self.apps.list().get(i)) {
                    if self.preview.click(p, app) {
                        self.notify("Windows не приняла запрос на закрытие окна");
                    }
                }
            }
            return;
        }
        if self.overflow.owns(h) {
            self.overflow.click(p, false);
            return;
        }
        if !self.is_bar(h) || self.layout.hit(p) != Some(Hit::Tray(0)) {
            self.overflow.hide();
        }
        if let Some((owner, i, moved)) = self.grab {
            if owner == h {
                let target = self.layout.hit(p);
                if matches!(target, Some(Hit::Shelf(_))) || self.deck.group(p).is_some() {
                    if let Some(app) = self.apps.list().get(i) {
                        if let Some(Hit::Shelf(fav)) = target {
                            if let Some(path) = dock_apps::personal::place(app, fav) {
                                if !app.pinned() {
                                    self.apps.toggle_pin(&path, false)
                                }
                                crate::feedback::play(crate::feedback::Cue::Tap);
                            } else {
                                self.notify("Не удалось закрепить приложение")
                            }
                        } else if let Some(g) = self.deck.group(p) {
                            dock_apps::groups::assign(app, g);
                        }
                    }
                    if moved {
                        self.apps.reorder(i, self.original_slot)
                    }
                    self.grab = Some((h, self.original_slot, false));
                    self.motion.icons_changed();
                    self.dirty = true;
                    self.menu_dirty = true;
                    self.polled = Instant::now();
                    self.up();
                    self.deck.hide();
                    return;
                }
            }
            if self.open && owner == h {
                if let Some(group) = bounds(self.menu.hwnd).and_then(|r| {
                    let (x, y) = menu_point(r, p);
                    self.launcher.group_at(x, y)
                }) {
                    let saved = self
                        .apps
                        .list()
                        .get(i)
                        .is_some_and(|app| dock_apps::groups::assign(app, group));
                    if moved {
                        self.apps.reorder(i, self.original_slot);
                        self.motion.icons_changed();
                        self.dirty = true;
                    }
                    if saved {
                        self.launcher
                            .after_drop(group, self.original_slot, self.apps.list());
                        crate::feedback::play(crate::feedback::Cue::Tap);
                    } else {
                        self.notify("Не удалось сохранить группу");
                    }
                    self.menu_dirty = true;
                    self.up();
                    return;
                }
            }
            if owner != h || moved || self.slot(h, p) != Some(i) {
                return;
            }
        }
        if self.flyout.owns(h) {
            self.flyout.click(p);
            return;
        }
        if !matches!(self.layout.hit(p), Some(Hit::Tray(1..=5))) {
            self.flyout.hide();
        }
        if self.is_menu(h) && self.open {
            let r = bounds(h).unwrap_or_else(|| self.layout.menu());
            let (x, y) = menu_point(r, p);
            if let Some(i) = self.launcher.pin(x, y) {
                self.motion.launch(i + 2);
                if let Some(a) = self.apps.list().get(i) {
                    self.flight
                        .start(a, p, self.layout.bar, self.effects && self.geo.launch)
                }
            }
            if self.launcher.click(x, y, self.apps.list()) {
                self.close()
            }
            self.menu_dirty = true;
            return;
        }
        if !self.is_bar(h) || !self.enabled {
            return;
        }
        let hit = self.layout.hit(p);
        if self.deck.mode() == Some(false) && !matches!(hit, Some(Hit::Shelf(_))) {
            self.deck.hide();
            self.dirty = true;
        }
        if let Some(Hit::Dock(i @ 0..=1)) = hit {
            self.toggle(i == 1, fonts);
            return;
        }
        self.close();
        match hit {
            Some(Hit::Shelf(fav)) => self.deck_show(fav),
            Some(Hit::Weather) => open(
                self.weather
                    .as_ref()
                    .map_or(crate::weather::URL, |w| w.url.as_str()),
            ),
            Some(Hit::Dock(i)) => {
                if let Some(app) = self.apps.list().get(i - 2) {
                    self.motion.launch(i);
                    self.flight
                        .start(app, p, self.layout.bar, self.effects && self.geo.launch);
                    dock_apps::activate(app)
                }
            }
            Some(Hit::Tray(0)) => {
                self.overflow.toggle();
                self.preview.hide();
                self.tip.hide();
                self.shown_tip = false;
            }
            Some(Hit::Tray(k @ (1..=5))) => {
                self.preview.hide();
                self.tip.hide();
                self.shown_tip = false;
                self.flyout.toggle(if k == 5 { 6 } else { k });
            }

            _ => {}
        }
    }
    pub fn context(&mut self, h: HWND) -> bool {
        if self.deck.owns(h) {
            self.deck_context(cursor());
            return true;
        }
        if self.preview.owns(h) {
            let target = self
                .preview_app()
                .and_then(|a| a.preview_target(self.preview.target(cursor(), a)?));
            self.preview.hide();
            self.tip.hide();
            if let Some(a) = target {
                if let Some((path, pinned)) = dock_apps::context(&a, self.bar.hwnd) {
                    self.apps.toggle_pin(&path, pinned);
                }
            }
            return true;
        }
        if self.overflow.owns(h) {
            self.overflow.click(cursor(), true);
            return true;
        }
        self.overflow.hide();
        if self.is_menu(h) && self.open {
            self.menu_dirty = true;
            let p = cursor();
            if let Some(r) = bounds(h) {
                let (x, y) = menu_point(r, p);
                if let Some(idx) = self.launcher.group_at(x, y) {
                    self.launcher.select_group(idx);
                    crate::ui::set_dock_group(idx);
                    crate::feedback::play(crate::feedback::Cue::Tap);
                } else if let Some(path) = self.launcher.entry(x, y) {
                    self.launcher.manage(path.to_owned(), h, &mut self.apps);
                } else if let Some(i) = self.slot(h, p) {
                    if let Some(app) = self.apps.list().get(i) {
                        if let Some((path, pinned)) = dock_apps::context(app, h) {
                            self.apps.toggle_pin(&path, pinned);
                        }
                    }
                }
            }
            return true;
        }
        if self.flyout.owns(h) {
            return true;
        }
        self.flyout.hide();
        if !self.is_bar(h) {
            return false;
        }
        self.close();
        self.preview.hide();
        self.tip.hide();
        self.shown_tip = false;
        if let Some(Hit::Dock(i)) = self.layout.hit(cursor()) {
            if i >= 2 {
                if let Some(app) = self.apps.list().get(i - 2) {
                    if let Some((path, pinned)) = dock_apps::context(app, h) {
                        self.apps.toggle_pin(&path, pinned);
                    }
                    return true;
                }
            }
        }
        false
    }
    fn label(&self, h: Hit) -> Option<&str> {
        match h {
            Hit::Weather => self.weather.as_ref().map(art::WeatherChip::title),
            Hit::Shelf(true) => Some("Избранное · приложения и папки"),
            Hit::Shelf(false) => Some("Второй ряд · перетащите значок сюда"),
            Hit::Dock(0) => Some("Пуск"),
            Hit::Dock(1) => Some("Поиск приложений"),
            Hit::Dock(i) => self.apps.list().get(i - 2).map(|a| a.name.as_str()),
            Hit::Tray(i) => Some(
                [
                    "Скрытые значки",
                    "Сеть и Bluetooth",
                    "Громкость · колесо ±2%",
                    "Уведомления",
                    "Календарь",
                    "Сменить раскладку",
                ][i],
            ),
        }
    }
    fn paint_menu(&mut self, fonts: &Fonts) {
        let mut r = self.layout.menu();
        let progress =
            if (self.opening || self.closing) && self.effects && crate::ui::animations_enabled() {
                let distance = if self.open {
                    1. - self.menu_from
                } else {
                    self.menu_from
                };
                crate::motion::fraction(
                    self.changed.elapsed().as_secs_f32() / (0.18 * distance.max(0.25)),
                )
            } else {
                1.
            };
        let amount = menu_opacity(self.menu_from, self.open, progress);
        self.menu_amount = amount;
        if self.closing && progress >= 1. {
            self.glass.hide();
            self.menu.hide();
            self.closing = false;
            return;
        }
        if progress >= 1. {
            self.opening = false
        }
        r.y += ((1. - amount) * self.layout.px(10) as f32) as i32;
        let alpha = (amount * 255.).max(1.) as u8;
        if self.menu_dirty && self.open {
            self.launcher.acrylic = self.acrylic && self.glass.available();
            let img = self.launcher.draw(fonts, self.apps.list(), self.menu_mouse);
            self.menu.upload(r, &fit_image(img, r), alpha);
            self.menu_dirty = false;
        } else {
            self.menu.present(r, alpha);
        }
        self.menu.place(r, HWND_TOPMOST);
        self.glass.show(
            self.menu.hwnd,
            r,
            self.acrylic && self.open && !self.opening,
        );
    }
    fn paint_bar(&mut self, fonts: &Fonts, progress: f32) -> Pixmap {
        let l = self.layout;
        let backdrop = self.backdrop.get_or_insert_with(|| Backdrop {
            base: {
                let mut bg = art::background(
                    l.logical_width,
                    fonts,
                    self.weather.as_ref(),
                    self.hover == Some(Hit::Weather),
                );
                if l.geo.thermal(l.logical_width) {
                    part(&mut bg, &art::thermal(fonts, self.thermal), l.tray - 88);
                }
                bg
            },
            tray: None,
        });
        let mut bg = backdrop.compose(
            l.tray,
            fonts,
            self.hover,
            progress,
            &self.language,
            self.expanded,
        );
        let d = art::dock(
            fonts,
            &self.apps.list()[..l.count],
            &mut self.motion,
            self.open,
        );
        part(&mut bg, &d, l.dock);
        for favorite in [true, false] {
            if let Some(x) = l.tab(favorite) {
                art::side_button(
                    &mut bg,
                    x as f32 + 17.,
                    24.,
                    favorite,
                    self.hover == Some(Hit::Shelf(favorite)) || self.deck.mode() == Some(favorite),
                );
            }
        }
        if self.motion.subdued > 0. {
            bg.fill_rect(
                tiny_skia::Rect::from_xywh(0., 0., l.logical_width as f32, 48.).unwrap(),
                &draw::solid([10, 8, 19, (self.motion.subdued * 75.) as u8]),
                Transform::identity(),
                None,
            );
        }
        fit_image(bg, l.bar)
    }
    pub fn tick(&mut self, forecast: Option<&Forecast>) -> Option<Rect> {
        self.tick_on(find("Shell_TrayWnd"), forecast)
    }
    fn tick_on(&mut self, shell: HWND, forecast: Option<&Forecast>) -> Option<Rect> {
        crate::launcher::check_timer(Instant::now());
        self.launcher.poll_picker();
        if let Some(ok) = dock_apps::personal::poll() {
            self.polled = Instant::now();
            if !ok {
                self.notify("Не удалось загрузить значок PNG или ICO")
            }
        }
        if let Some(rx) = &self.pending_drop {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                result => {
                    self.pending_drop = None;
                    if result == Ok(true) {
                        crate::feedback::play(crate::feedback::Cue::Tap)
                    } else {
                        self.notify("Приложение не зарегистрировано для этого типа файлов");
                    }
                }
            }
        }
        // Handle values can be reused before the next poll after Explorer restarts.
        let mut shell_pid = 0;
        if !shell.is_null() {
            unsafe {
                GetWindowThreadProcessId(shell, &mut shell_pid);
            }
        }
        let replaced = self.host != shell || self.host_pid != shell_pid;
        if replaced {
            if self.host_pid != 0 {
                self.apps.explorer_changed();
            }
            self.up();
            self.overflow.hide();
            self.expanded = false;
            self.flight.hide();
            self.hover = None;
            self.hov_time = Instant::now();
            self.polled = Instant::now();
            self.windows = None;
        }
        self.host = shell;
        self.host_pid = shell_pid;
        let monitor = bounds(shell)
            .map(|r| monitor_rect(r, true))
            .unwrap_or_else(screen);
        if unsafe { IsWindow(self.bar.hwnd) } == 0 {
            self.bar = drop_bar(shell != find("Shell_TrayWnd"));
            self.dirty = true;
        }
        let active = unsafe { GetForegroundWindow() };
        let Some(bar) = bounds(shell).filter(|r| {
            visible(shell)
                && r.x == monitor.x
                && r.w == monitor.w
                && r.bottom() == monitor.bottom()
                && Layout::supported(Rect::new(0, r.y - monitor.y, r.w, r.h))
                && !crate::shell::fullscreen_on(active, monitor)
        }) else {
            // Do not tear down the sound flyout explicitly requested via the OSD.
            if self.enabled {
                self.hide();
            }
            return None;
        };
        let n = Instant::now();
        let reset =
            replaced || !self.enabled || self.layout.bar != bar || self.layout.geo != self.geo;
        if reset {
            self.motion.configure(self.geo.pitch, self.geo.height);
            self.motion.zoom = self.geo.zoom;
            self.motion.dividers = self.geo.dividers;
            self.motion.icon_style = self.geo.icons;
            self.motion.progress = self.geo.progress;
            self.motion.counts = self.geo.counts;
            self.deck.hide();
            self.apps.second = self.geo.second;
            self.launcher.history(self.geo.history);
            self.motion.halo = self.geo.halo;
            self.launcher.columns = self.geo.columns as usize;
            self.launcher.icon_style = self.geo.icons;
            self.launcher.dock_group = self.geo.set as usize;
            self.polled = n;
            self.backdrop = None;
            if self.enabled {
                self.up();
                self.flyout.hide();
                self.preview.hide();
                self.tip.hide();
                self.shown_tip = false;
                self.menu_mouse = None;
                if self.closing {
                    self.closing = false;
                    self.menu_amount = 0.;
                    self.glass.hide();
                    self.menu.hide();
                }
            }
            self.apps
                .select(self.geo.set as usize, self.geo.limit(Layout::width(bar)));
            self.enabled = true;
            self.dirty = true;
            self.menu_dirty = true;
        }
        let due = n >= self.polled;
        {
            let limit = self.geo.limit(Layout::width(bar));
            if due {
                self.polled = n + Duration::from_millis(240);
                if self.grab.is_none() {
                    self.apps.request_data(limit, self.geo.progress);
                }
            }
            let mut same_label = false;
            if self.grab.is_none()
                && self.apps.update(limit, |old, next| {
                    same_label = same_tip(self.hover, old, next);
                    self.motion.replace(old, next)
                })
            {
                self.motion.icons_changed();
                let windows: Vec<_> = self
                    .apps
                    .list()
                    .iter()
                    .filter_map(|a| a.event_name())
                    .collect();
                if let Some(previous) = self.windows.replace(windows.clone()) {
                    for (id, name) in &windows {
                        if !previous.iter().any(|(old, _)| old == id) {
                            self.notify(&format!("Открыто · {name}"));
                        }
                    }
                    for (id, name) in previous {
                        if !windows.iter().any(|(new, _)| *new == id) {
                            self.notify(&format!("Закрыто · {name}"));
                        }
                    }
                }
                self.dirty = true;
                self.menu_dirty = true;
                let keep = self
                    .preview_app()
                    .is_some_and(|app| self.preview.matches(app));
                // Background progress and notification changes must not restart a visible tooltip.
                if !(keep || self.shown_tip && same_label && visible(self.tip.hwnd)) {
                    self.shown_tip = false;
                    self.preview.hide();
                    self.tip.hide();
                }
            }
        }
        if due || reset {
            self.maximized = self.geo.quiet
                && !active.is_null()
                && unsafe { IsZoomed(active) != 0 }
                && bounds(active).is_some_and(|r| monitor_rect(r, true) == monitor);
            let lang = language();
            if lang != self.language {
                self.backdrop = None;
                self.language = lang;
                self.dirty = true;
            }
        }
        // Invalidate both the backdrop and the hit target on the same frame.
        if sync_weather(&mut self.weather, self.geo.weather, forecast, due || reset) {
            self.dirty = true;
            self.backdrop = None;
            if self.hover == Some(Hit::Weather) {
                self.tip.hide();
                self.shown_tip = false;
            }
        }
        if due || reset {
            let minute = draw::local();
            if minute != self.minute {
                self.dirty = true;
                self.backdrop = None;
                self.minute = minute;
            }
        }
        let next = Layout::configured(bar, self.apps.visible(), self.geo);
        if reset || self.layout.count != next.count {
            let from = self.layout.dock;
            self.slide = (!reset
                && from.abs_diff(next.dock) <= 88
                && from + next.logical_width - 2 * next.dock
                    <= next.tray
                        - if next.geo.thermal(next.logical_width) {
                            88
                        } else {
                            0
                        }
                && self.effects
                && crate::ui::animations_enabled())
            .then_some((n, from, next.dock));
            self.layout = next;
            self.dirty = true;
        }
        self.layout.show_weather = self.weather.is_some();
        if self.open {
            if active == self.menu.hwnd {
                self.initial_focus = null_mut();
            } else if self.changed.elapsed() > Duration::from_millis(220) {
                let outside = unsafe {
                    let target = WindowFromPoint(cursor());
                    (GetAsyncKeyState(VK_LBUTTON as i32) < 0
                        || GetAsyncKeyState(VK_RBUTTON as i32) < 0)
                        && target != self.menu.hwnd
                        && target != self.bar.hwnd
                };
                if self.initial_focus.is_null()
                    || active != self.initial_focus
                    || outside
                    || unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 }
                {
                    self.close()
                }
            }
        }
        if self.open && self.launcher.tick() {
            self.menu_dirty = true;
        }
        let span = Rect::new(bar.x, bar.y - 55, bar.w, 54);
        Some(span)
    }
    pub fn animate(&mut self, fonts: &Fonts) -> bool {
        self.flyout.effects = self.effects;
        if !self.enabled {
            if !self.flyout.visible() {
                return false;
            }
            let area = work_for(screen());
            return self
                .flyout
                .animate(fonts, Rect::new(area.x, area.bottom(), area.w, 0));
        }

        if let Some((start, from, to)) = self.slide {
            let t = if self.effects && crate::ui::animations_enabled() {
                crate::motion::fraction(start.elapsed().as_secs_f32() / 0.18)
            } else {
                1.
            };
            let x = to + ((from - to) as f32 * (1. - t)).round() as i32;
            self.dirty |= self.layout.dock != x;
            self.layout.dock = x;
            if t >= 1. {
                self.slide = None;
            }
        }
        let p = cursor();
        let h = if self.preview.tracks(p, self.layout.bar) {
            self.hover
        } else {
            self.layout.hit(p)
        };
        if h != self.hover {
            if (h == Some(Hit::Weather)) != (self.hover == Some(Hit::Weather)) {
                self.backdrop = None;
            }
            self.hover = h;
            self.hov_time = Instant::now();
            self.shown_tip = false;
            self.preview.hide();
            self.tip.hide();
            self.dirty = true;
        }
        if self.open {
            let r = bounds(self.menu.hwnd).unwrap_or_else(|| self.layout.menu());
            let mouse = (p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < r.bottom())
                .then(|| menu_point(r, p));
            if mouse != self.menu_mouse {
                self.menu_dirty |= self.launcher.hover_changed(self.menu_mouse, mouse);
                self.menu_mouse = mouse;
            }
        }
        let k = (self.hov_time.elapsed().as_secs_f32() / 0.14).min(1.);
        let animate = self.effects && crate::ui::animations_enabled();
        self.motion.set_effects(animate);
        let near = p.x >= self.layout.bar.x
            && p.x < self.layout.bar.right()
            && p.y >= self.layout.bar.y - self.layout.px(16)
            && p.y < self.layout.bar.bottom();
        let pointer = if animate && matches!(h, Some(Hit::Dock(_))) {
            Some(
                ((p.x - self.layout.bar.x) * self.layout.logical_width / self.layout.bar.w
                    - self.layout.dock) as f32,
            )
        } else {
            None
        };
        let subdued =
            self.maximized && !near && !self.open && !self.flyout.visible() && !self.expanded;
        let light = self.motion.lighting(pointer, subdued, animate);
        let menu_animating = self.open
            && self
                .launcher
                .animate(self.menu_mouse, animate && self.geo.zoom);
        self.menu_dirty |= menu_animating;
        let tracking =
            self.motion
                .activity(&self.apps.list()[..self.layout.count], self.open, animate);
        let moving = self.motion.advance(
            if let Some(Hit::Dock(i)) = h {
                Some(i)
            } else {
                None
            },
            self.layout.count,
            animate,
        ) || tracking
            || light
            || (matches!(h, Some(Hit::Tray(_))) && k < 1. && animate);
        let r = self.layout.bar;
        let tray_fading = self.overflow.animate(fonts, r, h == Some(Hit::Tray(0)));
        if self.expanded != self.overflow.visible() {
            self.expanded = self.overflow.visible();
            self.dirty = true
        }
        if self.dirty || moving {
            let b = self.paint_bar(fonts, if moving { 1. - (1. - k).powi(3) } else { 1. });
            if !self.bar.upload(r, &b, 255) {
                self.hide();
                return false;
            }
            self.dirty = moving;
        }
        let host = self.host;
        if self.overflow.failed() {
            self.notify("Значок недоступен · открой трей повторно");
        }
        if !host.is_null() {
            self.bar.above_taskbar(host, r);
        }
        if self.opening || self.closing || (self.open && self.menu_dirty) {
            self.paint_menu(fonts)
        }
        let animating = self.flyout.animate(fonts, r);
        let deck_visible = self.deck.visible();
        self.deck.animate(p, fonts);
        if deck_visible != self.deck.visible() {
            self.dirty = true
        }
        let flight = self
            .flight
            .step(self.apps.list(), r, self.geo.launch && animate);
        if !self.open
            && self.grab.is_none()
            && !self.overflow.visible()
            && !self.flyout.visible()
            && !self.shown_tip
            && !self.deck.visible()
            && self.hov_time.elapsed().as_millis() > 440
        {
            if let Some(label) = h.and_then(|hit| self.label(hit)) {
                let label = label.to_owned();
                if let Some(Hit::Dock(i)) = h {
                    if let Some(app) = i.checked_sub(2).and_then(|i| self.apps.list().get(i)) {
                        if self.preview.show(app, p.x, r, fonts, animate) {
                            self.shown_tip = true;
                        }
                    }
                }
                if !self.shown_tip {
                    let img = art::tip(fonts, &label);
                    let w = self.layout.px(img.width() as i32);
                    let tip = Rect::new(
                        (p.x - w / 2).clamp(r.x, r.right() - w),
                        r.y - self.layout.px(42),
                        w,
                        self.layout.px(36),
                    );
                    let fade = animate;
                    self.tip
                        .upload(tip, &fit_image(img, tip), if fade { 24 } else { 255 });
                    if fade {
                        self.tip.start_fade();
                    }
                    self.tip.place(tip, HWND_TOPMOST);
                    self.shown_tip = true;
                }
            }
        }
        let preview_fade = self.preview.animate(fonts, p);
        let tip_fade = self.tip.fade();
        menu_animating
            || flight
            || preview_fade
            || tip_fade
            || tray_fading
            || animating
            || moving
            || self.slide.is_some()
            || self.opening
            || self.closing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weather_chip_scaled_hit_on_left_monitor() {
        let bar = Rect::new(-1920, 200, 1920, 72);
        let mut layout = Layout::new(bar, 5);
        let p = POINT { x: -1710, y: 230 };
        assert_eq!(layout.hit(p), None);
        layout.show_weather = true;
        assert_eq!(layout.hit(p), Some(Hit::Weather));
        assert_ne!(layout.hit(POINT { x: -1600, y: 230 }), Some(Hit::Weather));
    }
    #[test]
    fn weather_chip_updates_both_monitors_even_if_temperature_matches() {
        let day = serde_json::json!({"low":1,"high":4,"rain":false,"snow":false,"storm":false});
        let mut f: Forecast = serde_json::from_value(serde_json::json!({
            "at":crate::weather::now(),"city":"Казань","slug":"kazan","temp":2,"condition":"Облачно",
            "night":false,"days":[day,day,day]
        }))
        .unwrap();
        let mut chips = [None, None];
        for chip in &mut chips {
            assert!(!sync_weather(chip, false, None, false));
            assert!(sync_weather(chip, true, None, false));
            let empty = chip.as_ref().unwrap();
            assert_eq!(empty.title(), "Погода");
            assert_eq!(empty.url, crate::weather::URL);
            assert!(sync_weather(chip, true, Some(&f), false));
            assert!(!sync_weather(chip, true, Some(&f), true));
        }
        let old_url = f.url();
        let mut next = serde_json::to_value(&f).unwrap();
        next["city"] = "Нижний Новгород".into();
        next["slug"] = "nizhny-novgorod".into();
        f = serde_json::from_value(next).unwrap();
        assert_ne!(old_url, f.url());
        for chip in &mut chips {
            assert!(sync_weather(chip, true, Some(&f), false));
            assert_eq!(chip.as_ref().unwrap().title(), f.city);
            assert_eq!(chip.as_ref().unwrap().url, f.url());
        }
        f.from_cache = true;
        for chip in &mut chips {
            assert!(sync_weather(chip, true, Some(&f), false));
            assert!(chip.as_ref().unwrap().cached);
            assert!(sync_weather(chip, true, None, false));
            assert!(sync_weather(chip, false, None, false));
            assert!(chip.is_none());
        }
    }

    #[test]
    fn progress_updates_do_not_dismiss_tooltips() {
        let old = [dock_apps::test_pin(0)];
        let mut next = old.clone();
        next[0].progress = Some(30);
        next[0].notifications = 2;
        assert!(same_tip(Some(Hit::Dock(2)), &old, &next));
        assert!(same_tip(Some(Hit::Tray(0)), &old, &[]));
        assert!(!same_tip(Some(Hit::Dock(2)), &old, &[]));
        next[0].running = true;
        assert!(!same_tip(Some(Hit::Dock(2)), &old, &next));
        next[0] = dock_apps::test_pin(1);
        assert!(!same_tip(Some(Hit::Dock(2)), &old, &next));
    }
    #[test]
    fn reversing_start_does_not_flash_or_restart_from_zero() {
        for value in [0., 0.17, 0.5, 0.91, 1.] {
            assert_eq!(menu_opacity(value, false, 0.), value);
            assert_eq!(menu_opacity(value, true, 0.), value);
            assert_eq!(menu_opacity(value, false, 1.), 0.);
            assert_eq!(menu_opacity(value, true, 1.), 1.);
            assert!(menu_opacity(value, false, 0.5) <= value);
            assert!(menu_opacity(value, true, 0.5) >= value);
        }
    }
    #[test]
    fn tray_hover_keeps_base_and_replaces_open_state() {
        let fonts = Fonts::load().unwrap();
        let base = art::background(
            1280,
            &fonts,
            Some(&art::WeatherChip::from_forecast(None)),
            false,
        );
        let mut cache = Backdrop {
            base: base.clone(),
            tray: None,
        };
        let paint = |cache: &mut Backdrop, hover: Option<usize>, k: f32, open: bool| {
            cache.compose(1020, &fonts, hover.map(Hit::Tray), k, "РУС", open)
        };
        let idle = paint(&mut cache, None, 1., false);
        let hot = paint(&mut cache, Some(1), 1., false);
        assert_ne!(idle.data(), hot.data());
        let next = paint(&mut cache, Some(2), 0.45, false);
        assert_ne!(next.data(), hot.data());
        assert_eq!(paint(&mut cache, None, 1., false).data(), idle.data());
        assert_ne!(paint(&mut cache, None, 1., true).data(), idle.data());
        assert_eq!(paint(&mut cache, None, 1., false).data(), idle.data());
        assert_eq!(base.data(), cache.base.data());
        for (src, dst) in base
            .data()
            .as_chunks::<5120>()
            .0
            .iter()
            .zip(next.data().as_chunks::<5120>().0)
        {
            assert_eq!(&src[..1020 * 4], &dst[..1020 * 4]);
        }
    }
    #[test]
    #[ignore = "creates only hidden helper windows and reads audio endpoint names"]
    fn outputs_without_taskbar() {
        let _ = register(Some(DefWindowProcW));
        let mut dock = Dock::new();
        dock.outputs();
        assert!(dock.flyout.visible() && !dock.enabled);
        assert!(dock.tick_on(null_mut(), None).is_none());
        dock.outputs();
        assert!(dock.flyout.visible() && !visible(dock.bar.hwnd));
        dock.flyout.verify_output_panel();
        dock.hide();
        assert!(!dock.flyout.visible());
    }
    #[test]
    fn custom_dimensions_keep_hit_regions_aligned() {
        for pitch in [38, 44, 58] {
            for height in [40, 48] {
                for margin in [0, 6, 28] {
                    let geo = Geometry {
                        pitch,
                        height,
                        margin,
                        ..Geometry::default()
                    };
                    for width in [800, 1280, 2560] {
                        let b = Rect::new(0, 900, width, 48);
                        let l = Layout::configured(b, 40, geo);
                        assert!(l.dock + 108 + l.count as i32 * pitch <= l.tray);
                        assert_eq!(l.tray + 254 + margin, width);
                        for i in 0..l.count {
                            let x = l.dock + 98 + pitch * i as i32 + pitch / 2;
                            assert_eq!(l.hit(POINT { x, y: 924 }), Some(Hit::Dock(i + 2)));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn menu_alignment_and_sensor_clearance() {
        for width in [800, 960, 1280, 2560] {
            for side in 0..=2 {
                for scale in [80, 100, 120] {
                    let work = Rect::new(-width, -500, width, 1000);
                    let bar = Rect::new(-width, 500, width, 48);
                    let l = Layout::configured(
                        bar,
                        80,
                        Geometry {
                            side,
                            scale,
                            temps: true,
                            ..Geometry::default()
                        },
                    );
                    let m = l.menu_in(work, 10);
                    assert!(
                        m.x >= work.x
                            && m.y >= work.y
                            && m.right() <= work.right()
                            && m.bottom() == bar.y - 10
                    );
                    match side {
                        1 => assert_eq!(m.x, work.x + 10),
                        2 => assert_eq!(m.right(), work.right() - 10),
                        _ => assert!(((m.x - work.x) - (work.right() - m.right())).abs() <= 1),
                    }
                    let end = l.dock + 108 + l.count as i32 * l.geo.pitch;
                    assert!(end <= l.tray - if l.geo.thermal(width) { 88 } else { 0 });
                }
            }
        }
    }
    #[test]
    fn physical_targets_at_each_windows_scale() {
        for width in [1920, 2560, 3840] {
            for height in [48, 60, 72, 84, 96] {
                let b = Rect::new(0, width * 9 / 16 - height, width, height);
                assert!(Layout::supported(b));
                let l = Layout::new(b, 100);
                let hit = |x: i32| {
                    l.hit(POINT {
                        x: l.px(x),
                        y: b.y + l.px(24),
                    })
                };
                for i in 0..l.count + 2 {
                    assert_eq!(hit(l.dock + 32 + i as i32 * 44), Some(Hit::Dock(i)));
                }
                for (i, x) in [20, 55, 90, 125, 214, 160].into_iter().enumerate() {
                    assert_eq!(hit(l.tray + x), Some(Hit::Tray(i)));
                }
                let m = l.menu();
                assert!(m.y >= 0 && m.bottom() < b.y && m.x >= 0 && m.right() <= width);
                if height == 48 {
                    assert_eq!(m, Rect::new((width - W) / 2, b.y - H - 10, W, H));
                }
                if height == 60 && width == 1920 {
                    assert_eq!((m.w, m.h), (880, 860));
                }
                assert_eq!(
                    menu_point(
                        m,
                        POINT {
                            x: m.right(),
                            y: m.bottom()
                        }
                    ),
                    (W, H)
                );
                assert_eq!(
                    menu_point(
                        m,
                        POINT {
                            x: m.x - 1,
                            y: m.y - 1
                        }
                    ),
                    (-1, -1)
                );
                for (x, y) in [(82, 157), (622, 157), (650, 646), (505, 483)] {
                    let p = POINT {
                        x: m.x + (x * m.w + W - 1) / W,
                        y: m.y + (y * m.h + H - 1) / H,
                    };
                    assert_eq!(menu_point(m, p), (x, y));
                }
            }
        }
        assert!(!Layout::supported(Rect::new(0, 900, 1920, 54)));
    }
    #[test]
    fn dpi_resampling_preserves_opaque_taskbar() {
        for height in [48, 60, 72, 84, 96] {
            let b = Rect::new(0, 1080 - height, 1919, height);
            let mut opaque = Pixmap::new(Layout::width(b) as u32, 48).unwrap();
            opaque.fill(tiny_skia::Color::BLACK);
            let ptr = opaque.data().as_ptr();
            let fit = fit_image(opaque, b);
            assert_eq!(fit.width(), b.w as u32);
            assert_eq!(fit.height(), b.h as u32);
            if height == 48 {
                assert_eq!(fit.data().as_ptr(), ptr);
            }
            assert!(
                fit.data().as_chunks::<4>().0.iter().all(|px| px[3] == 255),
                "height {height}"
            );
        }
    }
    #[test]
    fn hit_targets_and_limits() {
        for w in [800, 920, 1366, 1920, 2560, 3840] {
            let l = Layout::new(Rect::new(0, 900, w, 48), 200);
            assert!(l.dock + 108 + l.count as i32 * 44 <= l.tray);
            assert_eq!(
                l.hit(POINT {
                    x: l.dock + 32,
                    y: 920
                }),
                Some(Hit::Dock(0))
            );
            assert_eq!(
                l.hit(POINT {
                    x: l.dock + 76,
                    y: 920
                }),
                Some(Hit::Dock(1))
            );
            for (i, x) in [20, 55, 90, 125, 214, 160].into_iter().enumerate() {
                assert_eq!(
                    l.hit(POINT {
                        x: l.tray + x,
                        y: 920
                    }),
                    Some(Hit::Tray(i))
                )
            }
            assert_eq!(l.hit(POINT { x: 100, y: 899 }), None);
        }
    }
}

#[test]
#[ignore = "uses the local Windows Start index and pinned shortcuts"]
fn render_local_panel() {
    let fonts = Fonts::load().unwrap();
    let mut apps = Apps::new();
    let mut launcher = Launcher::new();
    launcher.show(false);
    for _ in 0..20 {
        apps.request(38);
        apps.receive(38);
        launcher.tick();
        std::thread::sleep(Duration::from_millis(100));
    }
    let list = apps.list();
    println!(
        "app count {} with icons {}",
        list.len(),
        list.iter().filter(|a| a.icon.is_some()).count()
    );
    assert!(!list.is_empty());
    let l = Layout::new(Rect::new(0, 1392, 2560, 48), list.len());
    let mut bg = art::background(
        2560,
        &fonts,
        Some(&art::WeatherChip {
            city: "Казань".into(),
            condition: "Облачно".into(),
            temp: Some(-7),
            ..art::WeatherChip::from_forecast(None)
        }),
        false,
    );
    part(
        &mut bg,
        &art::dock(&fonts, list, &mut art::Motion::new(), true),
        l.dock,
    );
    part(
        &mut bg,
        &art::tray(&fonts, None, 1., &language(), false),
        l.tray,
    );
    assert!(bg.data().as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    let start = launcher.draw(&fonts, list, None);
    for c in "chrome".chars() {
        launcher.character(c)
    }
    assert!(launcher.tick());
    let search = launcher.draw(&fonts, list, None);
    assert_ne!(start.data(), search.data());
    assert!(launcher.key(27));
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        let dir = std::path::PathBuf::from(dir);
        bg.save_png(dir.join("bar.png")).unwrap();
        start.save_png(dir.join("launcher.png")).unwrap();
        search.save_png(dir.join("search.png")).unwrap();
    }
}

#[test]
#[ignore = "requires interactive primary monitor with stock taskbar"]
fn live_dock() {
    if std::env::var_os("NEON_LIVE_DOCK").is_none() {
        return;
    }
    let _ = register(Some(DefWindowProcW));
    let fonts = Fonts::load().unwrap();
    let mut d = Dock::new();
    let span = d.tick(None).unwrap();
    d.animate(&fonts);
    let l = d.layout;
    assert_eq!(span.w, l.bar.w);
    assert_eq!(
        l.hit(POINT {
            x: 75,
            y: l.bar.y + 22
        }),
        None
    );
    let point = |x| POINT {
        x: l.px(x),
        y: l.bar.y + l.px(22),
    };
    assert!(visible(d.bar.hwnd));
    d.click(d.bar.hwnd, point(l.dock + 32), &fonts);
    assert!(d.open && visible(d.menu.hwnd));
    d.character(d.menu.hwnd, 'a');
    d.key(d.menu.hwnd, 27);
    std::thread::sleep(Duration::from_millis(300));
    d.animate(&fonts);
    assert!(!d.open && !visible(d.menu.hwnd));
    let mut guard = crate::tray_guard::Guard::default();
    guard.sync(d.handle());

    let mut misses = 0;
    let mut samples = 0;
    for open in [true, false, true, false, true, false] {
        d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
        let start = Instant::now();
        let mut frame = Instant::now();
        let mut poll = frame;
        let overflow = || visible(find("TopLevelWindowForOverflowXamlIsland"));
        while start.elapsed() < Duration::from_secs(2) {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if poll.elapsed() >= Duration::from_millis(40) {
                d.tick(None);
                poll = Instant::now();
            }
            if frame.elapsed() >= Duration::from_millis(10) {
                d.animate(&fonts);
                frame = Instant::now();
            }
            samples += 1;
            if [l.tray + 26, l.dock + 32, l.logical_width - 35]
                .iter()
                .any(|&x| unsafe { WindowFromPoint(point(x)) } != d.bar.hwnd)
            {
                misses += 1;
                let who = unsafe { WindowFromPoint(point(l.tray + 26)) };
                println!(
                    "overlap at {}ms tray target shell={} dock={} popup={}",
                    start.elapsed().as_millis(),
                    who == find("Shell_TrayWnd"),
                    who == d.bar.hwnd,
                    overflow()
                );
            }
            assert!(!overflow(), "Explorer popup appeared");
            if start.elapsed() >= Duration::from_millis(450) && d.overflow.visible() == open {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(d.overflow.visible(), open);
        assert_eq!(d.overflow.on_screen(), open);
    }
    for _ in 0..20 {
        d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
        d.animate(&fonts);
        assert!(!visible(find("TopLevelWindowForOverflowXamlIsland")));
    }
    assert!(!d.overflow.visible() && !d.overflow.on_screen());
    // Switch between real taskbars and exercise outside clicks and Escape.
    let mut other = Others::default();
    other.sync(true, true, None);
    let mut tested = 0;
    for d2 in &other.bars {
        println!(
            "secondary host {:?} bounds {:?} visible {} enabled {}",
            d2.host,
            bounds(d2.host),
            visible(d2.host),
            d2.enabled
        );
    }
    if !other.has_active() {
        println!("No active secondary Windows taskbar, testing off-screen at 150% DPI");
        let mut test = Dock::for_monitor(true);
        test.enabled = true;
        test.layout = Layout::new(Rect::new(-12000, -12000, 1920, 72), 0);
        other.bars.push(test);
    }
    for secondary in other.bars.iter_mut().filter(|v| v.enabled) {
        secondary.animate(&fonts);
        let l2 = secondary.layout;
        let arrow = POINT {
            x: l2.bar.x + l2.px(l2.tray + 20),
            y: l2.bar.y + l2.px(24),
        };
        assert_eq!(l2.hit(arrow), Some(Hit::Tray(0)));
        d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
        d.animate(&fonts);
        assert!(d.overflow.visible());
        d.tray_press(secondary.handle(), arrow, false);
        secondary.tray_press(secondary.handle(), arrow, false);
        secondary.click(secondary.handle(), arrow, &fonts);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(330) {
            secondary.animate(&fonts);
            assert!(!visible(find("TopLevelWindowForOverflowXamlIsland")));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!d.overflow.on_screen() && !d.overflow.visible());
        assert!(secondary.overflow.on_screen());
        secondary.overflow.key(27);
        assert!(!secondary.overflow.on_screen());
        tested += 1;
    }
    println!("secondary docks checked: {tested}");
    println!("overlap samples: {misses}/{samples}");
    assert_eq!(misses, 0);
    d.hide();
    assert!(!visible(d.bar.hwnd));
}

fn drop_bar(secondary: bool) -> Layer {
    let b = Layer::new(
        if secondary {
            "Neon · Дополнительный док"
        } else {
            "Neon · Док"
        },
        true,
    );
    unsafe {
        windows_sys::Win32::UI::Shell::DragAcceptFiles(b.hwnd, 1);
    }
    b
}
impl Dock {
    pub fn files(&mut self, h: HWND, p: POINT, files: Vec<std::path::PathBuf>) {
        if self.is_menu(h) && self.open && files.iter().all(|p| p.is_dir()) {
            self.launcher.add_favorites(files);
            return;
        }
        if let Some(app) = self.slot(h, p).and_then(|i| self.apps.list().get(i)) {
            if self.pending_drop.is_some() {
                self.notify("Предыдущий файл ещё открывается");
                return;
            }
            self.pending_drop = app.open_files(files);
            if self.pending_drop.is_none() {
                self.notify("Выберите документы одного типа и подходящее приложение")
            }
        }
    }
}
#[derive(Default)]
pub struct Others {
    effects: bool,
    geo: Geometry,
    bars: Vec<Dock>,
    check: Option<Instant>,
}
impl Others {
    pub fn configure(&mut self, cfg: &crate::config::Settings) {
        self.geo = Geometry::from_cfg(cfg);
        self.effects = cfg.dock_effects;
    }
    pub fn sync(&mut self, active: bool, acrylic: bool, weather: Option<&Forecast>) {
        if !active {
            self.bars.clear();
            self.check = None;
            return;
        }
        if self
            .check
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(300))
        {
            self.check = Some(Instant::now());
            let mut hosts = vec![];
            let mut h = null_mut();
            loop {
                h = unsafe { FindWindowExW(null_mut(), h, w!("Shell_SecondaryTrayWnd"), null()) };
                if h.is_null() || hosts.contains(&h) {
                    break;
                }
                hosts.push(h);
                if !self.bars.iter().any(|d| d.host == h) {
                    let mut d = Dock::for_monitor(true);
                    d.host = h;
                    self.bars.push(d)
                }
            }
            // Creating windows may reorder the top-level list during enumeration.
            self.bars.retain(|d| {
                hosts.contains(&d.host)
                    || unsafe {
                        let mut name = [0u16; 64];
                        let n = GetClassNameW(d.host, name.as_mut_ptr(), 64);
                        n > 0
                            && name[..n as usize]
                                .iter()
                                .copied()
                                .eq("Shell_SecondaryTrayWnd".encode_utf16())
                    }
            });
        }
        for d in &mut self.bars {
            d.effects = self.effects;
            d.geo = self.geo;
            d.acrylic = acrylic;
            d.tick_on(d.host, weather);
        }
    }
    pub fn rescan(&mut self) {
        self.check = None;
    }
    pub fn has_active(&self) -> bool {
        self.bars.iter().any(|d| d.enabled)
    }
    pub fn route<'a>(&'a mut self, h: HWND, primary: &'a mut Dock) -> &'a mut Dock {
        self.bars
            .iter_mut()
            .find(|d| {
                d.is_bar(h)
                    || d.is_menu(h)
                    || d.flyout.owns(h)
                    || d.overflow.owns(h)
                    || d.preview.owns(h)
                    || d.deck.owns(h)
            })
            .unwrap_or(primary)
    }
    pub fn each(&mut self, mut f: impl FnMut(&mut Dock)) {
        for d in &mut self.bars {
            f(d)
        }
    }
    pub fn animate(&mut self, fonts: &Fonts) -> bool {
        let mut result = false;
        self.each(|d| result |= d.animate(fonts));
        result
    }
}
#[test]
fn secondary_above_left() {
    let b = Rect::new(-1920, -48, 1920, 48);
    let l = Layout::new(b, 5);
    assert_eq!(
        l.hit(POINT {
            x: b.x + l.dock + 30,
            y: -24
        }),
        Some(Hit::Dock(0))
    );
    assert_eq!(l.hit(POINT { x: 20, y: -24 }), None);
}
