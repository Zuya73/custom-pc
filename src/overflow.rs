mod explorer;
#[cfg(test)]
use crate::layer::find;
use explorer::{dispatch, with_icons};
#[cfg(test)]
use std::ptr::null_mut;
use std::sync::{Arc, Weak};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{
    config::Rect,
    draw::{edge, fill, gradient, line, round, solid, text, Fonts, PALE, WHITE},
    layer::{bounds, cursor, visible, work_for, Layer},
};
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::Input::KeyboardAndMouse::*,
};

struct Entry {
    name: String,
    icon: Option<Pixmap>,
}
fn collect(open: Option<&Weak<()>>) -> Option<Vec<Entry>> {
    let names = with_icons(open, |items| {
        items.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
    })?;
    let icons = crate::tray_icons::load(&names);
    Some(
        names
            .into_iter()
            .zip(icons)
            .map(|(name, icon)| Entry { name, icon })
            .collect(),
    )
}
const CELL: i32 = 44;
const PAD: i32 = 10;
const PAGE: usize = 30;
#[derive(Clone, Copy)]
struct Grid {
    w: i32,
    h: i32,
    cols: i32,
    count: usize,
}
impl Grid {
    fn new(count: usize) -> Self {
        let cols = count.clamp(3, 5) as i32;
        let rows = (count.max(1) as i32 + cols - 1) / cols;
        Self {
            cols,
            count,
            w: cols * CELL + 2 * PAD,
            h: rows * CELL + 2 * PAD,
        }
    }
    fn center(self, i: usize) -> (i32, i32) {
        let row = i as i32 / self.cols;
        let n = (self.count as i32 - row * self.cols).min(self.cols);
        (
            (self.w - n * CELL) / 2 + CELL * (i as i32 % self.cols) + CELL / 2,
            PAD + row * CELL + CELL / 2,
        )
    }
    fn hit(self, r: Rect, p: POINT) -> Option<usize> {
        if !inside(r, p) {
            return None;
        }
        let x = (p.x - r.x) * self.w / r.w;
        let y = (p.y - r.y) * self.h / r.h;
        (0..self.count).find(|&i| {
            let (cx, cy) = self.center(i);
            (cx - x).abs() <= 20 && (cy - y).abs() <= 20
        })
    }
    fn rect(self, bar: Rect) -> Rect {
        let scale = |v: i32| (v * bar.h + 24) / 48;
        let w = scale(self.w);
        let h = scale(self.h);
        Rect::new(bar.right() - w - scale(8), bar.y - h - scale(8), w, h)
    }
}
fn inside(r: Rect, p: POINT) -> bool {
    p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < r.bottom()
}
fn paint(f: &Fonts, items: &[Entry], hover: Option<usize>, loading: bool) -> Pixmap {
    let grid = Grid::new(items.len());
    let mut b = Pixmap::new(grid.w as u32, grid.h as u32).unwrap();
    let (w, h) = (grid.w as f32, grid.h as f32);
    let body = round(2., 2., w - 4., h - 4., 16.);
    let t = Transform::identity();
    fill(
        &mut b,
        &body,
        &gradient(
            0.,
            0.,
            w,
            h,
            &[[39, 23, 55, 254], [24, 15, 39, 254], [18, 12, 30, 254]],
        ),
        t,
    );
    line(&mut b, &body, &edge(w, h), 1.6, t);
    if items.is_empty() {
        text(
            &mut b,
            &f.semibold,
            if loading {
                "···"
            } else {
                "Трей недоступен"
            },
            (w / 2., h / 2.),
            14.,
            0.,
            PALE,
        )
    }
    for (i, item) in items.iter().enumerate() {
        let (x, y) = grid.center(i);
        let (x, y) = (x as f32, y as f32);
        if hover == Some(i) {
            let tile = round(x - 19., y - 19., 38., 38., 11.);
            fill(&mut b, &tile, &solid([187, 148, 255, 42]), t);
            line(&mut b, &tile, &solid([205, 167, 255, 64]), 1., t);
        }
        if let Some(icon) = &item.icon {
            let size = if icon.width() <= 16 { 16. } else { 22. };
            let transform =
                Transform::from_scale(size / icon.width() as f32, size / icon.height() as f32)
                    .post_translate(x - size / 2., y - size / 2.);
            b.draw_pixmap(
                0,
                0,
                icon.as_ref(),
                &PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bicubic,
                    ..Default::default()
                },
                transform,
                None,
            );
        } else {
            let initial = item
                .name
                .trim()
                .chars()
                .next()
                .unwrap_or('·')
                .to_uppercase()
                .collect::<String>();
            text(&mut b, &f.semibold, &initial, (x, y), 16., 0., WHITE)
        }
    }
    b
}
struct Pending {
    rx: Receiver<Option<Vec<Entry>>>,
    _scope: Arc<()>,
    started: Instant,
}

