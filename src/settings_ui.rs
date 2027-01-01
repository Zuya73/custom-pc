//! One native, keyboard-accessible control surface. Drawing and hit testing use
//! the same row model, so switching panel modes cannot leave invisible targets.
use crate::{
    config::{PanelMode, Rect, Settings, CARD_IDS, FRAME_RATES, SCALES, SCENES},
    draw::{
        circle, edge, fill, gradient, line, round, solid, text, Fonts, Ink, ICE, LILAC, PALE, PINK,
        WHITE,
    },
    layer::{area, cursor, Layer},
    palette::THEMES,
};
use neon_core::desktop::CARDS;
use std::time::{Duration, Instant};
const PREVIEW_FRAME: Duration = Duration::from_nanos(1_000_000_000 / 30);
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

mod city_dialog;
mod composition;
mod effect_sample;
mod geometry;
mod input;
mod inspector;
mod journal;
mod layout_editor;
mod model;
mod new_settings;
mod panel_sample;
mod render;
mod session;
mod studio;
#[cfg(test)]
mod tests;
mod theme_file;
mod tools;
mod wallpapers;

use geometry::{bounds, fit_image, hit, local, refit, Hit};
#[cfg(test)]
use model::rows;
use model::{rows_for, Action, Control, Row, BASE_ORDER, NAV, ORDER, PER_PAGE, STYLES};
use render::{label, tile};
use session::{cycle, Session};

const W: i32 = 1190;
const H: i32 = 602;
const MUTED: Ink = [184, 170, 208, 255];

