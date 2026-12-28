// Explorer keeps the work area, task switching, system tray and native Win key.
// Never hide, resize or clip Explorer in custom mode.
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
}
#[derive(Clone, Copy, Default)]
struct Layout {
    bar: Rect,
    dock: i32,
    count: usize,
    tray: i32,
    show_weather: bool,
}
impl Layout {
    fn limit(w: i32) -> usize {
        ((w - 2 * 270 - 108) / 44).clamp(1, 40) as usize
    }
    fn new(bar: Rect, count: usize) -> Self {
        let count = count.min(Self::limit(bar.w));
        Self {
            bar,
            count,
            dock: (bar.w - 108 - count as i32 * 44) / 2,
            tray: bar.w - 260,
            show_weather: false,
        }
    }
    fn hit(&self, p: POINT) -> Option<Hit> {
        let x = p.x - self.bar.x;
        if p.y < self.bar.y || p.y >= self.bar.bottom() || x < 0 || x >= self.bar.w {
            return None;
        }
        if self.show_weather && self.bar.w >= 920 && x < 200 {
            return Some(Hit::Weather);
        }
        if x >= self.tray && x < self.tray + 254 {
            return Some(Hit::Tray(match x - self.tray {
                0..=46 => 0,
                47..=87 => 1,
                88..=128 => 2,
                129..=169 => 3,
                _ => 4,
            }));
        }
        let offset = x - self.dock - 10;
        (offset >= 0 && offset < 44 * (2 + self.count as i32))
            .then_some(Hit::Dock((offset.max(0) / 44) as usize))
    }
    fn menu(self) -> Rect {
        Rect::new(self.bar.x + (self.bar.w - W) / 2, self.bar.y - H - 10, W, H)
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
pub struct Dock {
    bar: Layer,
    menu: Layer,
    tip: Layer,
    apps: Apps,
    launcher: Launcher,
    layout: Layout,
    slide: Option<(Instant, i32, i32)>,
    enabled: bool,
    dirty: bool,
    open: bool,
    menu_dirty: bool,
    hover: Option<Hit>,
    hov_time: Instant,
    shown_tip: bool,
    changed: Instant,
    polled: Instant,
    menu_mouse: Option<(i32, i32)>,
    opening: bool,
    closing: bool,
    weather: Option<(i32, String)>,
    minute: chrono::NaiveDateTime,
}
impl Dock {
    pub fn new() -> Self {
        let now = Instant::now();
        let menu = Layer::new("Neon · Приложения", true);
        unsafe {
            SetWindowLongPtrW(menu.hwnd, GWLP_USERDATA, 1);
            let style = GetWindowLongPtrW(menu.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(menu.hwnd, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE as isize));
        }
        Self {
            bar: Layer::new("Neon · Док", true),
            menu,
            tip: Layer::new("Neon · Метка", false),
            apps: Apps::new(),
            launcher: Launcher::new(),
            layout: Layout::default(),
            slide: None,
            enabled: false,
            dirty: true,
            open: false,
            menu_dirty: true,
            hover: None,
            hov_time: now,
            shown_tip: false,
            changed: now,
            polled: now - Duration::from_secs(1),
            menu_mouse: None,
            opening: false,
            closing: false,
            weather: None,
            minute: draw::local(),
        }
    }
    pub fn hide(&mut self) {
        self.enabled = false;
        self.slide = None;
        self.open = false;
        self.opening = false;
        self.closing = false;
        self.menu.hide();
        self.bar.hide();
        self.tip.hide();
        self.shown_tip = false;
        self.hover = None;
    }
    pub fn is_menu(&self, h: HWND) -> bool {
        h == self.menu.hwnd
    }
    pub fn is_bar(&self, h: HWND) -> bool {
        h == self.bar.hwnd
    }
    fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        self.opening = false;
        self.dirty = true;
        self.changed = Instant::now();
        self.closing = crate::ui::animations_enabled();
        if !self.closing {
            self.menu.hide()
        }
    }
    pub fn toggle(&mut self, search: bool, fonts: &Fonts) {
        if !self.enabled {
            return;
        }
        if self.open && !search {
            self.close();
            return;
        }
        self.launcher.tick();
        self.launcher.show(search);
        self.open = true;
        self.closing = false;
        self.menu_dirty = true;
        self.changed = Instant::now();
        self.opening = crate::ui::animations_enabled();
        self.tip.hide();
        self.shown_tip = false;
        self.dirty = true;
        self.paint_menu(fonts);
        unsafe {
            SetForegroundWindow(self.menu.hwnd);
            SetFocus(self.menu.hwnd);
        }
    }
    pub fn key(&mut self, h: HWND, key: u32) {
        if self.open && self.is_menu(h) && self.launcher.key(key) {
            self.close()
        }
    }
    pub fn character(&mut self, h: HWND, ch: char) {
        if self.open && self.is_menu(h) && !ch.is_control() {
            self.launcher.character(ch)
        }
    }
    pub fn click(&mut self, h: HWND, p: POINT, fonts: &Fonts) {
        if self.is_menu(h) && self.open {
            let r = bounds(h).unwrap_or(self.layout.menu());
            if self.launcher.click(p.x - r.x, p.y - r.y, self.apps.list()) {
                self.close()
            }
            self.menu_dirty = true;
            return;
        }
        if !self.is_bar(h) || !self.enabled {
            return;
        }
        let hit = self.layout.hit(p);
        if let Some(Hit::Dock(i @ 0..=1)) = hit {
            self.toggle(i == 1, fonts);
            return;
        }
        self.close();
        match hit {
            Some(Hit::Weather) => open(crate::weather::URL),
            Some(Hit::Dock(i)) => {
                if let Some(app) = self.apps.list().get(i - 2) {
                    dock_apps::activate(app)
                }
            }
            Some(Hit::Tray(0)) => {
                std::thread::spawn(toggle_overflow);
                self.tip.hide();
                self.shown_tip = false;
            }
            Some(Hit::Tray(1)) => open("ms-availablenetworks:"),
            Some(Hit::Tray(2)) => hotkey(&[VK_LWIN, VK_A]),
            Some(Hit::Tray(3)) => hotkey(&[VK_LWIN, VK_N]),
            Some(Hit::Tray(4)) => hotkey(&[VK_LWIN, VK_MENU, VK_D]),
            _ => {}
        }
    }
    pub fn context(&mut self, h: HWND) -> bool {
        if !self.is_bar(h) {
            return false;
        }
        self.close();
        self.tip.hide();
        self.shown_tip = false;
        if let Some(Hit::Dock(i)) = self.layout.hit(cursor()) {
            if i >= 2 {
                if let Some(app) = self.apps.list().get(i - 2) {
                    dock_apps::context(app, h);
                    return true;
                }
            }
        }
        false
    }
    fn label(&self, h: Hit) -> Option<&str> {
        match h {
            Hit::Weather => Some("Яндекс Погода"),
            Hit::Dock(0) => Some("Пуск"),
            Hit::Dock(1) => Some("Поиск приложений"),
            Hit::Dock(i) => self.apps.list().get(i - 2).map(|a| a.name.as_str()),
            Hit::Tray(i) => Some(
                [
                    "Скрытые значки",
                    "Сети Wi-Fi",
                    "Звук и быстрые настройки",
                    "Уведомления",
                    "Календарь",
                ][i],
            ),
        }
    }
    fn paint_menu(&mut self, fonts: &Fonts) {
        let mut r = self.layout.menu();
        let progress = (self.changed.elapsed().as_secs_f32() / 0.18).min(1.);
        let amount = if self.opening {
            1. - (1. - progress).powi(3)
        } else if self.closing {
            1. - progress * progress
        } else {
            1.
        };
        if self.closing && progress >= 1. {
            self.menu.hide();
            self.closing = false;
            return;
        }
        if progress >= 1. {
            self.opening = false
        }
        r.y += ((1. - amount) * 10.) as i32;
        let alpha = (amount * 255.).max(1.) as u8;
        if self.menu_dirty && self.open {
            let img = self.launcher.draw(fonts, self.apps.list(), self.menu_mouse);
            self.menu.upload(r, &img, alpha);
            self.menu_dirty = false;
        } else {
            self.menu.present(r, alpha);
        }
        self.menu.place(r, HWND_TOPMOST);
    }
    fn paint_bar(&self, fonts: &Fonts, progress: f32) -> Pixmap {
        let l = self.layout;
        let mut bg = art::background(
            l.bar.w,
            fonts,
            self.weather.as_ref().map(|(n, s)| (*n, s.as_str())),
            self.hover == Some(Hit::Weather),
        );
        let d = art::dock(
            fonts,
            &self.apps.list()[..l.count],
            match self.hover {
                Some(Hit::Dock(i)) => Some(i),
                _ => None,
            },
            progress,
            self.open,
        );
        part(&mut bg, &d, l.dock);
        let t = art::tray(
            fonts,
            match self.hover {
                Some(Hit::Tray(i)) => Some(i),
                _ => None,
            },
            progress,
        );
        part(&mut bg, &t, l.tray);
        bg
    }
    pub fn tick(&mut self, forecast: Option<&Forecast>) -> Option<Rect> {
        let shell = find("Shell_TrayWnd");
        let active = unsafe { GetForegroundWindow() };
        let Some(bar) = bounds(shell).filter(|r| {
            visible(shell)
                && r.x == 0
                && r.w == screen().w
                && r.bottom() == screen().h
                && r.h == 48
                && r.w >= 800
                && r.y >= H + 10
                && !crate::shell::fullscreen(active)
        }) else {
            self.hide();
            return None;
        };
        let n = Instant::now();
        let reset = !self.enabled || self.layout.bar != bar;
        if reset {
            self.enabled = true;
            self.dirty = true;
            self.menu_dirty = true;
        }
        if n >= self.polled {
            self.polled = n + Duration::from_millis(240);
            if self.apps.tick(Layout::limit(bar.w)) {
                self.dirty = true;
                self.menu_dirty = true;
                self.shown_tip = false;
                self.tip.hide()
            }
            let weather = forecast.map(|f| (f.temp, f.condition.clone()));
            let minute = draw::local();
            if weather != self.weather || minute != self.minute {
                self.dirty = true;
                self.minute = minute;
                self.weather = weather
            }
        }
        let next = Layout::new(bar, self.apps.list().len());
        if reset || self.layout.count != next.count {
            let from = self.layout.dock;
            self.slide = (!reset
                && from.abs_diff(next.dock) <= 88
                && from + bar.w - 2 * next.dock <= next.tray
                && crate::ui::animations_enabled())
            .then_some((n, from, next.dock));
            self.layout = next;
            self.dirty = true;
        }
        self.layout.show_weather = self.weather.is_some();
        if self.open
            && active != self.menu.hwnd
            && self.changed.elapsed() > Duration::from_millis(220)
        {
            self.close()
        }
        if self.open && self.launcher.tick() {
            self.menu_dirty = true;
        }
        let span = Rect::new(bar.x, bar.y - 55, bar.w, 54);
        Some(span)
    }
    pub fn animate(&mut self, fonts: &Fonts) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some((start, from, to)) = self.slide {
            let t = (start.elapsed().as_secs_f32() / 0.18).min(1.);
            self.layout.dock = to + ((from - to) as f32 * (1. - t).powi(3)).round() as i32;
            self.dirty = true;
            if t >= 1. {
                self.slide = None;
            }
        }
        let p = cursor();
        let h = self.layout.hit(p);
        if h != self.hover {
            self.hover = h;
            self.hov_time = Instant::now();
            self.shown_tip = false;
            self.tip.hide();
            self.dirty = true;
        }
        if self.open {
            let r = self.layout.menu();
            let mouse = (p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < r.bottom())
                .then_some((p.x - r.x, p.y - r.y));
            if mouse != self.menu_mouse {
                self.menu_mouse = mouse;
                self.menu_dirty = true
            }
        }
        let k = (self.hov_time.elapsed().as_secs_f32() / 0.14).min(1.);
        let moving = h.is_some() && k < 1. && crate::ui::animations_enabled();
        let r = self.layout.bar;
        if self.dirty || moving {
            let b = self.paint_bar(fonts, if moving { 1. - (1. - k).powi(3) } else { 1. });
            if !self.bar.upload(r, &b, 255) {
                self.hide();
                return false;
            }
            self.dirty = moving;
        }
        let host = find("Shell_TrayWnd");
        if !host.is_null() {
            self.bar
                .above_with_alpha(host, r, 255, || self_render_fallback(r));
        }
        if self.opening || self.closing || (self.open && self.menu_dirty) {
            self.paint_menu(fonts)
        }
        if !self.open && !self.shown_tip && self.hov_time.elapsed().as_millis() > 560 {
            if let Some(label) = h.and_then(|hit| self.label(hit)) {
                let img = art::tip(fonts, label);
                let w = img.width() as i32;
                let tip = Rect::new((p.x - w / 2).clamp(0, r.w - w), r.y - 42, w, 36);
                self.tip.upload(tip, &img, 255);
                self.tip.place(tip, HWND_TOPMOST);
                self.shown_tip = true;
            }
        }
        moving || self.slide.is_some() || self.opening || self.closing
    }
}
fn self_render_fallback(r: Rect) -> Pixmap {
    Pixmap::new(r.w as u32, r.h as u32).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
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
            for (i, x) in [26, 68, 108, 150, 206].into_iter().enumerate() {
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
        apps.tick(38);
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
    let mut bg = art::background(2560, &fonts, Some((-7, "Облачно")), false);
    part(&mut bg, &art::dock(&fonts, list, None, 1., true), l.dock);
    part(&mut bg, &art::tray(&fonts, None, 1.), l.tray);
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
    assert!(register(Some(DefWindowProcW)));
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
    let point = |x| POINT { x, y: l.bar.y + 22 };
    assert!(visible(d.bar.hwnd));
    d.click(d.bar.hwnd, point(l.dock + 32), &fonts);
    assert!(d.open && visible(d.menu.hwnd));
    d.character(d.menu.hwnd, 'a');
    d.key(d.menu.hwnd, 27);
    std::thread::sleep(Duration::from_millis(300));
    d.animate(&fonts);
    assert!(!d.open && !visible(d.menu.hwnd));
    d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
    d.animate(&fonts);
    for _ in 0..50 {
        if visible(find("TopLevelWindowForOverflowXamlIsland")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(visible(find("TopLevelWindowForOverflowXamlIsland")));
    std::thread::sleep(Duration::from_millis(250));
    d.animate(&fonts);
    assert_eq!(unsafe { WindowFromPoint(point(l.bar.w - 35)) }, d.bar.hwnd);
    assert_eq!(unsafe { WindowFromPoint(point(l.dock + 32)) }, d.bar.hwnd);
    d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(40));
        if !visible(find("TopLevelWindowForOverflowXamlIsland")) {
            break;
        }
    }
    assert!(!visible(find("TopLevelWindowForOverflowXamlIsland")));
    d.hide();
    assert!(!visible(d.bar.hwnd));
}

fn toggle_overflow() {
    use windows::Win32::{System::Com::*, UI::Accessibility::*};
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        let run = || -> windows::core::Result<()> {
            let u: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let root =
                u.ElementFromHandle(windows::Win32::Foundation::HWND(find("Shell_TrayWnd")))?;
            let items = root.FindAll(TreeScope_Descendants, &u.CreateTrueCondition()?)?;
            for i in 0..items.Length()? {
                let e = items.GetElement(i)?;
                let id = e
                    .CurrentAutomationId()
                    .unwrap_or_default()
                    .to_string()
                    .to_lowercase();
                if id != "systemtrayicon" && !id.ends_with("chevron") {
                    continue;
                }
                let name = e
                    .CurrentName()
                    .unwrap_or_default()
                    .to_string()
                    .to_lowercase();
                if id.ends_with("chevron")
                    || name.contains("скрытые значки")
                    || name.contains("скрытых значков")
                    || name == "show hidden icons"
                {
                    if let Ok(button) =
                        e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    {
                        return button.Invoke();
                    }
                }
            }
            Ok(())
        };
        let _ = run();
        CoUninitialize();
    }
}
