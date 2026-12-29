use crate::{
    config::{Rect, Settings},
    draw::{fill, gradient, line, round, solid, text, Fonts, ICE, LILAC, PALE, PINK, WHITE},
    layer::{work_for, Layer},
    metrics::Snapshot,
};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::{HWND_BOTTOM, HWND_TOP},
};

#[derive(Default, Clone)]
struct Sample {
    processes: monitor::Processes,
    ping: Probe,
    games: Vec<sources::Game>,
    discord: [Option<bool>; 2],
    bin: Option<(u64, u64)>,
    batteries: Vec<String>,
    downloads: Option<Vec<(String, String)>>,
    folder: pages::Folder,
    notes: Vec<String>,
}

#[path = "extras_actions.rs"]
mod actions;
#[path = "extras_servers.rs"]
mod servers;
pub(crate) use servers::valid_server;
#[path = "extras_charts.rs"]
mod charts;
#[path = "extras_history.rs"]
mod history;
#[path = "extras_pages.rs"]
mod pages;
#[path = "card_sample.rs"]
mod samples;
pub(crate) use samples::card_sample;
#[path = "extras_details.rs"]
mod details;
#[path = "extras_game.rs"]
mod game;
#[path = "extras_monitor.rs"]
mod monitor;
#[path = "extras_sources.rs"]
mod sources;
#[path = "extras_stack.rs"]
mod stack;
use actions::{Probe, State};
const NAMES: [&str; 15] = [
    "Сеть",
    "Диски",
    "Батареи",
    "Загрузки",
    "Игры",
    "Заметки",
    "Steam",
    "Discord",
    "Pomodoro",
    "Быстрые действия",
    "История музыки",
    "Корзина",
    "Процессы",
    "Охлаждение",
    "Игровая сессия",
];
pub struct Extras {
    stacks: stack::Stacks,
    gaming: game::Gaming,
    press: Option<(usize, POINT, i32, i32)>,
    state: State,
    tip: details::Tip,
    probe_due: Instant,
    covered: [bool; 15],
    sample_due: [Instant; 15],
    waiting: [bool; 15],
    intervals: [u8; 19],
    rendered: [Option<Instant>; 15],
    periodic: [bool; 15],
    placement: Instant,
    front: bool,
    cards: [Option<Layer>; 15],
    dirty: [bool; 15],
    sample: Sample,
    pending: Option<Receiver<Sample>>,