/// Requests handled by the application after the current input event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    BindWallpaper,
    BindGame,
    Unbind,
    Bench,
    ClearNow,
    SaveWindows,
    RestoreWindows,
    LockArt,
    FolderThemes,
    CheckUpdates,
    InstallUpdate,
}
pub(crate) fn capture_layout(s: &Settings, area: Rect) -> Vec<u8> {
    serde_json::to_vec(&composition::Layout::capture(s, area)).unwrap_or_default()
}
pub(crate) fn apply_layout(s: &Settings, area: Rect, bytes: &[u8]) -> Option<Settings> {
    composition::Layout::read(bytes)?.apply(s, area)
}
pub(crate) fn choose_game() -> Option<String> {
    theme_file::choose_path(std::ptr::null_mut(), false, true, false, false)
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Diagnostics {
    temperatures: [Option<i32>; 3],
    cpu_source: Option<crate::metrics::CpuTemperatureSource>,
    audio: bool,
    weather: bool,
}

/// Per-window state shared by input, drawing and the inspector.
struct View {
    warning: Option<&'static str>,
    wallpapers: wallpapers::Browser,
    search: tools::Search,
    nav: usize,
    compare: Option<i32>,
    split_drag: bool,
    slider: Option<tools::Slider>,
    phase: f32,
    pulse: Instant,
    next_preview: Option<Instant>,
    wake: Instant,
    cache: inspector::Cache,
    backdrop: render::Backdrop,
    usage: layout_editor::Usage,
    diag: Diagnostics,
    update: crate::updates::Status,
    session: Session,
    tab: usize,
    focus: Option<usize>,
    halo: Option<(i32, i32)>,
    halo_time: Instant,
    hover: Option<Hit>,
    selected: usize,
    page: usize,
}
impl View {
    fn new(cfg: &Settings) -> Self {
        Self {
            warning: None,
            wallpapers: Default::default(),
            search: Default::default(),
            nav: 0,
            compare: None,
            split_drag: false,
            slider: None,
            phase: 0.,
            pulse: Instant::now(),
            next_preview: None,
            wake: Instant::now(),
            cache: Default::default(),
            backdrop: Default::default(),
            usage: Default::default(),
            diag: Diagnostics::default(),
            update: Default::default(),
            session: Session::new(cfg),
            tab: 0,
            focus: None,
            halo: None,
            halo_time: Instant::now(),
            hover: None,
            selected: 0,
            page: 0,
        }
    }
    fn select(&mut self, tab: usize) {
        self.session.editor.cancel();
        self.wallpapers.unfocus();
        self.slider = None;
        let position = ORDER.iter().position(|t| *t == tab).unwrap_or_default();
        let tab = ORDER[position];
        self.nav = position / PER_PAGE;
        self.tab = tab;
        if tab == 31 {
            self.compare = None;
            self.session.log.page = 0;
        }
        self.selected = usize::from(tab == 2);
        self.page = 0;
        self.hover = None;
        match tab {
            2 => self.session.card = 0,
            10 => self.session.card = 4,
            13 => self.session.card = 10,
            19 => self.session.card = 16,
            _ => {}
        }
        self.focus = None;
        self.session.clear();
    }
}

/// Owns the native settings surface and its lifetime.
pub(crate) struct Center {
    warning: Option<&'static str>,
    trying: bool,
    frames: layout_editor::Frames,
    window: Layer,
    rect: Rect,
    view: Option<View>,
    last: Option<Settings>,
    displayed: Vec<Row>,
    opened: Instant,
    opening: bool,
    alpha: u8,
    drag: Option<(i32, i32)>,
}
impl Center {
    pub(crate) fn new() -> Self {
        let window = Layer::new("Neon Tokyo · Настройки", true);
        unsafe {
            SetWindowLongPtrW(window.hwnd, GWLP_USERDATA, 1);
            let style = GetWindowLongPtrW(window.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                window.hwnd,
                GWL_EXSTYLE,
                (style & !((WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize))
                    | WS_EX_APPWINDOW as isize,
            );
        }
        Self {
            window,
            warning: None,
            trying: false,
            frames: Default::default(),
            rect: Rect::default(),
            view: None,
            last: None,
            displayed: Vec::new(),
            opened: Instant::now(),
            opening: false,
            alpha: 255,
            drag: None,
        }
    }
    pub(crate) fn invalidate(&mut self) {
        if let Some(view) = self.view.as_mut() {
            view.backdrop = Default::default();
        }
        self.last = None;
    }
    pub(crate) fn settings_warning(&mut self, warning: Option<&'static str>) {
        self.warning = warning;
        if let Some(v) = self.view.as_mut() {
            if v.warning != warning {
                v.warning = warning;
                self.last = None;
            }
        }
    }
    pub(crate) fn update_status(&mut self, status: &crate::updates::Status) {
        if let Some(v) = self.view.as_mut() {
            if v.update != *status {
                v.update.clone_from(status);
                if v.tab == 8 {
                    self.last = None;
                }
            }
        }
    }
    pub(crate) fn show_weather(&mut self, cfg: &Settings, f: &Fonts) {
        self.show(cfg, f);
        if let Some(v) = self.view.as_mut() {
            if v.session.dialog.is_some() {
                return;
            }
            v.search.open = false;
            v.session.server = None;
            v.select(2);
            v.session.card = 2;
            let list = rows_for(2, cfg, v.session.slot, 2);
            if let Some(i) = list.iter().position(|row| row.1 == Action::City) {
                v.inspect(&list, i);
            }
            v.session.city = Some(city_dialog::Editor::new(&cfg.weather_city));
            self.last = None;
        }
        self.redraw(cfg, f);
    }
    pub(crate) fn show_updates(
        &mut self,
        cfg: &Settings,
        f: &Fonts,
        status: &crate::updates::Status,
    ) {
        self.show(cfg, f);
        if let Some(v) = self.view.as_mut() {
            v.select(8);
            v.update.clone_from(status);
        }
        self.redraw(cfg, f);
    }
    pub(crate) fn diagnostics(
        &mut self,
        temperatures: [Option<i32>; 3],
        cpu_source: Option<crate::metrics::CpuTemperatureSource>,
        audio: bool,
        weather: bool,
    ) {
        if let Some(v) = self.view.as_mut() {
            let diag = Diagnostics {
                temperatures,
                cpu_source,
                audio,
                weather,
            };
            if v.diag != diag && v.tab == 6 {
                self.last = None;
            }
            v.diag = diag;
        }
    }
    pub(crate) fn take_command(&mut self) -> Option<Command> {
        self.view.as_mut()?.session.command.take()
    }
    pub(crate) fn frame(&mut self, ms: f32) {
        self.frames.sample(ms);
    }
    pub(crate) fn poll(&mut self, cfg: &mut Settings) -> bool {
        use theme_file::Reply;
        let Some(v) = self.view.as_mut() else {
            return false;
        };
        if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } >= 0 {
            v.split_drag = false;
            if let Some(drag) = v.slider.take() {
                self.last = None;
                if drag.commit(cfg, &mut v.session, area()) {
                    return true;
                }
            }
        }
        if v.tab == 6 && !v.search.open && v.usage.update() {
            self.last = None;
        }
        if v.tab == 15
            && v.session.editor.dragging()
            && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } >= 0
        {
            self.last = None;
            let (x, y) = local(self.rect, cursor());
            let old = cfg.clone();
            let changed = v.session.editor.finish(cfg, x, y);
            if changed {
                v.session.remember(old, cfg);
            }
            return changed;
        }
        let Some(dialog) = v.session.dialog.as_ref() else {
            return false;
        };
        let reply = match dialog.try_recv() {
            Ok(reply) => reply,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => Reply::Status("Диалог недоступен"),
        };
        v.session.dialog = None;
        self.last = None;
        let previous = cfg.clone();
        let changed = match reply {
            Reply::Font(path) => {
                cfg.font_file = path;
                v.session.message = "Локальный шрифт выбран";
                true
            }
            Reply::Paint(6, rgb) => {
                studio::recolor(cfg, v.session.point, rgb);
                true
            }
            Reply::Paint(7, rgb) => {
                cfg.widget_accent[v.session.card] = Some(rgb);
                true
            }
            Reply::Paint(target, rgb) => new_settings::paint_color(cfg, target, rgb),
            Reply::Status(msg) => {
                v.session.message = msg;
                false
            }
            Reply::Game(path, options) => {
                let changed = cfg.set_game(&path, options);
                v.session.message = match (changed, options.is_some()) {
                    (true, true) => "HUD и режим сохранены для выбранной игры",
                    (true, false) => "Профиль игры удалён",
                    (false, true) => "Не удалось сохранить профиль",
                    (false, false) => "Для этой игры профиль не найден",
                };
                changed
            }
            Reply::Bind(path) => {
                cfg.bind_scene(path);
                v.session.message = "Приложение привязано · автосцены включены";
                true
            }
            Reply::Color(rgb) => {
                cfg.gradient.clear();
                cfg.theme_override = false;
                cfg.custom_color = rgb;
                cfg.accent = 5;
                v.session.message = "Цвет применён";
                true
            }
            Reply::Layout(layout) => {
                if let Some(next) = layout.apply(cfg, area()) {
                    *cfg = next;
                    v.session.message = "Композиция применена · Ctrl+Z для отмены";
                    true
                } else {
                    v.session.message = "Неверный формат композиции";
                    false
                }
            }
            Reply::Import(theme) => {
                theme.apply(cfg);
                v.session.message = "Тема применена";
                true
            }
        };
        if changed {
            v.session.remember(previous, cfg);
        }
        changed
    }
    pub(crate) fn owns(&self, h: HWND) -> bool {
        h == self.window.hwnd
    }
    pub(crate) fn hide(&mut self) {
        self.trying = false;
        self.window.hide();
        self.view = None;
        self.last = None;
        self.drag = None;
    }
    pub(crate) fn reposition(&mut self) {
        if let Some(view) = self.view.as_mut() {
            // Cancel drafts in the old coordinate space, retain the current page.
            self.drag = None;
            view.slider = None;
            view.split_drag = false;
            view.session.editor.cancel();
            self.rect = refit(self.rect, area());
            self.last = None;
        }
    }
    pub(crate) fn show(&mut self, cfg: &Settings, f: &Fonts) {
        if self.view.is_none() {
            let a = area();
            self.rect = bounds(a);
            let mut view = View::new(cfg);
            view.warning = self.warning;
            view.session.owner = self.window.hwnd;
            self.view = Some(view);
            self.opened = Instant::now();
            self.opening = cfg.animations && crate::motion::animations_enabled();
            self.alpha = if self.opening { 64 } else { 255 };
        }
        self.redraw(cfg, f);
        self.window.place(self.rect, HWND_NOTOPMOST);
        unsafe {
            SetForegroundWindow(self.window.hwnd);
            SetFocus(self.window.hwnd);
        }
    }
    fn redraw(&mut self, cfg: &Settings, f: &Fonts) {
        if let Some(view) = self.view.as_ref() {
            let show = view.slider.as_ref().map_or(cfg, |d| &d.draft);
            self.displayed = rows_for(view.tab, show, view.session.slot, view.session.card);
            if view.tab == 33 {
                let n = if show.gradient.is_empty() {
                    3
                } else {
                    show.gradient.len()
                };
                self.displayed[0].2 =
                    Control::Step(format!("{} / {}", (view.session.point + 1).min(n), n));
            }
            let mut img = if view.slider.is_some() {
                crate::palette::preview(show, || view.draw(show, f, &self.displayed))
            } else {
                view.draw(cfg, f, &self.displayed)
            };
            if view.tab == 6 && !view.search.open {
                self.frames.draw(&mut img, f, cfg.fps);
            }
            let img = fit_image(img, self.rect);
            self.window.upload(self.rect, &img, self.alpha);
            if self.last.as_ref() != Some(cfg) {
                self.last = Some(cfg.clone());
            }
        }
    }
    // A live preview needs its own wakeup between idle polls. Don't run the
    // whole shell at the monitor's refresh rate just to update one preview.
    pub(crate) fn preview_delay(&self) -> Option<Duration> {
        let next = self.view.as_ref()?.next_preview?;
        Some(
            next.saturating_duration_since(Instant::now())
                .max(Duration::from_micros(250)),
        )
    }
    pub(crate) fn tick(&mut self, cfg: &Settings, f: &Fonts) -> bool {
        let Some(v) = self.view.as_mut() else {
            return false;
        };
        v.next_preview = None;
        if self.trying {
            if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0 {
                return true;
            }
            self.trying = false;
            self.window.present(self.rect, self.alpha);
            self.last = None;
        }
        if v.tab == wallpapers::TAB && v.wallpapers.poll() {
            self.last = None;
        }
        if v.tab == 31 && v.session.log.refresh() {
            self.last = None;
        }
        if v.tab == 15 && crate::backdrop::poll(cfg.wallpaper_preview) {
            self.last = None;
        }
        let p = cursor();
        let (x, y) = local(self.rect, p);
        if v.session.city.is_none()
            && v.session.server.is_none()
            && !v.search.open
            && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0
        {
            if let Some(drag) = v.slider.as_mut() {
                if drag.motion(cfg, x, area()) || self.last.is_none() {
                    self.redraw(cfg, f);
                }
                return true;
            }
            if v.split_drag {
                let next = Some((x - 756).clamp(0, 412));
                if v.compare != next || self.last.is_none() {
                    v.compare = next;
                    self.redraw(cfg, f);
                }
                return true;
            }
            if v.tab == 15
                && (v.session.editor.dragging()
                    || (layout_editor::contains(x, y)
                        && unsafe { WindowFromPoint(p) } == self.window.hwnd))
            {
                if v.session.editor.motion(cfg, x, y) {
                    self.redraw(cfg, f);
                }
                return true;
            }
            if let Some((x, y)) = self.drag {
                if (p.x - x, p.y - y) != (self.rect.x, self.rect.y) {
                    let next = Rect::new(p.x - x, p.y - y, self.rect.w, self.rect.h).fit(area());
                    if next != self.rect {
                        self.rect = next;
                        self.alpha = 255;
                        self.window.present(next, self.alpha);
                        self.opening = false;
                    }
                }
                return true;
            }
            if (0..W - 55).contains(&x)
                && (0..74).contains(&y)
                && !v.wallpapers.dragging()
                && hit(x, y, &[]).is_none()
                && unsafe { WindowFromPoint(p) } == self.window.hwnd
            {
                self.drag = Some((p.x - self.rect.x, p.y - self.rect.y));
                return true;
            }
        } else {
            self.drag = None
        }
        let mut repaint = false;
        if v.tab == wallpapers::TAB {
            // Sample the pointer first so the effects and thumb share the same draft.
            let active = !v.search.open && unsafe { GetForegroundWindow() } == self.window.hwnd;
            let held = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0;
            let moved = v.wallpapers.motion(x, y, held, active);
            repaint = v.wallpapers.animate(active && cfg.animations) || moved;
            v.next_preview = v.wallpapers.next_frame;
        }
        let hot = if v.session.city.is_some()
            || v.search.open
            || unsafe { GetForegroundWindow() } != self.window.hwnd
        {
            None
        } else {
            v.pick(cfg, &self.displayed, x, y)
        };
        if v.halo_time.elapsed().as_millis() >= 33 {
            let point = (cfg.halo > 0
                && cfg.animations
                && !v.search.open
                && (0..W).contains(&x)
                && (0..H).contains(&y)
                && unsafe { GetForegroundWindow() } == self.window.hwnd
                && crate::motion::animations_enabled())
            .then_some((x, y));
            if point != v.halo {
                v.halo = point;
                repaint = true;
            }
            v.halo_time = Instant::now();
        }
        if hot != v.hover {
            v.wake = Instant::now();
        }
        if v.session.city.is_none()
            && !v.search.open
            && cfg.animations
            && v.wake.elapsed().as_secs() < 8
            && unsafe { GetForegroundWindow() } == self.window.hwnd
            && v.animates(cfg, &self.displayed)
            && crate::motion::animations_enabled()
        {
            if v.pulse.elapsed() >= PREVIEW_FRAME {
                v.phase += v.pulse.elapsed().as_secs_f32().min(0.10);
                v.pulse = Instant::now();
                repaint = true;
            }
            let next = v.pulse + PREVIEW_FRAME;
            v.next_preview = Some(v.next_preview.unwrap_or(next).min(next));
        }
        if repaint || hot != v.hover || self.last.as_ref() != Some(cfg) {
            v.hover = hot;
            self.redraw(cfg, f);
        }
        if self.opening {
            let t = crate::motion::fraction(self.opened.elapsed().as_secs_f32() / 0.16);
            let alpha = 255 - (191. * (1. - t)) as u8;
            if self.alpha != alpha {
                self.alpha = alpha;
                self.window.present(self.rect, alpha);
            }
            self.opening = alpha < 255;
        }
        self.opening || self.view.as_ref().is_some_and(|v| v.wallpapers.dragging())
    }
}
