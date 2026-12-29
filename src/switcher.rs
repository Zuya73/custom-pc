//! Optional Alt+Tab palette. Window titles and icons live only for one gesture.
use crate::{
    config::Rect,
    draw::{self, Fonts, LILAC, PALE, PINK, WHITE},
    layer::{self, Layer},
};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
struct Entry {
    window: HWND,
    title: String,
}
unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
    if IsWindowVisible(h) == 0 || h == GetShellWindow() {
        return 1;
    }
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    if ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
        || (ex & WS_EX_APPWINDOW == 0 && !GetWindow(h, GW_OWNER).is_null())
    {
        return 1;
    }
    let mut cloak = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4);
    if cloak != 0 {
        return 1;
    }
    let mut title = [0u16; 256];
    let n = GetWindowTextW(h, title.as_mut_ptr(), title.len() as i32);
    if n > 0 {
        let entries = &mut *(data as *mut Vec<Entry>);
        entries.push(Entry {
            window: h,
            title: String::from_utf16_lossy(&title[..n as usize]),
        });
    }
    1
}
fn advance(index: usize, count: usize, back: bool) -> usize {
    if count < 2 {
        return 0;
    }
    if back {
        (index + count - 1) % count
    } else {
        (index + 1) % count
    }
}
pub struct Switcher {
    view: Option<Layer>,
    rows: Vec<Entry>,
    selected: usize,
    last: Instant,
}
impl Switcher {
    pub fn new() -> Self {
        Self {
            view: None,
            rows: Vec::new(),
            selected: 0,
            last: Instant::now(),
        }
    }
    pub fn cancel(&mut self) {
        if let Some(view) = &mut self.view {
            view.hide();
        }
        self.rows.clear();
    }
    pub fn tick(&mut self) {
        if !self.rows.is_empty()
            && (self.last.elapsed() > Duration::from_secs(30)
                || (self.last.elapsed() > Duration::from_millis(300)
                    && unsafe { GetAsyncKeyState(VK_MENU as i32) >= 0 }))
        {
            self.cancel();
        }
    }
    pub fn input(&mut self, cmd: usize, f: &Fonts) {
        if cmd != 1 && cmd != 2 {
            let chosen = self.rows.get(self.selected).map(|row| row.window);
            self.cancel();
            if let (3, Some(h)) = (cmd, chosen) {
                unsafe {
                    if IsWindow(h) != 0 {
                        if IsIconic(h) != 0 {
                            ShowWindowAsync(h, SW_RESTORE);
                        }
                        SetForegroundWindow(h);
                    }
                }
            }
            return;
        }
        self.last = Instant::now();
        let first = self.rows.is_empty();
        if first {
            unsafe {
                EnumWindows(Some(collect), (&mut self.rows as *mut Vec<Entry>) as isize);
                let front = GetForegroundWindow();
                if let Some(i) = self.rows.iter().position(|row| row.window == front) {
                    self.rows.swap(0, i);
                } else if !self.rows.is_empty() {
                    self.rows.rotate_right(1);
                }
            }
            self.selected = 0;
        }
        if self.rows.is_empty() {
            return;
        }
        self.selected = advance(self.selected, self.rows.len(), cmd == 2);
        let p = layer::cursor();
        let work = layer::work_for(Rect::new(p.x, p.y, 1, 1));
        let count = self
            .rows
            .len()
            .min(((work.h - 114) / 54).clamp(1, 7) as usize);
        let start = self
            .selected
            .saturating_sub(count / 2)
            .min(self.rows.len() - count);
        let width = (work.w - 32).clamp(275, 588);
        let height = 96 + 54 * count as i32;
        let rect = Rect::new(
            work.x + (work.w - width) / 2,
            work.y + (work.h - height) / 2,
            width,
            height,
        )
        .fit(work);
        let mut b = Pixmap::new(width as u32, height as u32).unwrap();
        let w = width as f32;
        let t = Transform::identity();
        let bg = draw::round(2., 2., w - 4., height as f32 - 4., 22.);
        draw::fill(
            &mut b,
            &bg,
            &draw::gradient(
                0.,
                0.,
                w,
                height as f32,
                &[[45, 27, 64, 252], [17, 13, 31, 255]],
            ),
            t,
        );
        draw::line(&mut b, &bg, &draw::edge(w, height as f32), 1.5, t);
        draw::text(
            &mut b,
            &f.semibold,
            "Открытые окна",
            (95., 29.),
            17.,
            0.,
            WHITE,
        );
        draw::text(
            &mut b,
            &f.semibold,
            &format!("{} / {}", self.selected + 1, self.rows.len()),
            (w - 56., 29.),
            14.,
            0.,
            LILAC,
        );
        for (i, row) in self.rows.iter().skip(start).take(count).enumerate() {
            let y = 80 + i as i32 * 54;
            let on = start + i == self.selected;
            if on {
                let plate = draw::round(16., y as f32 - 25., w - 32., 50., 13.);
                draw::fill(
                    &mut b,
                    &plate,
                    &draw::gradient(16., 0., w, 0., &[[115, 77, 168, 158], [168, 74, 156, 78]]),
                    t,
                );
                draw::fill(
                    &mut b,
                    &draw::round(17., y as f32 - 12., 3., 24., 1.5),
                    &draw::solid(PINK),
                    t,
                );
            }
            if let Some(pic) = crate::dock_apps::window_icon(row.window) {
                b.draw_pixmap(
                    0,
                    0,
                    pic.as_ref(),
                    &PixmapPaint::default(),
                    Transform::from_scale(30. / pic.width() as f32, 30. / pic.height() as f32)
                        .post_translate(33., y as f32 - 15.),
                    None,
                );
            } else {
                draw::circle(&mut b, 48., y as f32, 5., if on { PINK } else { LILAC }, t);
            }
            crate::launcher::label(
                &mut b,
                f,
                &row.title,
                (79, y, width - 110),
                15.,
                if on { WHITE } else { PALE },
            );
        }
        draw::text(
            &mut b,
            &f.semibold,
            "Shift  ·  Назад      Esc  ·  Отмена",
            (w * 0.5, height as f32 - 23.),
            13.,
            0.,
            PALE,
        );
        let view = self
            .view
            .get_or_insert_with(|| Layer::new("Neon · Открытые окна", false));
        if view.upload(rect, &b, 255) {
            view.place(rect, HWND_TOPMOST);
        }
    }
}
#[test]
fn cycles_both_directions() {
    assert_eq!(advance(0, 0, false), 0);
    assert_eq!(advance(0, 1, true), 0);
    assert_eq!(advance(0, 12, true), 11);
    assert_eq!(advance(11, 12, false), 0);
}

#[test]
#[ignore = "interactive Windows shell, preview and cancel without switching"]
fn live_switcher_preview() {
    if std::env::var_os("NEON_TEST_OVERFLOW").is_none() {
        return;
    }
    let _ = layer::register(Some(DefWindowProcW));
    let f = Fonts::load().unwrap();
    let mut s = Switcher::new();
    s.input(1, &f);
    assert!(!s.rows.is_empty());
    let h = s.view.as_ref().unwrap().hwnd;
    assert!(layer::visible(h));
    let pos = s.selected;
    s.input(2, &f);
    assert_eq!(advance(s.selected, s.rows.len(), false), pos);
    s.input(4, &f);
    assert!(s.rows.is_empty() && !layer::visible(h));
}