    enabled: [bool; 15],
    area: Rect,
    low: std::collections::BTreeSet<String>,
    fresh: bool,
    messages: Vec<String>,
}
impl Extras {
    pub fn new() -> Self {
        Self {
            stacks: Default::default(),
            gaming: Default::default(),
            press: None,
            state: State::default(),
            tip: Default::default(),
            probe_due: Instant::now(),
            covered: [false; 15],
            sample_due: [Instant::now(); 15],
            waiting: [true; 15],
            intervals: [0; 19],
            rendered: [None; 15],
            periodic: [false; 15],
            placement: Instant::now(),
            front: false,
            cards: std::array::from_fn(|_| None),
            dirty: [true; 15],
            sample: Sample::default(),
            pending: None,

            enabled: [false; 15],
            area: Rect::default(),
            low: Default::default(),
            fresh: false,
            messages: Vec::new(),
        }
    }
    pub fn notifications(&mut self) -> Vec<String> {
        std::mem::take(&mut self.messages)
    }
    pub fn repaint(&mut self) {
        self.dirty = [true; 15];
        self.rendered = [None; 15];
        self.probe_due = Instant::now();
    }
    pub fn metrics(&mut self) {
        if self.state.pages[2] > 0 {
            self.periodic[2] = true;
        }
        for i in [0, 1, 4, 13] {
            self.periodic[i] = true
        }
        self.gaming.sampled = true;
        self.fresh = true;
    }
    pub fn down(&mut self, h: HWND, p: POINT, cfg: &Settings) -> Option<(usize, i32, i32)> {
        self.press = None;
        let i = self
            .cards
            .iter()
            .position(|c| c.as_ref().is_some_and(|card| card.hwnd == h))?;
        let r = cfg.extra_pos[i]?;
        let (x, y) = cfg.card_point(i + 4, r, (p.x, p.y));
        self.press = Some((i, p, x * 412 / r.w, y * 154 / r.h));
        Some((4 + i, p.x - r.x, p.y - r.y))
    }
    pub fn drag(&mut self, i: usize, p: POINT, dx: i32, dy: i32, cfg: &mut Settings) {
        if let Some((_, start, _, _)) = self.press {
            if (start.x - p.x).abs() <= 3 && (start.y - p.y).abs() <= 3 {
                return;
            }
            self.press = None;
        }
        if let Some(old) = cfg.extra_pos[i] {
            let proposed = Rect {
                x: p.x - dx,
                y: p.y - dy,
                ..old
            };
            let r = cfg.snap_widget(i + 4, proposed, work_for(proposed));
            if r != old {
                cfg.extra_pos[i] = Some(r);
                self.moved(cfg, i + 4);

                self.placement = Instant::now();
            }
        }
    }
    fn poll(&mut self, cfg: &Settings) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(data) => {
                    self.periodic[12] |= self.sample.processes.rows != data.processes.rows;
                    self.periodic[0] |= self.sample.ping != data.ping;
                    self.periodic[6] |= self.sample.games != data.games;
                    self.periodic[7] |= self.sample.discord != data.discord;
                    self.periodic[11] |= self.sample.bin != data.bin;
                    self.periodic[2] |= self.sample.batteries != data.batteries;
                    if self.enabled[2] {
                        update_battery_alerts(&mut self.low, &data.batteries, &mut self.messages);
                    }
                    self.periodic[3] |= self.sample.downloads != data.downloads
                        || self.sample.folder != data.folder;
                    self.periodic[5] |= self.sample.notes != data.notes;
                    self.sample = data;
                    for i in [0, 2, 3, 5, 6, 7, 11, 12] {
                        if self.waiting[i] && self.periodic[i] {
                            self.waiting[i] = false;
                            self.dirty[i] = true;
                        }
                    }
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        let now = Instant::now();
        let mut due = [false; 15];
        for i in [0, 2, 3, 5, 6, 7, 11, 12] {
            if self.enabled[i] && !self.covered[i] && now >= self.sample_due[i] {
                due[i] = true;
                let seconds = match cfg.widget_interval[i + 4] {
                    0 if i == 2 || i == 6 => 30,
                    0 => 4,
                    n => n,
                };
                self.sample_due[i] = now + Duration::from_secs(u64::from(seconds));
            }
        }
        if !due.contains(&true) {
            return;
        }
        let mut sample = self.sample.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            if due[6] {
                sample.games = sources::games();
            }
            if due[2] {
                sample.batteries = crate::connections::batteries();
            }
            if due[12] {
                sample.processes.update();
            }
            if due[0] {
                sample.ping.record(crate::connections::probe());
            }
            if due[7] {
                sample.discord = sources::discord();
            }
            if due[11] {
                sample.bin = sources::bin();
            }
            if due[3] {
                sample.folder = pages::Folder::default();
                sample.downloads =
                    downloads_folder().and_then(|path| latest(&path, &mut sample.folder));
            }
            if due[5] {
                sample.notes = read_notes(&notes_path());
            }
            let _ = tx.send(sample);
        });
    }
    pub fn tick(
        &mut self,
        cfg: &mut Settings,
        fonts: &Fonts,
        stats: Snapshot,
        area: Rect,
        front: bool,
        drag: Option<usize>,
    ) {
        let shown = std::array::from_fn(|i| !self.hidden(cfg, i + 4));
        let audio = shown[7] && self.state.pages[7] != 0 && !self.covered[7];
        self.periodic[7] |= self.state.mixer.sync(audio);
        if self.fresh {
            if cfg.extra[13] {
                self.state.energy.record(Instant::now(), &stats);
            }
            self.fresh = false;
        }
        if shown[4] {
            for (row, addr) in self.state.servers.iter_mut().zip(&cfg.game_servers) {
                self.dirty[4] |= row.poll(addr)
            }
        }
        let updated = self.enabled != shown || self.area != area;
        if updated {
            self.enabled = shown;
            self.area = area;
            self.repaint();
            self.sample_due = [Instant::now(); 15];
            self.waiting = [true; 15];
            self.covered = [false; 15];
        }
        self.periodic[8] |= self.state.timer.tick(Instant::now(), &mut self.messages);
        if self.enabled == [false; 15] {
            if updated {
                for card in &mut self.cards {
                    *card = None;
                }
            }
            return;
        }
        let now = Instant::now();
        if now >= self.probe_due {
            self.probe_due = now + Duration::from_millis(250);
            for (i, w) in self.cards.iter().enumerate() {
                let next = cfg.pause_covered
                    && self.enabled[i]
                    && w.as_ref()
                        .is_some_and(|layer| crate::efficiency::covered(layer.hwnd));
                if self.covered[i] && !next {
                    self.dirty[i] = true;
                    self.sample_due[i] = now;
                }
                self.covered[i] = next;
            }
        }
        if self.intervals != cfg.widget_interval {
            for i in 0..15 {
                if self.intervals[i + 4] != cfg.widget_interval[i + 4] {
                    self.sample_due[i] = now;
                }
            }
            self.intervals = cfg.widget_interval;
        }
        self.poll(cfg);
        // Keep Explorer recovery checks off the per-frame animation path.
        let check = updated || self.front != front || now >= self.placement;
        if check {
            self.front = front;
            self.placement = now + Duration::from_millis(250);
        }
        for (i, name) in NAMES.iter().enumerate() {
            if !self.enabled[i] {
                self.cards[i] = None;
                continue;
            }
            let card = self.cards[i]
                .get_or_insert_with(|| Layer::new(&format!("Neon Tokyo Rust · {name}"), true));
            if drag == Some(i + 4) {
                continue;
            }
            if self.covered[i] && !self.dirty[i] {
                continue;
            }
            let delay = Duration::from_secs(u64::from(cfg.widget_interval[i + 4]));
            if self.periodic[i]
                && self.rendered[i].is_none_or(|t| now.saturating_duration_since(t) >= delay)
            {
                self.dirty[i] = true;
            }
            if !check && !self.dirty[i] && cfg.extra_pos[i].is_some() {
                continue;
            }
            if self.dirty[i] || cfg.extra_pos[i].is_none() {
                let old = cfg.extra_pos[i];
                let r = match old {
                    Some(p) if (p.w, p.h) == cfg.card_size(i + 4) => {
                        if updated {
                            p.fit(work_for(p))
                        } else {
                            p
                        }
                    }
                    _ => free_slot(cfg, area, i),
                };
                cfg.extra_pos[i] = Some(r);
                let image = stack::decorated(cfg, i + 4, fonts, |fonts| {
                    render(fonts, r, i, &stats, &self.sample, &self.state)
                });
                self.rendered[i] = Some(now);
                self.periodic[i] = false;
                self.dirty[i] = !card.upload(r, &image, crate::draw::alpha(cfg, i + 4));
            }
            if let Some(r) = cfg.extra_pos[i] {
                card.place(r, if front { HWND_TOP } else { HWND_BOTTOM });
            }
        }
    }
}

