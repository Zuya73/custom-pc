//! Read-only icon geometry. Decorations are click-through and never change Explorer's layout.
use crate::{
    config::{Rect, Settings},
    draw,
    layer::{self, Layer},
};
use std::{
    ptr::null_mut,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, Transform};
use windows::Win32::{System::Com::*, UI::Accessibility::*};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn list_view() -> HWND {
    let mut h = layer::find("Progman");
    if h.is_null() {
        return h;
    }
    let mut worker = null_mut();
    for _ in 0..48 {
        let def = layer::child(h, "SHELLDLL_DefView");
        if !def.is_null() {
            let list = layer::child(def, "SysListView32");
            if !list.is_null() {
                return list;
            }
        }
        worker = unsafe {
            FindWindowExW(
                null_mut(),
                worker,
                windows_sys::core::w!("WorkerW"),
                std::ptr::null(),
            )
        };
        if worker.is_null() {
            break;
        }
        h = worker;
    }
    null_mut()
}
#[path = "desktop_peek.rs"]
mod peek;
pub(crate) use peek::local as local_path;
#[derive(Clone, PartialEq, Eq)]
struct Item {
    rect: Rect,
    title: String,
}
fn geometry(h: HWND, read_names: bool) -> Option<Vec<Item>> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        struct Com;
        impl Drop for Com {
            fn drop(&mut self) {
                unsafe {
                    CoUninitialize();
                }
            }
        }
        let _com = Com;
        let u: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = u
            .ElementFromHandle(windows::Win32::Foundation::HWND(h))
            .ok()?;
        let items = root
            .FindAll(TreeScope_Children, &u.CreateTrueCondition().ok()?)
            .ok()?;
        let n = items.Length().ok()?;
        if n > 1024 {
            return None;
        }
        let mut icons = vec![];
        for i in 0..n {
            let e = items.GetElement(i).ok()?;
            if e.CurrentControlType().ok()? != UIA_ListItemControlTypeId {
                continue;
            }
            let b = e.CurrentBoundingRectangle().ok()?;
            if b.right > b.left && b.bottom > b.top {
                let title = if read_names {
                    e.CurrentName().map(|s| s.to_string()).unwrap_or_default()
                } else {
                    String::new()
                };
                icons.push(Item {
                    rect: Rect::new(b.left, b.top, b.right - b.left, b.bottom - b.top),
                    title,
                });
            }
        }
        Some(icons)
    }
}
fn hit(icons: &[Item], p: POINT) -> Option<&Item> {
    icons.iter().find(|item| {
        let r = item.rect;
        p.x >= r.x - 2 && p.x < r.right() + 2 && p.y >= r.y - 2 && p.y < r.bottom() + 2
    })
}
fn rim(b: &mut Pixmap, r: Rect, origin: Rect, hot: bool) {
    let x = (r.x - origin.x) as f32;
    let y = (r.y - origin.y) as f32;
    let w = r.w as f32;
    let h = r.h as f32;
    if w < 14. || h < 14. {
        return;
    }
    let path = draw::round(x + 2., y + 2., w - 4., h - 4., 11.);
    let t = Transform::identity();
    if hot {
        for (width, alpha) in [(7., 21), (4., 46)] {
            draw::line(b, &path, &draw::solid([176, 121, 250, alpha]), width, t);
        }
        draw::line(b, &path, &draw::edge(w, h), 1.5, t);
    } else {
        let mut colors = [draw::ICE, draw::LILAC, draw::PINK];
        for c in &mut colors {
            c[3] = 94;
        }
        draw::line(b, &path, &draw::gradient(x, y, w, h, &colors), 1., t);
    }
}
#[derive(Default)]
pub struct Desktop {
    clean_mode: bool,
    clean_enabled: bool,
    list: usize,
    hidden: bool,
    down: bool,
    click: Option<(Instant, POINT)>,
    snapshot: Option<Vec<Item>>,
    read: Option<Receiver<Option<Vec<Item>>>>,
    peek: peek::Peek,
    named: bool,
    next: Option<Instant>,
    borders: Option<Layer>,
    hover: Option<Layer>,
    hot: Option<Rect>,
    painted: Option<(Rect, draw::Ink)>,
    shadows: Vec<Layer>,
}
impl Drop for Desktop {
    fn drop(&mut self) {
        self.restore();
    }
}
impl Desktop {
    pub fn clean(&self) -> bool {
        self.clean_mode
    }
    pub fn toggle_clean(&mut self) {
        self.click = None;
        if self.clean_mode || self.hidden {
            self.restore();
            self.clean_mode = false;
            self.next = None;
            return;
        }
        let list = list_view();
        if list.is_null() {
            return;
        }
        self.list = list as usize;
        if layer::visible(list) {
            self.hidden = unsafe { ShowWindowAsync(list, SW_HIDE) != 0 };
            self.clean_mode = self.hidden;
        } else {
            self.clean_mode = true;
        }
        self.clear()
    }
    fn restore(&mut self) {
        if self.hidden && self.list != 0 && list_view() as usize == self.list {
            unsafe {
                ShowWindowAsync(self.list as HWND, SW_SHOWNA);
            }
        }
        self.hidden = false;
        self.clean_mode = false;
    }
    fn clear(&mut self) {
        self.peek.hide();
        if let Some(l) = &mut self.borders {
            l.hide();
        }
        if let Some(l) = &mut self.hover {
            l.hide();
        }
        self.hot = None;
    }
    fn shadow(&mut self, c: &Settings) {
        if !c.desktop_glow {
            self.shadows.clear();
            return;
        }
        for i in 0..3 {
            if self.shadows.len() <= i {
                self.shadows.push(Layer::new("Neon · Тень", false));
            }
            let l = &mut self.shadows[i];
            if c.hidden[i] {
                l.hide();
                continue;
            }
            let p = c.panels[i];
            let r = Rect::new(p.x - 9, p.y - 9, p.w + 18, p.h + 18);
            l.overlay_alpha(r, HWND_BOTTOM, 255, || {
                let mut b = Pixmap::new(r.w as u32, r.h as u32).unwrap();
                let path = draw::round(10., 10., (p.w - 2) as f32, (p.h - 2) as f32, 18.);
                for (size, alpha) in [(19., 20), (13., 31), (7., 42)] {
                    draw::line(
                        &mut b,
                        &path,
                        &draw::solid([8, 4, 19, alpha]),
                        size,
                        Transform::identity(),
                    );
                }
                b
            });
        }
    }
    pub fn tick(&mut self, c: &Settings, paused: bool, fonts: &draw::Fonts) {
        let named = c.icon_zoom || c.folder_peek;
        if self.named != named {
            self.named = named;
            self.next = None;
            self.read = None;
            self.peek.hide();
        }
        if self.clean_enabled && !c.clear_desktop && self.clean_mode
            || !c.desktop_toggle && self.hidden && !self.clean_mode
        {
            self.restore();
        }
        self.clean_enabled = c.clear_desktop;
        let toggling = c.desktop_toggle || c.clear_desktop || self.clean_mode;
        if !(c.desktop_icons || c.desktop_glow || toggling || named) {
            if self.list != 0 || !self.shadows.is_empty() {
                *self = Self::default();
            }
            return;
        }
        if paused {
            self.clear();
            for l in &mut self.shadows {
                l.hide();
            }
            self.click = None;
            return;
        }
        if self.clean_mode {
            self.shadows.clear()
        } else {
            self.shadow(c);
        }
        let now = Instant::now();
        if self.next.is_none_or(|t| t <= now) {
            let foreground = crate::shell::desktop(unsafe { GetForegroundWindow() });
            self.next = Some(now + Duration::from_secs(if foreground { 2 } else { 8 }));
            let h = list_view();
            if h as usize != self.list {
                self.restore();
                self.list = h as usize;
                self.snapshot = None;
                self.read = None;
                self.clear();
            }
            if !h.is_null() && self.read.is_none() && !self.hidden && layer::visible(h) {
                let id = self.list;
                let (tx, rx) = std::sync::mpsc::channel();
                self.read = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(geometry(id as HWND, named));
                });
            }
        }
        if let Some(rx) = &self.read {
            if let Ok(rows) = rx.try_recv() {
                self.read = None;
                if self.snapshot != rows {
                    self.snapshot = rows;
                    self.painted = None;
                }
            }
        }
        let list = self.list as HWND;
        if list.is_null() {
            return;
        }
        let p = layer::cursor();
        let button = if toggling {
            unsafe { GetAsyncKeyState(VK_LBUTTON as i32) }
        } else {
            self.click = None;
            0
        };
        let press = (button < 0 || button & 1 != 0) && !self.down;
        self.down = button < 0;
        let hovered = self
            .snapshot
            .as_ref()
            .and_then(|v| hit(v, p))
            .map(|item| item.rect);
        let on_desktop =
            || unsafe { crate::shell::desktop(GetAncestor(WindowFromPoint(p), GA_ROOT)) };
        if press && toggling {
            let prev = self.click.take();
            if on_desktop()
                && (self.hidden
                    || self.clean_mode
                    || (self.snapshot.is_some() && hovered.is_none() && layer::visible(list)))
            {
                if prev.is_some_and(|(t, q)| unsafe {
                    t.elapsed().as_millis() <= GetDoubleClickTime() as u128
                        && (q.x - p.x).abs() <= GetSystemMetrics(SM_CXDOUBLECLK)
                        && (q.y - p.y).abs() <= GetSystemMetrics(SM_CYDOUBLECLK)
                }) {
                    if c.clear_desktop || self.clean_mode {
                        self.toggle_clean();
                    } else if self.hidden {
                        self.restore();
                        self.next = None;
                    } else if list_view() == list {
                        self.hidden = unsafe { ShowWindowAsync(list, SW_HIDE) != 0 };
                    }
                } else {
                    self.click = Some((now, p));
                }
            }
        }
        if self.clean_mode || self.hidden || self.snapshot.is_none() || !layer::visible(list) {
            self.clear();
            return;
        }
        let a = layer::screen();
        if c.desktop_icons && (a.w as i64) * (a.h as i64) <= 10_000_000 {
            let l = self
                .borders
                .get_or_insert_with(|| Layer::new("Neon · Ярлыки", false));
            let key = (a, crate::palette::map(draw::LILAC));
            if self.painted != Some(key) {
                let mut b = Pixmap::new(a.w as u32, a.h as u32).unwrap();
                for item in self.snapshot.as_ref().unwrap() {
                    rim(&mut b, item.rect, a, false);
                }
                if l.upload(a, &b, 255) {
                    self.painted = Some(key);
                }
            }
            if self.painted.is_some() {
                l.place(a, HWND_BOTTOM);
            }
        } else {
            self.borders = None;
            self.painted = None;
        }
        let candidate = if named
            && hovered.is_some()
            && on_desktop()
            && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } >= 0
        {
            self.snapshot.as_ref().and_then(|v| hit(v, p))
        } else {
            None
        };
        self.peek.tick(candidate, list, c, fonts);
        let hot = hovered.filter(|r| c.desktop_glow && r.w < 512 && r.h < 512 && on_desktop());
        if hot != self.hot {
            self.hot = hot;
            if let Some(r) = hot {
                let l = self
                    .hover
                    .get_or_insert_with(|| Layer::new("Neon · Подсветка", false));
                let mut b = Pixmap::new(r.w as u32, r.h as u32).unwrap();
                rim(&mut b, r, r, true);
                if l.upload(r, &b, if c.animations { 24 } else { 255 }) {
                    l.place(r, HWND_BOTTOM);
                    if c.animations {
                        l.start_fade();
                    }
                }
            } else if let Some(l) = &mut self.hover {
                l.hide();
            }
        }
    }
    pub fn animate(&mut self) -> bool {
        self.hover.as_mut().is_some_and(Layer::fade) | self.peek.fade()
    }
}
#[test]
fn label_is_not_empty_space() {
    let icons = [Item {
        rect: Rect::new(-71, 12, 70, 78),
        title: String::new(),
    }];
    assert!(hit(&icons, POINT { x: -36, y: 81 }).is_some());
    assert!(hit(&icons, POINT { x: 20, y: 12 }).is_none());
}
#[test]
#[ignore = "reads only desktop item bounds without moving or hiding items"]
fn desktop_geometry() {
    let h = list_view();
    assert!(!h.is_null());
    let rows = geometry(h, false).expect("desktop provider");
    println!("{} desktop item bounds", rows.len());
    assert!(!rows.is_empty());
}
