// Explorer keeps the work area, task switching, system tray and native Win key.
// Never hide, resize or clip Explorer in custom mode.
mod flyout;
pub use flyout::mixer::{
    bridge::{GameAudio, MixFeed},
    Row as MixRow,
};
mod deck;
mod flight;
mod gallery;
mod input;
mod layout;
mod monitors;
pub(crate) mod preview;
mod raster;
mod render;
mod sync;
#[cfg(test)]
mod tests;

use crate::{
    config::Rect,
    dock_apps::{self, Apps},
    dock_draw as art,
    draw::{self, Fonts},
    launcher::{Launcher, H, W},
    layer::*,
    weather::Forecast,
};
use layout::{menu_point, Geometry, Layout};
pub use monitors::Others;
pub(crate) use render::fit_image;
use render::Backdrop;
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
pub struct Dock {
    host: HWND,
    host_pid: u32,
    pub acrylic: bool,
    glass: crate::glass::Glass,
    bar: Layer,
    raster: raster::BarRaster,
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
    released_since: Option<Instant>,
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
            raster: Default::default(),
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
            released_since: None,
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
            crate::power::power_action(action);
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
        self.raster = Default::default();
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
        self.closing = self.menu_from > 0. && self.effects && crate::motion::animations_enabled();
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
        self.opening = self.menu_from < 1. && self.effects && crate::motion::animations_enabled();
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
