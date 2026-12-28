use crate::{
    config::{Rect, Settings},
    draw::{edge, fill, gradient, line, round, solid, text, Fonts, ICE, LILAC, PALE, PINK, WHITE},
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

#[derive(Default)]
struct Sample {
    latency: Option<u32>,
    batteries: Vec<String>,
}

pub struct Extras {
    cards: [Layer; 3],
    dirty: [bool; 3],
    sample: Sample,
    pending: Option<Receiver<Sample>>,
    next: Instant,
    enabled: [bool; 3],
    area: Rect,
}
impl Extras {
    pub fn new() -> Self {
        Self {
            cards: ["Сеть", "Диски", "Батареи"]
                .map(|s| Layer::new(&format!("Neon Tokyo Rust · {s}"), true)),
            dirty: [true; 3],
            sample: Sample::default(),
            pending: None,
            next: Instant::now(),
            enabled: [false; 3],
            area: Rect::default(),
        }
    }
    pub fn repaint(&mut self) {
        self.dirty = [true; 3];
    }
    pub fn metrics(&mut self) {
        self.dirty[0] = true;
        self.dirty[1] = true;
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
                    self.sample = data;
                    self.pending = None;
                    self.dirty[0] = true;
                    self.dirty[2] = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        let [network, _, battery] = self.enabled;
        if !(network || battery) || Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + Duration::from_secs(30);
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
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
            let _ = tx.send(Sample { latency, batteries });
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
        }
        if self.enabled == [false; 3] {
            if updated {
                for card in &mut self.cards {
                    card.hide();
                }
            }
            return;
        }
        self.poll();
        for i in 0..3 {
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
    let mut b = Pixmap::new(r.w as u32, r.h as u32).unwrap();
    let s = r.w as f32 / 412.;
    let t = Transform::from_scale(s, r.h as f32 / 154.);
    let bg = round(5., 5., 402., 144., 17.);
    line(&mut b, &bg, &solid([15, 4, 25, 100]), 5., t);
    fill(
        &mut b,
        &bg,
        &gradient(155., 0., 67., 154., &[[40, 22, 57, 236], [16, 11, 30, 242]]),
        t,
    );
    line(&mut b, &bg, &edge(412., 154.), 1.5, t);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    label(
        &mut b,
        ["СЕТЬ", "ДИСКИ", "ЗАРЯД"][index],
        68.,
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
        _ => "Bluetooth".into(),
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
                    width += fonts.semibold.metrics(ch, 16. * s).advance_width;
                    if width > 218. * s {
                        title.push('…');
                        break;
                    }
                    title.push(ch);
                }
                let y = 69. + 28. * i as f32;
                label(&mut b, &title, 156., y, 16., WHITE);
                let low = charge
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u8>().ok())
                    .is_some_and(|v| v < 20);
                label(&mut b, charge, 336., y, 17., if low { PINK } else { ICE });
            }
        }
    }
    b
}
#[test]
fn free_slot_avoids_existing_cards() {
    let area = Rect::new(0, 0, 2560, 1392);
    let mut cfg = Settings::new(area);
    cfg.extra = [true; 3];
    for i in 0..3 {
        let r = free_slot(&cfg, area, i);
        assert_eq!(r.x, area.right() - 412);
        assert_eq!(r.y, (4 + i as i32) * 151);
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
    let mut image = Pixmap::new(412, 462).unwrap();
    let stats = crate::metrics::Metrics::new().sample();
    let sample = Sample {
        latency: None,
        batteries: crate::connections::batteries(),
    };
    for i in 0..3 {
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
                    0,
                    i as i32 * 154,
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
