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
    latency: Option<u32>,
    batteries: Vec<String>,
    downloads: Option<Vec<(String, String)>>,
    notes: Vec<String>,
}

pub struct Extras {
    cards: [Layer; 6],
    dirty: [bool; 6],
    sample: Sample,
    pending: Option<Receiver<Sample>>,
    next: Instant,
    local_next: Instant,
    enabled: [bool; 6],
    area: Rect,
    low: std::collections::BTreeSet<String>,
    messages: Vec<String>,
}
impl Extras {
    pub fn new() -> Self {
        Self {
            cards: ["Сеть", "Диски", "Батареи", "Загрузки", "Игры", "Заметки"]
                .map(|s| Layer::new(&format!("Neon Tokyo Rust · {s}"), true)),
            dirty: [true; 6],
            sample: Sample::default(),
            pending: None,
            next: Instant::now(),
            local_next: Instant::now(),
            enabled: [false; 6],
            area: Rect::default(),
            low: Default::default(),
            messages: Vec::new(),
        }
    }
    pub fn notifications(&mut self) -> Vec<String> {
        std::mem::take(&mut self.messages)
    }
    pub fn repaint(&mut self) {
        self.dirty = [true; 6];
    }
    pub fn metrics(&mut self) {
        self.dirty[0] = true;
        self.dirty[1] = true;
        self.dirty[4] = true;
    }
    pub fn down(&self, h: HWND, p: POINT, cfg: &Settings) -> Option<(usize, i32, i32)> {
        let i = self.cards.iter().position(|c| c.hwnd == h)?;
        let r = cfg.extra_pos[i]?;
        Some((4 + i, p.x - r.x, p.y - r.y))
    }
    pub fn drag(&mut self, i: usize, p: POINT, dx: i32, dy: i32, cfg: &mut Settings) {
        if let Some(old) = cfg.extra_pos[i] {
            let proposed = Rect {
                x: p.x - dx,
                y: p.y - dy,
                ..old
            };
            let r = cfg.snap_widget(i + 4, proposed, work_for(proposed));
            if r != old {
                cfg.extra_pos[i] = Some(r);
                self.cards[i].place(r, HWND_TOP);
            }
        }
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(data) => {
                    self.dirty[0] |= self.sample.latency != data.latency;
                    self.dirty[2] |= self.sample.batteries != data.batteries;
                    if self.enabled[2] {
                        update_battery_alerts(&mut self.low, &data.batteries, &mut self.messages);
                    }
                    self.dirty[3] |= self.sample.downloads != data.downloads;
                    self.dirty[5] |= self.sample.notes != data.notes;
                    self.sample = data;
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        let [network, _, battery, downloads, _, notes] = self.enabled;
        let now = Instant::now();
        let local = (downloads || notes) && now >= self.local_next;
        let remote = (network || battery) && now >= self.next;
        if !local && !remote {
            return;
        }
        if remote {
            self.next = now + Duration::from_secs(30);
        }
        if local {
            self.local_next = now + Duration::from_secs(4);
        }
        let mut sample = self.sample.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            if remote {
                let latency = if network {
                    crate::connections::gateway()
                } else {
                    None
                };
                let batteries = if battery {
                    crate::connections::batteries()
                } else {
                    Vec::new()
                };
                sample.latency = latency;
                sample.batteries = batteries;
            }
            if local {
                if downloads {
                    sample.downloads = downloads_folder().and_then(|path| latest(&path));
                }
                if notes {
                    sample.notes = read_notes(&notes_path());
                }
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
        let updated = self.enabled != cfg.extra || self.area != area;
        if updated {
            self.enabled = cfg.extra;
            self.area = area;
            self.repaint();
            self.next = Instant::now();
            self.local_next = Instant::now();
        }
        if self.enabled == [false; 6] {
            if updated {
                for card in &mut self.cards {
                    card.hide();
                }
            }
            return;
        }
        self.poll();
        for i in 0..6 {
            if !self.enabled[i] {
                self.cards[i].hide();
                continue;
            }
            if drag == Some(i + 4) {
                continue;
            }
            if self.dirty[i] || cfg.extra_pos[i].is_none() {
                let old = cfg.extra_pos[i];
                let r = match old {
                    Some(p) if p.w == cfg.panels[0].w && p.h == cfg.panels[0].h => {
                        if updated {
                            p.fit(work_for(p))
                        } else {
                            p
                        }
                    }
                    _ => free_slot(cfg, area, i),
                };
                cfg.extra_pos[i] = Some(r);
                let image = render(fonts, r, i, &stats, &self.sample);
                self.dirty[i] = !self.cards[i].upload(r, &image, 255);
            }
            if let Some(r) = cfg.extra_pos[i] {
                self.cards[i].place(r, if front { HWND_TOP } else { HWND_BOTTOM });
            }
        }
    }
}

fn free_slot(cfg: &Settings, area: Rect, index: usize) -> Rect {
    let base = cfg.panels[0];
    let step = base.h - (cfg.scale * 3 + 50) / 100;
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

fn render(fonts: &Fonts, r: Rect, index: usize, stats: &Snapshot, sample: &Sample) -> Pixmap {
    let mut b = crate::draw::card_background(r);
    let s = r.w as f32 / 412.;
    let t = Transform::from_scale(s, r.h as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    label(
        &mut b,
        ["СЕТЬ", "ДИСКИ", "ЗАРЯД", "ЗАГРУЗКИ", "ИГРЫ", "ЗАМЕТКИ"][index],
        77.,
        29.,
        17.,
        WHITE,
    );
    let heading = match index {
        0 => sample.latency.map_or_else(
            || "Шлюз   ·   —".into(),
            |ms| {
                if ms == 0 {
                    "Шлюз   ·   <1 мс".into()
                } else {
                    format!("Шлюз   ·   {ms} мс")
                }
            },
        ),
        1 => "Свободно   /   Всего".into(),
        2 => "Bluetooth".into(),
        3 => "Последние файлы".into(),
        4 => stats
            .fps
            .map_or_else(|| "FPS   —".into(), |v| format!("{v} FPS")),
        _ => "На этом ПК".into(),
    };
    label(&mut b, &heading, 302., 29., 14., LILAC);
    fill(
        &mut b,
        &round(28., 49., 356., 1., 0.5),
        &solid([180, 145, 226, 76]),
        t,
    );
    match index {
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
                label(&mut b, &amount, x, 84., 31., color);
                label(
                    &mut b,
                    &format!("{}   ·   {units}", ["Приём", "Отдача"][i]),
                    x,
                    121.,
                    15.,
                    PALE,
                );
            }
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
            for (i, device) in sample.batteries.iter().take(3).enumerate() {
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
    cfg.extra = [true; 6];
    for i in 0..6 {
        let r = free_slot(&cfg, area, i);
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
    let mut image = Pixmap::new(824, 462).unwrap();
    let stats = crate::metrics::Metrics::new().sample();
    let sample = Sample {
        latency: None,
        batteries: crate::connections::batteries(),
        downloads: Some(vec![("Пример.zip".into(), "17 МБ".into())]),
        notes: vec!["Образец заметки".into()],
    };
    for i in 0..6 {
        for scale in [65, 100, 150] {
            let r = Rect::new(0, 0, (412 * scale + 50) / 100, (154 * scale + 50) / 100);
            let card = render(&fonts, r, i, &stats, &sample);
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
    }
}
fn latest(dir: &std::path::Path) -> Option<Vec<(String, String)>> {
    let mut recent: Vec<(std::time::SystemTime, std::ffi::OsString, u64)> = Vec::new();
    for file in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(meta) = file.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if recent.len() == 3 && recent[2].0 > modified {
            continue;
        }
        let name = file.file_name();
        if name.eq_ignore_ascii_case("desktop.ini") {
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
    assert_eq!(latest(&dir).unwrap()[0].0, "↓ a.part");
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