pub(crate) fn layout(cfg: &Settings, area: Rect) -> [Rect; 15] {
    let mut copy = cfg.clone();
    copy.arrange_cards(area);
    for enabled in [true, false] {
        for i in 0..15 {
            if cfg.extra[i] != enabled {
                continue;
            }
            let r = match copy.extra_pos[i] {
                Some(p) if (p.w, p.h) == cfg.card_size(i + 4) => p.fit(work_for(p)),
                _ => free_slot(&copy, area, i),
            };
            copy.extra_pos[i] = Some(r);
            copy.extra[i] = true;
        }
    }
    copy.extra_pos.map(Option::unwrap_or_default)
}
fn free_slot(cfg: &Settings, area: Rect, index: usize) -> Rect {
    let (w, h) = cfg.card_size(index + 4);
    let base = Rect::new(0, 0, w, h);
    let step = base.h - (cfg.card_scale(index + 4) * 3 + 50) / 100;
    let available = |r: Rect| {
        let touches = |p: Rect| {
            r.right() > p.x
                && p.right() > r.x
                && r.bottom() > p.y + base.h - step
                && p.bottom() > r.y + base.h - step
        };
        !cfg.panels
            .iter()
            .enumerate()
            .any(|(i, p)| !cfg.hidden[i] && touches(*p))
            && !cfg
                .extra_pos
                .iter()
                .enumerate()
                .any(|(i, p)| i != index && cfg.extra[i] && p.is_some_and(touches))
    };
    for column in 0..(area.w / base.w).max(1) {
        for row in 0..=(area.h - base.h).max(0) / step {
            let r = Rect::new(
                area.right() - (column + 1) * base.w,
                area.y + row * step,
                base.w,
                base.h,
            )
            .fit(area);
            if available(r) {
                return r;
            }
        }
    }
    Rect::new(area.x, area.y + index as i32 * step, base.w, base.h).fit(area)
}

