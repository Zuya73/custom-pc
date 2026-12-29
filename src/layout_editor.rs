use super::*;
use windows_sys::Win32::{
    Foundation::{FILETIME, RECT},
    Graphics::Gdi::*,
    System::{ProcessStatus::*, Threading::*},
};
const LABELS: [&str; 16] = [
    "Часы",
    "Система",
    "Погода",
    "Музыка",
    "Сеть",
    "Диски",
    "Заряд",
    "Загрузки",
    "Игры",
    "Заметки",
    "Steam",
    "Discord",
    "Pomodoro",
    "Действия",
    "История",
    "Корзина",
];
fn visible(s: &Settings, i: usize) -> bool {
    if i < 4 {
        !s.hidden[i]
    } else {
        s.extra[i - 4]
    }
}
fn screens() -> Vec<Rect> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, ctx: isize) -> i32 {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(m, &mut info) != 0 {
            let r = info.rcWork;
            (*(ctx as *mut Vec<Rect>)).push(Rect::new(
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
            ));
        }
        1
    }
    let mut list = Vec::<Rect>::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(add),
            (&raw mut list) as isize,
        );
    }
    if list.is_empty() {
        list.push(area())
    }
    list
}
#[derive(Clone, Copy)]
struct Map {
    scale: f32,
    x: f32,
    y: f32,
}
impl Map {
    fn new(displays: &[Rect]) -> Self {
        let x = displays.iter().map(|r| r.x).min().unwrap();
        let y = displays.iter().map(|r| r.y).min().unwrap();
        let w = (displays.iter().map(|r| r.right()).max().unwrap() - x).max(1) as f32;
        let h = (displays.iter().map(|r| r.bottom()).max().unwrap() - y).max(1) as f32;
        let scale = (484. / w).min(260. / h);
        Self {
            scale,
            x: 477. - (x as f32 + w / 2.) * scale,
            y: 288. - (y as f32 + h / 2.) * scale,
        }
    }
    fn project(self, r: Rect) -> Rect {
        Rect::new(
            (self.x + r.x as f32 * self.scale).round() as i32,
            (self.y + r.y as f32 * self.scale).round() as i32,
            (r.w as f32 * self.scale).round().max(3.) as i32,
            (r.h as f32 * self.scale).round().max(3.) as i32,
        )
    }
    fn point(self, x: i32, y: i32) -> (i32, i32) {
        (
            ((x as f32 - self.x) / self.scale).round() as i32,
            ((y as f32 - self.y) / self.scale).round() as i32,
        )
    }
}
fn inside(r: Rect, x: i32, y: i32) -> bool {
    (r.x..r.right()).contains(&x) && (r.y..r.bottom()).contains(&y)
}
pub(super) fn contains(x: i32, y: i32) -> bool {
    inside(Rect::new(225, 148, 505, 282), x, y)
}
fn positions(s: &Settings) -> [Rect; 16] {
    let extra = crate::extras::layout(s, area());
    std::array::from_fn(|i| if i < 4 { s.panels[i] } else { extra[i - 4] })
}
#[derive(Default)]
pub(super) struct Editor {
    current: usize,
    last_point: Option<(i32, i32)>,
    drag: Option<(i32, i32, Rect)>,
}
impl Editor {
    fn selected(&self, s: &Settings) -> Option<usize> {
        if visible(s, self.current) {
            Some(self.current)
        } else {
            (0..16).find(|&i| visible(s, i))
        }
    }
    pub(super) fn name(&self, s: &Settings) -> &'static str {
        self.selected(s).map_or("Нет", |i| LABELS[i])
    }
    pub(super) fn cycle(&mut self, s: &Settings, dir: i32) {
        self.cancel();
        let from = self.selected(s).unwrap_or_default();
        for j in 1..=16 {
            let i = (from as i32 + dir * j).rem_euclid(16) as usize;
            if visible(s, i) {
                self.current = i;
                break;
            }
        }
    }
    pub(super) fn cancel(&mut self) {
        self.drag = None;
        self.last_point = None;
    }
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    fn pick(&mut self, s: &Settings, x: i32, y: i32, map: Map, rects: &[Rect; 16]) -> bool {
        for i in (0..16).rev() {
            if visible(s, i) && inside(map.project(rects[i]), x, y) {
                self.current = i;
                return true;
            }
        }
        false
    }
    pub(super) fn motion(&mut self, s: &Settings, x: i32, y: i32) -> bool {
        if self.dragging() && self.last_point == Some((x, y)) {
            return false;
        }
        self.last_point = Some((x, y));
        let displays = screens();
        let map = Map::new(&displays);
        let (px, py) = map.point(x, y);
        if let Some((dx, dy, old)) = self.drag {
            if let Some(&work) = displays.iter().find(|r| inside(**r, px, py)) {
                let next = s.snap_widget(
                    self.current,
                    Rect::new(px - dx, py - dy, old.w, old.h),
                    work,
                );
                self.drag = Some((dx, dy, next));
                return next != old;
            }
            return false;
        }
        let rects = positions(s);
        if !self.pick(s, x, y, map, &rects) {
            return false;
        }
        if !s.locked.get(self.current).copied().unwrap_or(false) {
            let r = rects[self.current];
            self.drag = Some((px - r.x, py - r.y, r));
        }
        true
    }
    fn commit(&self, s: &mut Settings, r: Rect) -> bool {
        if !visible(s, self.current) || s.locked.get(self.current).copied().unwrap_or(false) {
            return false;
        }
        if self.current < 4 {
            std::mem::replace(&mut s.panels[self.current], r) != r
        } else {
            s.extra_pos[self.current - 4].replace(r) != Some(r)
        }
    }
    pub(super) fn finish(&mut self, s: &mut Settings, x: i32, y: i32) -> bool {
        if !contains(x, y) {
            self.cancel();
            return false;
        }
        self.motion(s, x, y);
        self.last_point = None;
        let Some((_, _, r)) = self.drag.take() else {
            return false;
        };
        self.commit(s, r)
    }
    pub(super) fn click(&mut self, s: &mut Settings, x: i32, y: i32) -> bool {
        if self.dragging() {
            return self.finish(s, x, y);
        }
        let displays = screens();
        let map = Map::new(&displays);
        let rects = positions(s);
        if self.pick(s, x, y, map, &rects) {
            return false;
        }
        let Some(i) = self.selected(s) else {
            return false;
        };
        self.current = i;
        let (x, y) = map.point(x, y);
        let Some(&work) = displays.iter().find(|r| inside(**r, x, y)) else {
            return false;
        };
        let r = rects[i];
        let next = s.snap_widget(i, Rect::new(x - r.w / 2, y - r.h / 2, r.w, r.h), work);
        self.commit(s, next)
    }
    pub(super) fn draw(&self, b: &mut Pixmap, f: &Fonts, s: &Settings) {
        let displays = screens();
        let map = Map::new(&displays);
        let t = Transform::identity();
        let mut cards = positions(s);
        let selected = self.selected(s);
        if let Some((_, _, r)) = self.drag {
            cards[self.current] = r;
        }
        tile(b, 225, 148, 505, 282, [18, 12, 29, 235]);
        for display in displays {
            let r = map.project(display);
            let shape = round(r.x as f32, r.y as f32, r.w as f32, r.h as f32, 6.);
            fill(
                b,
                &shape,
                &gradient(
                    r.x as f32,
                    r.y as f32,
                    r.w as f32,
                    r.h as f32,
                    &[[66, 40, 90, 255], [34, 23, 56, 255]],
                ),
                t,
            );
            line(b, &shape, &solid([169, 145, 220, 150]), 1., t);
            if s.grid {
                let step = (s.grid_step as f32 * map.scale).max(6.) as usize;
                for x in (r.x + 4..r.right() - 3).step_by(step) {
                    for y in (r.y + 4..r.bottom() - 3).step_by(step) {
                        circle(b, x as f32, y as f32, 0.65, [184, 170, 208, 80], t);
                    }
                }
            }
        }
        for i in (0..16).filter(|i| Some(*i) != selected).chain(selected) {
            if !visible(s, i) {
                continue;
            }
            let r = map.project(cards[i]);
            if !contains(r.x + r.w / 2, r.y + r.h / 2) {
                continue;
            }
            let active = selected == Some(i);
            let shape = round(
                r.x as f32,
                r.y as f32,
                r.w as f32,
                (r.h - 1).max(2) as f32,
                3.,
            );
            fill(
                b,
                &shape,
                &solid(if active {
                    [104, 61, 126, 255]
                } else {
                    [24, 15, 37, 255]
                }),
                t,
            );
            line(b, &shape, &solid(if active { PINK } else { LILAC }), 1., t);
            if r.h > 11 {
                let size = (r.h as f32 * 0.68)
                    .min(12.)
                    .min((r.w - 3) as f32 / (LABELS[i].chars().count() as f32 * 0.66));
                if size >= 7. {
                    text(
                        b,
                        &f.semibold,
                        LABELS[i],
                        ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32),
                        size,
                        0.,
                        WHITE,
                    );
                }
            }
        }
        let caption = selected.map_or_else(
            || "Включите карточку в разделе «Виджеты»".to_owned(),
            |i| {
                let r = cards[i];
                format!(
                    "{}   ·   X {}    Y {}    ·    {} × {} px{}",
                    LABELS[i],
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    if s.locked.get(i) == Some(&true) {
                        "   ·   Закреплено"
                    } else {
                        ""
                    }
                )
            },
        );
        label(b, f, &caption, 231, 450, 13., PALE);
    }
}
pub(super) fn dock(b: &mut Pixmap, s: &Settings) {
    let h = s.dock_height;
    let w = s.dock_width;
    let x = 235 + s.dock_margin;
    let y = 437 - h / 2;
    let t = Transform::identity();
    let panel = round(x as f32, y as f32, (w * 6) as f32, h as f32, 15.);
    fill(b, &panel, &solid([22, 13, 35, 255]), t);
    line(b, &panel, &edge(W as f32, H as f32), 1.3, t);
    for (i, c) in [ICE, LILAC, PINK, WHITE, ICE, LILAC]
        .into_iter()
        .enumerate()
    {
        let cx = x + w * i as i32 + w / 2;
        if i == 0 {
            for dx in [-10, 1] {
                for dy in [-10, 1] {
                    tile(b, cx + dx, 437 + dy, 9, 9, c);
                }
            }
        } else {
            circle(b, cx as f32, 437., 10., c, t);
            circle(b, cx as f32, 437., 5., [24, 15, 37, 255], t);
        }
    }
    let right = 722 - s.dock_margin;
    tile(b, right - 72, y, 72, h, [54, 36, 77, 230]);
    for i in 0..3 {
        circle(b, (right - 54 + i * 18) as f32, 437., 3., PALE, t);
    }
}
pub(super) fn scenario(b: &mut Pixmap, f: &Fonts, s: &Settings) {
    let i = s.scene as usize;
    let app = std::path::Path::new(&s.scene_apps[i])
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Нет привязки");
    let desc = [
        "Cyber Samurai · мониторинг и часы, без спектра",
        "Палитра обложки · плеер и волна под музыку",
        "Лёд · часы, нагрузка и прогноз без спектра",
        "Obsidian · скрывает карточки, отключает уведомления",
        "Медь · приглушённый спектр и 30 FPS",
        "Synthwave · все основные карточки и частицы",
    ];
    tile(b, 225, 360, 505, 98, [46, 34, 65, 136]);
    label(b, f, desc[i], 240, 380, 14., WHITE);
    label(
        b,
        f,
        &format!(
            "Программа   ·   {}",
            app.chars().take(30).collect::<String>()
        ),
        240,
        406,
        14.,
        LILAC,
    );
    label(
        b,
        f,
        "При смене окна автосцена отменяется   ·   Ctrl+Alt+N — настройки",
        240,
        435,
        12.,
        MUTED,
    );
}

