use super::*;
use windows_sys::Win32::{
    Foundation::{FILETIME, RECT},
    Graphics::Gdi::*,
    System::{ProcessStatus::*, Threading::*},
};
pub(super) const LABELS: [&str; 19] = [
    "Часы",
    "Система",
    "Погода",
    "",
    "Сеть",
    "Диски",
    "Заряд",
    "Загрузки",
    "Игры",
    "Заметки",
    "Steam",
    "Discord",
    "",
    "Действия",
    "",
    "Корзина",
    "Процессы",
    "Охлаждение",
    "",
];
pub(super) fn visible_count(s: &Settings) -> usize {
    CARD_IDS.into_iter().filter(|&i| visible(s, i)).count()
}
fn visible(s: &Settings, i: usize) -> bool {
    if i < 4 {
        i != 3 && !s.hidden[i]
    } else {
        CARD_IDS.contains(&i) && s.extra[i - 4]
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
        let scale = (484. / w).min(248. / h);
        Self {
            scale,
            x: 477. - (x as f32 + w / 2.) * scale,
            y: 280. - (y as f32 + h / 2.) * scale,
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
    inside(Rect::new(225, 148, 505, 282), x, y) || inside(Rect::new(225, 492, 505, 39), x, y)
}
fn positions(s: &Settings) -> [Rect; 19] {
    let extra = crate::extras::layout(s, area());
    std::array::from_fn(|i| if i < 4 { s.panels[i] } else { extra[i - 4] })
}
struct Miniatures {
    cfg: Settings,
    cards: [Option<Pixmap>; 19],
}
#[derive(Default)]
pub(super) struct Editor {
    protected: Option<(i32, i32, Rect, bool)>,
    cache: std::cell::RefCell<Option<Miniatures>>,
    current: usize,
    last_point: Option<(i32, i32)>,
    drag: Option<(i32, i32, Rect)>,
    resizing: Option<(i32, i32, i32, bool)>,
}
impl Editor {
    pub(super) fn selected(&self, s: &Settings) -> Option<usize> {
        if visible(s, self.current) {
            Some(self.current)
        } else {
            CARD_IDS.into_iter().find(|&i| visible(s, i))
        }
    }
    pub(super) fn name(&self, s: &Settings) -> &'static str {
        self.selected(s).map_or("Нет", |i| LABELS[i])
    }
    pub(super) fn cycle(&mut self, s: &Settings, dir: i32) {
        self.cancel();
        let from = self.selected(s).unwrap_or_default();
        for j in 1..=CARD_IDS.len() {
            let i = super::cycle(&CARD_IDS, from, dir * j as i32);
            if visible(s, i) {
                self.current = i;
                break;
            }
        }
    }
    pub(super) fn cancel(&mut self) {
        self.protected = None;
        self.drag = None;
        self.resizing = None;
        self.last_point = None;
    }
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some() || self.protected.is_some()
    }
    pub(super) fn protect(&mut self, s: &Settings, x: i32, y: i32) -> bool {
        let displays = screens();
        let map = Map::new(&displays);
        let (px, py) = map.point(x, y);
        if !displays.iter().any(|&r| inside(r, px, py)) {
            return false;
        }
        let empty = !positions(s)
            .iter()
            .enumerate()
            .any(|(i, &r)| visible(s, i) && inside(r, px, py));
        self.cancel();
        self.protected = Some((px, py, Rect::new(px, py, 0, 0), empty));
        true
    }
    fn pick(&mut self, s: &Settings, x: i32, y: i32, map: Map, rects: &[Rect; 19]) -> bool {
        for i in CARD_IDS.into_iter().rev() {
            if visible(s, i) && inside(map.project(rects[i]), x, y) {
                self.current = i;
                return true;
            }
        }
        false
    }
    pub(super) fn motion(&mut self, s: &Settings, x: i32, y: i32) -> bool {
        if y >= 430 {
            return false;
        }
        if self.dragging() && self.last_point == Some((x, y)) {
            return false;
        }
        self.last_point = Some((x, y));
        let displays = screens();
        let map = Map::new(&displays);
        let (px, py) = map.point(x, y);
        if let Some((sx, sy, r, _)) = self.protected.as_mut() {
            let next = Rect::new(px.min(*sx), py.min(*sy), (px - *sx).abs(), (py - *sy).abs());
            return std::mem::replace(r, next) != next;
        }
        if let Some((dx, dy, old)) = self.drag {
            if let Some((sx, sy, scale, left)) = self.resizing {
                let sign = if left { -1 } else { 1 };
                let delta =
                    ((px - sx) * 412 * sign + (py - sy) * 154) as f32 / (412. * 412. + 154. * 154.);
                let scale =
                    (((scale as f32 + delta * 100.) / 5.).round() as i32 * 5).clamp(65, 150);
                let width = (scale * 412 + 50) / 100;
                let next = Rect::new(
                    if left { old.right() - width } else { old.x },
                    old.y,
                    width,
                    (scale * 154 + 50) / 100,
                );
                self.drag = Some((dx, dy, next));
                return next != old;
            }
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
        if let Some(i) = self.selected(s) {
            let card = map.project(rects[i]);
            let left = card.x + card.w / 2 > 477;
            let grip = if left { card.x + 4 } else { card.right() - 4 };
            if (x - grip).abs() <= 7
                && (y - card.bottom() + 4).abs() <= 7
                && s.locked.get(i) != Some(&true)
            {
                self.current = i;
                self.drag = Some((0, 0, rects[i]));
                self.resizing = Some((px, py, s.card_scale(i), left));
                return true;
            }
        }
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
        let group = s.stacks[self.current];
        if group != 0 && (0..3).any(|i| s.stacks[i] == group && s.locked[i]) {
            return false;
        }
        if s.column[self.current] && (0..3).any(|i| s.column[i] && s.locked[i]) {
            return false;
        }
        if self.resizing.is_some() || s.column[self.current] {
            let old = s.clone();
            if self.resizing.is_some() {
                let scale = ((r.w * 100 + 206) / 412).clamp(65, 150) as u8;
                if scale as i32 == s.card_scale(self.current) {
                    return false;
                }
                for j in CARD_IDS {
                    if j == self.current
                        || (s.column[self.current] && s.column[j])
                        || (group != 0 && s.stacks[j] == group)
                    {
                        s.widget_scale[j] = scale;
                    }
                }
            }
            s.move_card(self.current, r, crate::layer::work_for(r));
            return *s != old;
        }
        let mut changed = false;
        for i in CARD_IDS {
            if i == self.current || (group != 0 && s.stacks[i] == group) {
                changed |= if i < 4 {
                    std::mem::replace(&mut s.panels[i], r) != r
                } else {
                    s.extra_pos[i - 4].replace(r) != Some(r)
                };
            }
        }
        changed
    }
    pub(super) fn finish(&mut self, s: &mut Settings, x: i32, y: i32) -> bool {
        if y >= 430 || !contains(x, y) {
            self.cancel();
            return false;
        }
        self.motion(s, x, y);
        self.last_point = None;
        if let Some((_, _, r, empty)) = self.protected.take() {
            let next = if r.w >= 16 && r.h >= 16 {
                Some(r)
            } else if empty && r.w < 16 && r.h < 16 {
                None
            } else {
                return false;
            };
            return std::mem::replace(&mut s.protected, next) != next;
        }
        let Some((_, _, r)) = self.drag.take() else {
            return false;
        };
        let separate = s.magnetic
            && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0
            && self.resizing.is_none();
        let detached = s.detach(self.current, separate);
        let mut result = self.commit(s, r) || detached;
        if result && !separate && self.resizing.is_none() {
            result |= s.attach(self.current);
        }
        self.resizing = None;
        result
    }
    pub(super) fn click(&mut self, s: &mut Settings, x: i32, y: i32) -> bool {
        if self.dragging() {
            return self.finish(s, x, y);
        }
        if y >= 492 {
            return size_panel(s, x);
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
        let mut cache = self.cache.borrow_mut();
        if cache.as_ref().is_none_or(|v| v.cfg != *s) {
            *cache = Some(Miniatures {
                cfg: s.clone(),
                cards: Default::default(),
            })
        }
        let cache = cache.as_mut().unwrap();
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
            if s.wallpaper_preview {
                crate::backdrop::draw(b, r);
            }
            line(b, &shape, &solid([169, 145, 220, 150]), 1., t);
            if s.panel_mode == PanelMode::Custom && r.w > 70 && r.bottom() < 415 {
                mini_panel(b, r, s);
            }
            if s.grid {
                let step = (s.grid_step as f32 * map.scale).max(6.) as usize;
                for x in (r.x + 4..r.right() - 3).step_by(step) {
                    for y in (r.y + 4..r.bottom() - 3).step_by(step) {
                        circle(b, x as f32, y as f32, 0.65, [184, 170, 208, 80], t);
                    }
                }
            }
        }
        if let Some(region) = self.protected.map(|p| p.2).or(s.protected) {
            let r = map.project(region);
            let x = r.x.max(225);
            let y = r.y.max(148);
            let w = r.right().min(730) - x;
            let h = r.bottom().min(430) - y;
            if w > 1 && h > 1 {
                let path = round(x as f32, y as f32, w as f32, h as f32, 3.);
                fill(b, &path, &solid([255, 87, 187, 57]), t);
                line(b, &path, &solid(PINK), 1.6, t);
                if w > 100 && h > 28 {
                    label(b, f, "Без карточек", x + 8, y + 12, 12., WHITE);
                }
            }
        }
        for i in CARD_IDS
            .into_iter()
            .filter(|i| Some(*i) != selected)
            .chain(selected)
        {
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
            if r.w >= 46 && r.h >= 16 {
                let image =
                    cache.cards[i].get_or_insert_with(|| crate::extras::card_sample(f, s, i));
                let tr = Transform::from_scale(r.w as f32 / 412., (r.h - 1) as f32 / 150.)
                    .post_translate(r.x as f32, r.y as f32);
                b.draw_pixmap(
                    0,
                    0,
                    image.as_ref(),
                    &tiny_skia::PixmapPaint {
                        quality: tiny_skia::FilterQuality::Bilinear,
                        ..Default::default()
                    },
                    tr,
                    None,
                );
                if active {
                    line(b, &shape, &solid(PINK), 1.6, t);
                }
            } else if r.h > 11 {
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
        if let Some(i) = selected {
            if s.locked.get(i) != Some(&true) {
                let r = map.project(cards[i]);
                circle(
                    b,
                    if self
                        .resizing
                        .map_or(r.x + r.w / 2 > 477, |(_, _, _, left)| left)
                    {
                        r.x + 4
                    } else {
                        r.right() - 4
                    } as f32,
                    (r.bottom() - 4) as f32,
                    5.,
                    WHITE,
                    t,
                );
                circle(
                    b,
                    if self
                        .resizing
                        .map_or(r.x + r.w / 2 > 477, |(_, _, _, left)| left)
                    {
                        r.x + 4
                    } else {
                        r.right() - 4
                    } as f32,
                    (r.bottom() - 4) as f32,
                    3.,
                    PINK,
                    t,
                );
                label(
                    b,
                    f,
                    "Ctrl + рамка — защита зоны. Ctrl + клик по пустому месту — сброс.",
                    231,
                    475,
                    13.,
                    MUTED,
                );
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
        for (i, (key, val)) in [
            ("Шаг", s.dock_width),
            ("Высота", s.dock_height),
            ("Край", s.dock_margin),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 225 + i as i32 * 170;
            tile(b, x, 492, 165, 36, [45, 31, 66, 235]);
            text(
                b,
                &f.semibold,
                &format!("{key}   {val}"),
                ((x + 82) as f32, 509.),
                14.,
                0.,
                PALE,
            );
            for (dx, sign) in [(17, "−"), (147, "+")] {
                circle(b, (x + dx) as f32, 510., 13., [85, 58, 118, 180], t);
                text(
                    b,
                    &f.semibold,
                    sign,
                    ((x + dx) as f32, 509.),
                    15.,
                    0.,
                    WHITE,
                );
            }
        }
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
        "Эффекты подсветки и визуализация системного звука",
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

#[derive(Default)]
pub(super) struct Frames {
    values: std::collections::VecDeque<f32>,
}
impl Frames {
    pub(super) fn sample(&mut self, ms: f32) {
        if !ms.is_finite() || ms <= 0. {
            return;
        }
        if self.values.len() == 120 {
            self.values.pop_front();
        }
        self.values.push_back(ms);
    }
    fn stats(&self) -> Option<(f32, f32)> {
        if self.values.is_empty() {
            return None;
        }
        let mut sorted = self.values.iter().copied().collect::<Vec<_>>();
        sorted.sort_unstable_by(f32::total_cmp);
        let avg = sorted.iter().sum::<f32>() / sorted.len() as f32;
        Some((avg, sorted[(sorted.len() * 95).div_ceil(100) - 1]))
    }
    pub(super) fn draw(&self, b: &mut Pixmap, f: &Fonts, fps: u32) {
        tile(b, 225, 465, 505, 62, [29, 20, 45, 220]);
        let Some((avg, p95)) = self.stats() else {
            label(b, f, "Время кадра · ожидание анимации", 240, 495, 14., PALE);
            return;
        };
        label(b, f, &format!("Кадр   {avg:.1} мс"), 239, 483, 14., WHITE);
        label(b, f, &format!("P95    {p95:.1} мс"), 239, 506, 13., MUTED);
        let budget = 1000. / fps.max(1) as f32;
        let ceiling = (budget * 2.).max(p95);
        for (i, &sample) in self.values.iter().rev().enumerate() {
            let h = (sample / ceiling * 40.).clamp(2., 40.);
            let shape = round(714. - 3. * i as f32, 517. - h, 2., h, 1.);
            fill(
                b,
                &shape,
                &solid(if sample > budget * 1.25 { PINK } else { ICE }),
                Transform::identity(),
            );
        }
    }
}

#[test]
fn frame_history_is_bounded_and_ignores_invalid_samples() {
    let mut frames = Frames::default();
    for x in [0., -1., f32::NAN, f32::INFINITY] {
        frames.sample(x)
    }
    assert_eq!(frames.stats(), None);
    for _ in 0..200 {
        frames.sample(10.);
    }
    for _ in 0..12 {
        frames.sample(20.);
    }
    assert_eq!(frames.values.len(), 120);
    assert_eq!(frames.stats(), Some((11., 20.)));
}
#[test]
fn protected_region_uses_monitor_coordinates_and_click_clears() {
    let displays = screens();
    let map = Map::new(&displays);
    let r = map.project(displays[0]);
    if r.w < 60 || r.h < 60 {
        return;
    }
    let mut s = Settings::new(displays[0]);
    s.hidden = [true; 4];
    s.extra.fill(false);
    let mut editor = Editor::default();
    let x = r.x + 15;
    let y = r.y + 15;
    assert!(editor.protect(&s, x + 30, y + 30));
    assert!(editor.finish(&mut s, x, y));
    let p = s.protected.unwrap();
    let (a, b) = map.point(x, y);
    assert_eq!((p.x, p.y), (a, b));
    assert!(editor.protect(&s, x, y));
    assert!(editor.finish(&mut s, x, y));
    assert!(s.protected.is_none());
}
#[test]
fn stack_moves_all_members_and_respects_locked_anchors() {
    let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
    s.stacks[0] = 1;
    s.stacks[17] = 1;
    let card = Rect::new(50, 50, 412, 154);
    let editor = Editor::default();
    assert!(editor.commit(&mut s, card));
    assert_eq!(s.extra_pos[13], Some(card));
    s.locked[0] = true;
    s.extra[13] = true;
    let editor = Editor {
        current: 17,
        ..Default::default()
    };
    assert!(!editor.commit(&mut s, Rect::new(120, 50, 412, 154)));
    assert_eq!(s.panels[0], card);
}

fn size_panel(s: &mut Settings, x: i32) -> bool {
    if !(225..730).contains(&x) {
        return false;
    }
    let id = (x - 225) / 170;
    let dx = match (x - 225) % 170 {
        0..=34 => -1,
        130..=164 => 1,
        _ => return false,
    };
    let (field, min, max, step) = match id {
        0 => (&mut s.dock_width, 38, 58, 2),
        1 => (&mut s.dock_height, 40, 48, 1),
        _ => (&mut s.dock_margin, 0, 28, 1),
    };
    let prev = *field;
    *field = (prev + step * dx).clamp(min, max);
    *field != prev
}
fn mini_panel(b: &mut Pixmap, work: Rect, s: &Settings) {
    let t = Transform::identity();
    let w = work.w as f32;
    let x = work.x as f32;
    let y = work.bottom() as f32;
    let h = 4. + (s.dock_height - 40) as f32 * 0.52;
    let step = (s.dock_width as f32 * 0.19).min(w / 26.);
    let len = step * 14. + 6.;
    let start = x + (w - len) * 0.5;
    let tw = (w * 0.115).min(51.);
    draw_strip(b, x, y, w, 11., 1., false);
    draw_strip(b, start, y + (11. - h) / 2., len, h, 3., true);
    let right = x + w - tw - 1. - s.dock_margin as f32 * 0.2;
    draw_strip(b, right, y + (11. - h) / 2., tw, h, 3., true);
    for j in 0..14 {
        let ink = [ICE, PALE, LILAC, PINK][j % 4];
        circle(
            b,
            start + 3. + (j as f32 + 0.5) * step,
            y + 5.5,
            (step * 0.26).min(h * 0.3),
            ink,
            t,
        );
    }
    for j in 1..5 {
        circle(b, right + tw * j as f32 / 5., y + 5.5, 0.9, PALE, t);
    }
}
fn draw_strip(b: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, stroke: bool) {
    let shape = round(x, y, w, h, r);
    fill(b, &shape, &solid([26, 17, 40, 250]), Transform::identity());
    if stroke {
        line(
            b,
            &shape,
            &gradient(x, y, w, 0., &[LILAC, PINK, ICE]),
            0.8,
            Transform::identity(),
        )
    }
}
#[test]
fn editor_panel_size_buttons_respect_limits() {
    let mut s = Settings::new(Rect::new(0, 0, 2560, 1440));
    let old = s.panels;
    for _ in 0..60 {
        size_panel(&mut s, 372);
        size_panel(&mut s, 414);
        size_panel(&mut s, 712);
    }
    assert_eq!((s.dock_width, s.dock_height, s.dock_margin), (58, 40, 28));
    assert_eq!(s.panels, old);
    assert!(!size_panel(&mut s, 315));
}