fn render(
    fonts: &Fonts,
    r: Rect,
    index: usize,
    stats: &Snapshot,
    sample: &Sample,
    state: &State,
) -> Pixmap {
    let mut b = crate::draw::card_background(r);
    let s = r.w as f32 / 412.;
    let t = Transform::from_scale(s, r.h as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    label(
        &mut b,
        [
            "СЕТЬ",
            "ДИСКИ",
            "ЗАРЯД",
            "ЗАГРУЗКИ",
            "ИГРЫ",
            "ЗАМЕТКИ",
            "STEAM",
            "DISCORD",
            "ФОКУС",
            "ДЕЙСТВИЯ",
            "МУЗЫКА",
            "КОРЗИНА",
            "ПРОЦЕССЫ",
            "ДАТЧИКИ",
            "СЕССИЯ",
        ][index],
        77.,
        29.,
        17.,
        WHITE,
    );
    let page = state.pages[index];
    let heading = match index {
        1 if page == 1 => "Диски  ·  AIDA64".into(),
        2 if page > 0 && usize::from(page) * 3 >= sample.batteries.len() => {
            "Питание  ·  AIDA64".into()
        }
        3 if page > 0 => "Обзор папки".into(),
        4 if page == 2 => "Серверы  ·  A2S".into(),
        6 if page == 1 => "Больше всего часов".into(),
        7 if page == 1 => "Микшер Windows".into(),
        14 if page == 1 => "История  ·  FPS".into(),
        14 if page == 2 => "История  ·  энергия".into(),
        0 => sample.ping.title(),
        6 => "Последние  ·  запуск".into(),
        7 => "Аудиосессии Windows".into(),
        8 => state.timer.caption().into(),
        9 => "Быстрый доступ".into(),
        10 => state.title(),
        11 => "Открыть  ›".into(),
        12 => {
            if state.memory_sort {
                "Память  ↓  /  CPU".into()
            } else {
                "Память  /  CPU  ↓".into()
            }
        }
        13 => [
            "AIDA64  ·  об/мин",
            "AIDA64  ·  охлаждение",
            "AIDA64  ·  питание",
            "CPU + GPU  ·  энергия",
        ][state.sensors as usize]
            .into(),
        14 => state.session.title(fonts, s),
        1 => "Свободно   /   Всего".into(),
        2 => "Bluetooth".into(),
        3 => "Последние файлы".into(),
        4 => stats
            .fps
            .map_or_else(|| "FPS   —".into(), |v| format!("{v} FPS")),
        _ => "На этом ПК".into(),
    };
    label(&mut b, &heading, 302., 29., 14., LILAC);
    if matches!(index, 1..=4 | 6 | 7 | 13 | 14) {
        label(&mut b, "›", 151., 28., 21., ICE);
    }
    fill(
        &mut b,
        &round(28., 49., 356., 1., 0.5),
        &solid([180, 145, 226, 76]),
        t,
    );
    match index {
        0 if state.latency => charts::ping(&mut b, fonts, t, &sample.ping),
        1 if page == 1 => pages::disks(&mut b, fonts, stats),
        2 if page > 0 && usize::from(page) * 3 >= sample.batteries.len() => {
            pages::battery(&mut b, fonts, stats, sample)
        }
        3 if page == 1 => pages::folder(&mut b, fonts, sample),
        4 if page == 2 => servers::draw(&mut b, fonts, &state.servers),
        4 if page == 1 => charts::frames(&mut b, fonts, t, stats),
        7 if page == 1 => pages::audio(&mut b, fonts, state.mixer.rows()),
        13 if state.sensors == 3 => state.energy.draw(&mut b, fonts, true),
        14 if page > 0 => state.session.hour.draw(&mut b, fonts, page == 2),
        13 if state.sensors != 0 => charts::sensors(&mut b, fonts, stats, state.sensors),
        12 => sample.processes.draw(&mut b, fonts, state.memory_sort),
        13 => monitor::cooling(&mut b, fonts, stats),
        14 => state.session.draw(&mut b, fonts),
        6..=11 => state.draw(&mut b, fonts, index, sample),
        0 => {
            for (i, x) in [114., 298.].into_iter().enumerate() {
                let color = [ICE, PINK][i];
                let (amount, units) = stats.network.map_or_else(
                    || ("—".into(), "КБ/с"),
                    |(down, up)| {
                        let val = [down, up][i];
                        let (value, units) = if val >= 1048576. {
                            (val / 1048576., "ГБ/с")
                        } else if val >= 1024. {
                            (val / 1024., "МБ/с")
                        } else {
                            (val, "КБ/с")
                        };
                        (format!("{value:.1}").replace('.', ","), units)
                    },
                );
                label(&mut b, &amount, x, 71., 26., color);
                label(
                    &mut b,
                    &format!("{}   ·   {units}", ["Приём", "Отдача"][i]),
                    x,
                    105.,
                    15.,
                    PALE,
                );
            }
            actions::network(&mut b, t, stats);
        }
        1 => {
            if stats.volumes[0].is_none() {
                label(&mut b, "Нет данных AIDA64", 206., 94., 16., PALE);
            }
            for (i, item) in stats.volumes.iter().enumerate() {
                if let Some((letter, free, total)) = item {
                    let x = 33. + 181. * (i % 2) as f32;
                    let y = 71. + 42. * (i / 2) as f32;
                    label(
                        &mut b,
                        &format!("{letter}    {free} / {total} ГБ"),
                        x + 82.,
                        y,
                        15.,
                        WHITE,
                    );
                    fill(
                        &mut b,
                        &round(x, y + 14., 164., 5., 2.5),
                        &solid([162, 131, 190, 75]),
                        t,
                    );
                    let ratio = 1. - *free as f32 / (*total).max(1) as f32;
                    if ratio > 0. {
                        fill(
                            &mut b,
                            &round(x, y + 14., 164. * ratio, 5., 2.5),
                            &gradient(
                                x,
                                0.,
                                164.,
                                0.,
                                &[ICE, if ratio >= 0.9 { PINK } else { LILAC }],
                            ),
                            t,
                        );
                    }
                }
            }
        }
        3 => {
            let files = sample.downloads.as_deref().unwrap_or_default();
            if files.is_empty() {
                label(
                    &mut b,
                    if sample.downloads.is_some() {
                        "Папка пуста"
                    } else {
                        "Папка загрузок недоступна"
                    },
                    206.,
                    95.,
                    16.,
                    PALE,
                );
            }
            for (i, (name, size)) in files.iter().enumerate() {
                let y = 69. + 28. * i as f32;
                label(&mut b, &shorten(fonts, name, s, 236.), 149., y, 15., WHITE);
                label(&mut b, size, 335., y, 14., ICE);
            }
        }
        4 => {
            let suffix =
                |n: Option<u32>, unit: &str| n.map_or_else(|| "—".into(), |v| format!("{v}{unit}"));
            let columns = [
                (
                    "GPU",
                    suffix(stats.usage[1], "%"),
                    suffix(stats.gpu_clock, " МГц"),
                ),
                ("Питание", suffix(stats.power[1], " Вт"), "GPU".into()),
                (
                    "Hotspot",
                    stats
                        .gpu_hot
                        .map_or_else(|| "—".into(), |c| format!("{c} °C")),
                    stats
                        .gpu_c
                        .map_or_else(|| "—".into(), |c| format!("GPU  {c} °C")),
                ),
            ];
            for (i, (name, value, detail)) in columns.iter().enumerate() {
                let x = 82. + i as f32 * 124.;
                label(&mut b, name, x, 66., 14., PALE);
                label(&mut b, value, x, 94., 23., [ICE, LILAC, PINK][i]);
                label(&mut b, detail, x, 124., 14., WHITE);
            }
        }
        5 => {
            if sample.notes.is_empty() {
                label(
                    &mut b,
                    "Добавьте заметку в настройках",
                    206.,
                    83.,
                    17.,
                    WHITE,
                );
                label(&mut b, "Ctrl + Alt + N", 206., 113., 14., LILAC);
            }
            for (i, note) in sample.notes.iter().take(3).enumerate() {
                let y = 69. + 28. * i as f32;
                let title = shorten(fonts, note, s, 320.);
                let width = title
                    .chars()
                    .map(|ch| crate::draw::advance(&fonts.semibold, ch, 15. * s))
                    .sum::<f32>()
                    / s;
                label(&mut b, "•", 33., y, 19., [PINK, LILAC, ICE][i]);
                label(&mut b, &title, 49. + width / 2., y, 15., WHITE);
            }
        }
        _ => {
            if sample.batteries.is_empty() {
                label(&mut b, "Нет данных о заряде", 206., 81., 18., WHITE);
                label(
                    &mut b,
                    "Проверьте подключение устройств",
                    206.,
                    112.,
                    14.,
                    PALE,
                );
            }
            for (i, device) in sample
                .batteries
                .iter()
                .skip(usize::from(page) * 3)
                .take(3)
                .enumerate()
            {
                let (name, charge) = device.rsplit_once("  ·  ").unwrap_or((device, "—"));
                let mut title = String::new();
                let mut width = 0.;
                for ch in name.chars() {
                    width += crate::draw::advance(&fonts.semibold, ch, 16. * s);
                    if width > 218. * s {
                        title.push('…');
                        break;
                    }
                    title.push(ch);
                }
                let y = 69. + 28. * i as f32;
                label(&mut b, &title, 149., y, 16., WHITE);
                let low = charge
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u8>().ok())
                    .is_some_and(|v| v < 20);
                let color = if low { PINK } else { ICE };
                label(&mut b, charge, 350., y, 16., color);
                if let Some(level) = charge
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u8>().ok())
                {
                    line(
                        &mut b,
                        &round(274., y - 6., 28., 12., 3.),
                        &solid(color),
                        1.4,
                        t,
                    );
                    fill(&mut b, &round(303., y - 2., 2., 4., 1.), &solid(color), t);
                    if level > 0 {
                        fill(
                            &mut b,
                            &round(276., y - 4., 24. * f32::from(level.min(100)) / 100., 8., 1.),
                            &solid(color),
                            t,
                        );
                    }
                }
            }
        }
    }
    b
}
#[test]
fn free_slot_avoids_existing_cards() {
    let area = Rect::new(0, 0, 2560, 1392);
    let mut cfg = Settings::new(area);
    cfg.extra = [true; 15];
    let positions = layout(&cfg, area);
    for (i, p) in positions.into_iter().enumerate() {
        let r = free_slot(&cfg, area, i);
        assert_eq!(r, p);
        assert_eq!(r.x, area.right() - 412 * (1 + (4 + i as i32) / 9));
        assert_eq!(r.y, ((4 + i as i32) % 9) * 151);
        cfg.extra_pos[i] = Some(r);
    }
}