const MAX_STALE: Duration = Duration::from_secs(10);
fn fresh(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|t| now.saturating_duration_since(t) < MAX_STALE)
}

pub struct Popup {
    layer: Layer,
    tip: Layer,
    open: bool,
    entries: Vec<Entry>,
    loading: Option<Pending>,
    last_success: Option<Instant>,
    action: Option<Receiver<bool>>,
    page: usize,

    hover: Option<usize>,
    pressed: Option<(usize, String, bool)>,
    since: Instant,
    refresh: Instant,
    dirty: bool,
}
impl Popup {
    pub fn new() -> Self {
        Self {
            layer: Layer::new("Neon · Скрытые значки", true),
            tip: Layer::new("Neon · Подсказка трея", false),
            open: false,
            entries: vec![],
            loading: None,
            last_success: None,
            action: None,
            page: 0,

            hover: None,
            pressed: None,
            since: Instant::now(),
            refresh: Instant::now(),
            dirty: true,
        }
    }
    #[cfg(test)]
    pub fn has_entries(&self) -> bool {
        !self.items().is_empty()
    }
    #[cfg(test)]
    pub fn on_screen(&self) -> bool {
        visible(self.layer.hwnd)
    }
    pub fn owns(&self, h: HWND) -> bool {
        h == self.layer.hwnd
    }
    pub fn visible(&self) -> bool {
        self.open
    }
    pub fn reset(&mut self) {
        self.hide();
        self.entries.clear();
        self.last_success = None;
        self.action = None;
    }
    pub fn hide(&mut self) {
        self.open = false;
        self.loading = None;
        self.pressed = None;
        self.hover = None;
        self.page = 0;
        self.layer.hide();
        self.tip.hide()
    }
    pub fn toggle(&mut self) {
        if self.open {
            self.hide();
            return;
        }
        if !fresh(self.last_success, Instant::now()) {
            self.entries.clear();
        }
        self.open = true;
        self.since = Instant::now();

        self.dirty = true;
        self.fetch(true)
    }
    fn fetch(&mut self, open: bool) {
        if self.loading.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let scope = Arc::new(());
        let request = open.then(|| Arc::downgrade(&scope));
        self.loading = Some(Pending {
            rx,
            _scope: scope,
            started: Instant::now(),
        });
        let _ = std::thread::Builder::new()
            .name("neon-tray".into())
            .spawn(move || {
                let _ = tx.send(collect(request.as_ref()));
            });
    }
    fn items(&self) -> &[Entry] {
        let start = (self.page * PAGE).min(self.entries.len());
        &self.entries[start..(start + PAGE).min(self.entries.len())]
    }
    pub fn key(&mut self, key: u32) {
        let last = self.entries.len().saturating_sub(1) / PAGE;
        match key {
            27 => self.hide(),
            0x21 => self.page = self.page.saturating_sub(1),
            0x22 => self.page = (self.page + 1).min(last),
            _ => return,
        }
        self.pressed = None;
        self.dirty = true;
        self.tip.hide()
    }
    pub fn press(&mut self, p: POINT, right: bool) {
        self.pressed = None;
        if !self.open {
            return;
        }
        let Some(r) = bounds(self.layer.hwnd) else {
            return;
        };
        if let Some(i) = Grid::new(self.items().len()).hit(r, p) {
            self.pressed = Some((self.page * PAGE + i, self.items()[i].name.clone(), right));
        }
    }
    pub fn click(&mut self, p: POINT, right: bool) {
        let Some((pressed, key, button)) = self.pressed.take() else {
            return;
        };
        if button != right {
            return;
        }
        if !self.open || self.action.is_some() {
            return;
        }
        let Some(r) = bounds(self.layer.hwnd) else {
            return;
        };
        let Some(i) = Grid::new(self.items().len()).hit(r, p) else {
            return;
        };
        let idx = self.page * PAGE + i;
        if idx != pressed || key != self.entries[idx].name {
            return;
        }
        self.hide();
        let (tx, rx) = mpsc::channel();
        self.action = Some(rx);
        std::thread::spawn(move || {
            // Revalidate the item before forwarding a click, even if an app just exited.
            let result = with_icons(None, |entries| {
                let Some((name, element)) = entries.get(idx) else {
                    return false;
                };
                name == &key && dispatch(element, right).is_ok()
            })
            .unwrap_or(false);
            let _ = tx.send(result);
        });
    }
    pub fn failed(&mut self) -> bool {
        if let Some(rx) = &self.action {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                result => {
                    self.action = None;
                    return !matches!(result, Ok(true));
                }
            }
        }
        false
    }
    pub fn animate(&mut self, f: &Fonts, bar: Rect, arrow: bool) -> bool {
        if !self.open {
            return false;
        }
        let p = cursor();
        let outside =
            !bounds(self.layer.hwnd).is_some_and(|r| visible(self.layer.hwnd) && inside(r, p));
        unsafe {
            // The closing Start animation can restore focus to the previous app.
            // Dismiss on input, not on this foreground transition.
            if GetAsyncKeyState(VK_ESCAPE as i32) < 0
                || (outside
                    && !arrow
                    && (GetAsyncKeyState(VK_LBUTTON as i32) < 0
                        || GetAsyncKeyState(VK_RBUTTON as i32) < 0))
                || (GetAsyncKeyState(VK_MENU as i32) < 0 && GetAsyncKeyState(VK_TAB as i32) < 0)
            {
                self.hide();
                return false;
            }
        }
        if self.pressed.is_some()
            && outside
            && unsafe {
                GetAsyncKeyState(VK_LBUTTON as i32) >= 0 && GetAsyncKeyState(VK_RBUTTON as i32) >= 0
            }
        {
            self.pressed = None;
        }
        if let Some(request) = self.loading.as_ref().filter(|_| self.pressed.is_none()) {
            if let Some(result) = match request.rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
                Err(mpsc::TryRecvError::Empty)
                    if request.started.elapsed() >= Duration::from_secs(3) =>
                {
                    Some(None)
                }
                Err(mpsc::TryRecvError::Empty) => None,
            } {
                self.loading = None;
                let now = Instant::now();
                self.refresh = now + Duration::from_secs(if result.is_some() { 3 } else { 1 });
                if let Some(entries) = result {
                    self.last_success = Some(now);
                    self.entries = entries;
                } else if !fresh(self.last_success, now) {
                    self.entries.clear();
                }
                self.page = self.page.min(self.entries.len().saturating_sub(1) / PAGE);
                self.dirty = true;
                self.tip.hide();
            }
        } else if Instant::now() >= self.refresh {
            self.fetch(false)
        }
        if self.loading.is_some()
            && self.entries.is_empty()
            && !visible(self.layer.hwnd)
            && self.since.elapsed() < Duration::from_millis(150)
        {
            return true;
        }
        let grid = Grid::new(self.items().len());
        let r = grid.rect(bar);
        let hover = grid.hit(r, p);
        if self.hover != hover {
            self.hover = hover;
            self.dirty = true;
            self.since = Instant::now();
            self.tip.hide()
        }
        if self.dirty || bounds(self.layer.hwnd) != Some(r) || !visible(self.layer.hwnd) {
            let img = paint(f, self.items(), hover, self.loading.is_some());
            let first = !visible(self.layer.hwnd);
            if first {
                self.layer.hide();
            }
            let alpha = if first && crate::motion::animations_enabled() {
                25
            } else {
                255
            };
            self.layer.upload(r, &crate::dock::fit_image(img, r), alpha);
            self.layer.place(r, HWND_TOPMOST);
            if alpha < 255 {
                self.layer.start_fade();
            }
            self.dirty = false
        }
        if let Some(i) = hover.filter(|_| {
            self.since.elapsed() > Duration::from_millis(380) && !visible(self.tip.hwnd)
        }) {
            let name = self.items()[i].name.trim();
            if !name.is_empty() {
                let img = crate::dock_draw::tip(f, name);
                let pos = Rect::new(
                    r.right() - img.width() as i32,
                    r.y - img.height() as i32 - 5,
                    img.width() as i32,
                    img.height() as i32,
                )
                .fit(work_for(r));
                self.tip.upload(pos, &img, 255);
                self.tip.place(pos, HWND_TOPMOST);
            }
        }
        self.layer.fade() || self.open
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::layer::wide;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::{Foundation::*, UI::Shell::*};
    static MSG_ID: AtomicU32 = AtomicU32::new(0);
    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_APP + 43 {
            let event = lp as u32 & 0xffff;
            if matches!(
                event,
                WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU | 0x400 | 0x401
            ) {
                MSG_ID.store(event, Ordering::SeqCst);
            }
            return 0;
        }
        DefWindowProcW(h, msg, wp, lp)
    }
    #[test]
    #[ignore = "interactive Windows shell, temporary notification icon"]
    fn own_icon_actions() {
        if std::env::var_os("NEON_TEST_OVERFLOW").is_none() {
            return;
        }
        unsafe {
            let name = wide("Neon.Tray.Check");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: name.as_ptr(),
                hInstance: windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null_mut()),
                ..std::mem::zeroed()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                name.as_ptr(),
                name.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null_mut(),
            );
            assert!(!hwnd.is_null());
            let tip = wide("Neon tray test");
            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 23,
                uCallbackMessage: WM_APP + 43,
                hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                ..std::mem::zeroed()
            };
            data.szTip[..tip.len()].copy_from_slice(&tip);
            assert_ne!(Shell_NotifyIconW(NIM_ADD, &data), 0);
            let mut results = vec![];
            for right in [false, true] {
                MSG_ID.store(0, Ordering::SeqCst);
                let _ = crate::layer::register(Some(DefWindowProcW));
                let fonts = Fonts::load().unwrap();
                let mut popup = Popup::new();
                let bar = bounds(find("Shell_TrayWnd")).unwrap();
                let mut sent = false;
                popup.toggle();
                let start = std::time::Instant::now();
                while start.elapsed().as_millis() < 2400 {
                    let mut msg: MSG = std::mem::zeroed();
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&msg);
                    }
                    popup.animate(&fonts, bar, false);
                    assert!(!visible(find("TopLevelWindowForOverflowXamlIsland")));
                    if !sent && popup.on_screen() {
                        if let Some(index) = popup
                            .items()
                            .iter()
                            .position(|v| v.name.trim() == "Neon tray test")
                        {
                            let grid = Grid::new(popup.items().len());
                            let (x, y) = grid.center(index);
                            let r = bounds(popup.layer.hwnd).unwrap();
                            let p = POINT {
                                x: r.x + x * r.w / grid.w,
                                y: r.y + y * r.h / grid.h,
                            };
                            assert_eq!(WindowFromPoint(p), popup.layer.hwnd);
                            popup.press(p, right);
                            popup.click(p, right);
                            sent = true;
                        }
                    }
                    if MSG_ID.load(Ordering::SeqCst) != 0 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                let id = MSG_ID.load(Ordering::SeqCst);
                println!("right {right} sent={sent} actual {id:x}");
                results.push(id);
            }
            Shell_NotifyIconW(NIM_DELETE, &data);
            DestroyWindow(hwnd);
            assert!(matches!(results[0], WM_LBUTTONUP | 0x400 | 0x401));
            assert!(matches!(results[1], WM_RBUTTONUP | WM_CONTEXTMENU));
        }
    }

    #[test]
    #[ignore = "interactive shell, initialize Explorer on first explicit tray open"]
    fn first_open() {
        if std::env::var_os("NEON_TEST_OVERFLOW").is_none() {
            return;
        }
        let host = || find("TopLevelWindowForOverflowXamlIsland");
        let cold = host().is_null();
        let scope = Arc::new(());
        let start = Instant::now();
        let entries =
            collect(Some(&Arc::downgrade(&scope))).expect("first open should populate the tray");
        println!(
            "cold={cold} entries={} in {:?}",
            entries.len(),
            start.elapsed()
        );
        assert!(!entries.is_empty());
        std::thread::sleep(Duration::from_millis(300));
        assert!(!visible(host()));
        let again = collect(None).expect("tray readable after dismissal");
        assert!(!again.is_empty());
        assert!(!visible(host()));
    }
    #[test]
    fn cache_expiry() {
        let t = Instant::now();
        assert!(!fresh(None, t));
        assert!(fresh(Some(t), t + Duration::from_secs(3)));
        assert!(!fresh(Some(t), t + MAX_STALE));
    }
    #[test]
    fn targets_match_centers() {
        for n in 1..=PAGE {
            let grid = Grid::new(n);
            for scale in [48, 60, 72, 84, 96] {
                let rect = grid.rect(Rect::new(-1920, -scale, 1920, scale));
                for i in 0..n {
                    let (x, y) = grid.center(i);
                    let p = POINT {
                        x: rect.x + x * rect.w / grid.w,
                        y: rect.y + y * rect.h / grid.h,
                    };
                    assert_eq!(grid.hit(rect, p), Some(i));
                }
                assert_eq!(
                    grid.hit(
                        rect,
                        POINT {
                            x: rect.x,
                            y: rect.y
                        }
                    ),
                    None
                );
            }
        }
    }
    #[test]
    #[ignore = "local rendering of live notification icons"]
    fn render_tray() {
        let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") else {
            return;
        };
        let entries = collect(None).expect("no readable Explorer tray");
        println!(
            "{} tray items, {} images",
            entries.len(),
            entries.iter().filter(|x| x.icon.is_some()).count()
        );
        assert!(!entries.is_empty());
        let fonts = crate::draw::Fonts::load().unwrap();
        let img = paint(&fonts, &entries, None, false);
        img.save_png(std::path::Path::new(&dir).join("neon-tray.png"))
            .unwrap();
    }
}