#[derive(Default)]
pub(super) struct Usage {
    last: Option<(Instant, u64)>,
    pub(super) caption: String,
}
impl Usage {
    pub(super) fn update(&mut self) -> bool {
        let now = Instant::now();
        if self
            .last
            .is_some_and(|(stamp, _)| now.duration_since(stamp).as_secs() < 1)
        {
            return false;
        }
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        unsafe {
            let process = GetCurrentProcess();
            let [mut start, mut end, mut kernel, mut user]: [FILETIME; 4] = std::mem::zeroed();
            let mut mem: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            let bytes = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            mem.cb = bytes;
            if GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user) == 0
                || GetProcessMemoryInfo(process, &mut mem, bytes) == 0
            {
                self.last = Some((now, 0));
                self.caption = "Neon Tokyo   ·   Показания недоступны".into();
                return true;
            }
            let total = ticks(kernel) + ticks(user);
            let prev = self.last.replace((now, total));
            let cpu = prev.filter(|(_, t)| *t > 0).map_or_else(
                || "…".into(),
                |(stamp, t)| {
                    let threads = std::thread::available_parallelism().map_or(1, |v| v.get());
                    let pct = total.saturating_sub(t) as f64
                        / 100000.
                        / now.duration_since(stamp).as_secs_f64()
                        / threads as f64;
                    format!("{:.2} %", pct.min(100.))
                },
            );
            self.caption = format!(
                "Neon Tokyo    ·    CPU  {}    ·    RAM  {:.1} МБ",
                cpu,
                mem.WorkingSetSize as f64 / 1048576.
            );
            true
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_handles_negative_origins_and_locks() {
        let a = Rect::new(0, 0, 2560, 1440);
        let b = Rect::new(-1920, -60, 1920, 1080);
        let m = Map::new(&[a, b]);
        let card = Rect::new(-1000, 120, 400, 150);
        let r = m.project(card);
        let (x, y) = m.point(r.x, r.y);
        assert!((x - card.x).abs() <= 5 && (y - card.y).abs() <= 5);
        let mut cfg = Settings::new(a);
        let mut editor = Editor::default();
        cfg.locked[0] = true;
        assert!(!editor.commit(&mut cfg, card));
        cfg.locked[0] = false;
        assert!(editor.commit(&mut cfg, card));
        assert_eq!(cfg.panels[0], card);
        cfg.extra[11] = true;
        editor.cycle(&cfg, -1);
        assert!(editor.commit(&mut cfg, card));
        assert_eq!(cfg.extra_pos[11], Some(card));
    }
    #[test]
    fn usage_reads_current_process_and_throttles() {
        let mut u = Usage::default();
        assert!(u.update());
        assert!(u.caption.contains("RAM"));
        assert!(!u.update());
    }
}