#[test]
#[ignore = "render live optional widgets with NEON_PREVIEW_DIR"]
fn preview_extra_cards() {
    let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") else {
        return;
    };
    let fonts = Fonts::load().unwrap();
    let mut image = Pixmap::new(2060, 462).unwrap();
    let mut stats = crate::metrics::Metrics::new().sample();
    stats.traffic = std::array::from_fn(|i| {
        Some([
            10. + (i as f32 * 0.52).cos() * 6.,
            8. + (i as f32 * 0.83).sin() * 7.,
        ])
    });
    let mut sample = Sample {
        discord: sources::discord(),
        bin: sources::bin(),
        batteries: crate::connections::batteries(),
        downloads: Some(vec![("Пример.zip".into(), "17 МБ".into())]),
        notes: vec!["Образец заметки".into()],
        ..Default::default()
    };
    sample.ping.record(Some((1, Some(12))));
    for i in 0..15 {
        for scale in [65, 100, 150] {
            let r = Rect::new(0, 0, (412 * scale + 50) / 100, (154 * scale + 50) / 100);
            let card = render(&fonts, r, i, &stats, &sample, &State::default());
            assert!(
                card.pixel((r.w / 2) as u32, (r.h / 2) as u32)
                    .unwrap()
                    .alpha()
                    > 0
            );
            if scale == 100 {
                image.draw_pixmap(
                    i as i32 / 3 * 412,
                    i as i32 % 3 * 154,
                    card.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    image
        .save_png(std::path::PathBuf::from(dir).join("optional-cards.png"))
        .unwrap();
}

fn notes_path() -> std::path::PathBuf {
    crate::config::folder().join("notes.txt")
}
pub fn edit_notes() {
    let path = notes_path();
    let _ = std::fs::create_dir_all(crate::config::folder());
    let _ = std::fs::File::create_new(&path);
    if let Some(dir) = std::env::var_os("SystemRoot") {
        let exe = std::path::PathBuf::from(dir)
            .join("System32")
            .join("notepad.exe");
        let _ = std::process::Command::new(exe).arg(path).spawn();
    }
}
fn read_notes(path: &std::path::Path) -> Vec<String> {
    use std::io::Read;
    let mut raw = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(65536).read_to_end(&mut raw);
    }
    String::from_utf8_lossy(&raw)
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .take(3)
        .map(|v| v.chars().take(128).collect())
        .collect()
}
fn shorten(fonts: &Fonts, name: &str, s: f32, limit: f32) -> String {
    let mut result = String::new();
    let mut width = 0.;
    for c in name.chars().filter(|v| !v.is_control()) {
        width += crate::draw::advance(&fonts.semibold, c, 15. * s);
        if width > limit * s {
            result.push('…');
            break;
        }
        result.push(c);
    }
    result
}
fn downloads_folder() -> Option<std::path::PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY},
    };
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        path.map(std::path::PathBuf::from)
            .filter(|p| crate::desktop::local_path(p))
    }
}
fn latest(dir: &std::path::Path, folder: &mut pages::Folder) -> Option<Vec<(String, String)>> {
    let mut recent: Vec<(std::time::SystemTime, std::ffi::OsString, u64)> = Vec::new();
    for file in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(meta) = file.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let name = file.file_name();
        if name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        folder.record(meta.len(), &name);
        if recent.len() == 3 && recent[2].0 > modified {
            continue;
        }
        recent.push((modified, name, meta.len()));
        recent.sort_unstable_by(|a, b| b.cmp(a));
        recent.truncate(3);
    }
    Some(
        recent
            .into_iter()
            .map(|(_, name, bytes)| {
                let mut size = bytes as f64;
                let mut unit = "Б";
                for next in ["КБ", "МБ", "ГБ", "ТБ"] {
                    if size < 1024. {
                        break;
                    }
                    size /= 1024.;
                    unit = next;
                }
                let text = if size < 10. && bytes >= 1024 {
                    format!("{size:.1} {unit}").replace('.', ",")
                } else {
                    format!("{size:.0} {unit}")
                };
                let name = name.to_string_lossy();
                let lower = name.to_lowercase();
                let prefix = if [".crdownload", ".part", ".download"]
                    .iter()
                    .any(|suffix| lower.ends_with(suffix))
                {
                    "↓ "
                } else {
                    ""
                };
                (format!("{prefix}{name}"), text)
            })
            .collect(),
    )
}
#[test]
fn downloads_and_notes_local_only() {
    let dir = std::env::temp_dir().join(format!(
        "neon-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("a.part");
    std::fs::write(&file, b"one\n\ntwo\nthree\nfour").unwrap();
    assert_eq!(read_notes(&file), vec!["one", "two", "three"]);
    let mut folder = pages::Folder::default();
    assert_eq!(latest(&dir, &mut folder).unwrap()[0].0, "↓ a.part");
    assert_eq!(folder.partial, 1);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

fn update_battery_alerts(
    low: &mut std::collections::BTreeSet<String>,
    values: &[String],
    messages: &mut Vec<String>,
) {
    for device in values {
        let Some((name, charge)) = device.rsplit_once("  ·  ") else {
            continue;
        };
        let Some(level) = charge
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u8>().ok())
        else {
            continue;
        };
        if level <= 20 && low.insert(name.into()) {
            messages.push(format!("Низкий заряд · {name} · {level}%"));
        } else if level >= 25 {
            low.remove(name);
        }
    }
}
#[test]
fn bluetooth_alert_hysteresis() {
    let mut low = Default::default();
    let mut messages = Vec::new();
    for level in [26, 20, 19, 21, 20, 25, 20] {
        update_battery_alerts(&mut low, &[format!("Headset  ·  {level} %")], &mut messages);
    }
    assert_eq!(messages.len(), 2);
}
