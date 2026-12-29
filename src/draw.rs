use crate::{
    config::Rect as BoxPx,
    weather::{Forecast, DAYS, MONTHS},
};
use chrono::{Datelike, Duration, NaiveDateTime, Timelike};
use fontdue::Font;
use std::{fs, path::PathBuf};
use tiny_skia::*;

pub(crate) type Ink = [u8; 4];
pub(crate) const WHITE: Ink = [255, 255, 255, 255];
pub(crate) const ICE: Ink = [149, 173, 255, 255];
pub(crate) const LILAC: Ink = [179, 142, 255, 255];
pub(crate) const PINK: Ink = [255, 87, 187, 255];
pub(crate) const PALE: Ink = [231, 212, 255, 255];
pub(crate) fn color(c: Ink) -> Color {
    let [r, g, b, a] = crate::palette::map(c);
    Color::from_rgba8(r, g, b, a)
}
pub(crate) fn solid(c: Ink) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(color(c)),
        ..Default::default()
    }
}
pub(crate) fn gradient(x: f32, y: f32, w: f32, h: f32, inks: &[Ink]) -> Paint<'static> {
    let stops = crate::palette::custom_stops(inks).unwrap_or_else(|| {
        let inks = crate::palette::gradient_inks(inks);
        inks.iter()
            .enumerate()
            .map(|(i, c)| GradientStop::new(i as f32 / (inks.len() - 1) as f32, color(*c)))
            .collect()
    });
    Paint {
        shader: LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + w, y + h),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap(),
        ..Default::default()
    }
}
pub(crate) fn edge(w: f32, h: f32) -> Paint<'static> {
    gradient(
        0.,
        0.,
        w,
        h,
        &[
            LILAC,
            [134, 105, 203, 255],
            [226, 104, 202, 255],
            PINK,
            LILAC,
        ],
    )
}
pub(crate) fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut p = PathBuilder::new();
    let b = y + h;
    let a = x + w;
    let r = crate::palette::radius(r).min(w / 2.).min(h / 2.);
    let k = r * 0.448;
    p.move_to(x + r, y);
    p.line_to(a - r, y);
    p.cubic_to(a - k, y, a, y + k, a, y + r);
    p.line_to(a, b - r);
    p.cubic_to(a, b - k, a - k, b, a - r, b);
    p.line_to(x + r, b);
    p.cubic_to(x + k, b, x, b - k, x, b - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish().unwrap()
}
pub(crate) fn line(b: &mut Pixmap, path: &Path, paint: &Paint, width: f32, t: Transform) {
    b.stroke_path(
        path,
        paint,
        &Stroke {
            width,
            line_cap: LineCap::Round,
            ..Default::default()
        },
        t,
        None,
    )
}
pub(crate) fn fill(b: &mut Pixmap, path: &Path, paint: &Paint, t: Transform) {
    b.fill_path(path, paint, FillRule::Winding, t, None)
}
pub(crate) fn circle(b: &mut Pixmap, x: f32, y: f32, r: f32, c: Ink, t: Transform) {
    fill(b, &PathBuilder::from_circle(x, y, r).unwrap(), &solid(c), t)
}
pub fn local() -> NaiveDateTime {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    chrono::NaiveDate::from_ymd_opt(t.wYear as i32, t.wMonth as u32, t.wDay as u32)
        .unwrap()
        .and_hms_opt(t.wHour as u32, t.wMinute as u32, 0)
        .unwrap()
}
mod clock;
mod feedback;
mod sky;
pub(crate) use feedback::{alpha, bass, user_font};
#[derive(Clone, Copy, Default)]
struct CardOptions {
    clock_12h: bool,
    clock_style: u8,
    short_date: bool,
    relative_days: bool,
    hide_cover: bool,
    gauge: bool,
    metric_order: u8,
    cover_blur: bool,
    player_bars: bool,
}
impl CardOptions {
    fn relative_day(self, index: usize) -> Option<&'static str> {
        match (self.relative_days, index) {
            (true, 0) => Some("Сегодня"),
            (true, 1) => Some("Завтра"),
            _ => None,
        }
    }
    fn clock_hour(self, now: NaiveDateTime) -> (u32, Option<&'static str>) {
        if self.clock_12h {
            let (pm, hour) = now.hour12();
            (hour, Some(if pm { "PM" } else { "AM" }))
        } else {
            (now.hour(), None)
        }
    }
}
pub struct Fonts {
    options: CardOptions,
    pub(crate) light: std::sync::Arc<Font>,
    pub(crate) semibold: std::sync::Arc<Font>,
}
impl Fonts {
    pub fn load() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
        let get = |name: &str| {
            Font::from_bytes(
                fs::read(dir.join(name))
                    .or_else(|_| fs::read(dir.join("segoeui.ttf")))
                    .ok()?,
                Default::default(),
            )
            .ok()
        };
        std::thread::scope(|s| {
            let light = s.spawn(|| get("segoeuil.ttf"));
            let semibold = get("seguisb.ttf")?;
            Some(Self {
                options: CardOptions::default(),
                light: light.join().ok()??.into(),
                semibold: semibold.into(),
            })
        })
    }
    pub fn card(
        &self,
        i: usize,
        r: BoxPx,
        stats: crate::metrics::Snapshot,
        data: Option<&Forecast>,
        offline: bool,
    ) -> Pixmap {
        let mut b = self.card_base(i, r, stats, data, offline);
        if i == 1 && card_page(1) == 0 {
            self.sample_bars(&mut b, &stats);
        }
        b
    }
    pub(crate) fn card_base(
        &self,
        i: usize,
        r: BoxPx,
        stats: crate::metrics::Snapshot,
        data: Option<&Forecast>,
        offline: bool,
    ) -> Pixmap {
        self.card_frame(i, r, stats, data, offline, None)
    }
    // A settings preview must never show a live calendar, event or alternate page.
    pub(crate) fn card_frame(
        &self,
        i: usize,
        r: BoxPx,
        stats: crate::metrics::Snapshot,
        data: Option<&Forecast>,
        offline: bool,
        preview: Option<NaiveDateTime>,
    ) -> Pixmap {
        let mut b = card_background(r);
        let s = r.w as f32 / 412.;
        let t = Transform::from_scale(s, r.h as f32 / 154.);
        let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c: Ink| {
            let font = if size > 80. {
                &self.light
            } else {
                &self.semibold
            };
            let spacing = if size > 80. {
                5.
            } else if i == 0 {
                4.
            } else {
                0.
            };
            text(b, font, txt, (x * s, y * s), size * s, spacing * s, c);
        };
        if i == 1 && preview.is_none() {
            let mut pages = CARD_PAGES.get();
            pages[1] = available_monitor_page(&stats, pages[1]);
            CARD_PAGES.set(pages);
        }
        let page = if preview.is_some() { 0 } else { card_page(i) };
        if page > 0 {
            self.extra_card(&mut b, i, page, stats, data, offline);
            return b;
        }
        match i {
            0 => {
                let now = preview.unwrap_or_else(local);
                if self.options.clock_style != 0 {
                    clock::face(self, &mut b, t, now);
                    return b;
                }
                let (hour, suffix) = self.options.clock_hour(now);
                let shift = if suffix.is_some() { 20. } else { 0. };
                label(&mut b, &format!("{hour:02}"), 125. - shift, 59., 94., WHITE);
                label(
                    &mut b,
                    &format!("{:02}", now.minute()),
                    287. - shift,
                    59.,
                    94.,
                    WHITE,
                );
                for y in [47., 74.] {
                    circle(&mut b, 206. - shift, y, 4., PINK, t)
                }
                if let Some(period) = suffix {
                    fill(
                        &mut b,
                        &round(332., 47., 49., 26., 9.),
                        &solid([176, 129, 244, 48]),
                        t,
                    );
                    label(&mut b, period, 356.5, 60., 14., LILAC);
                }
                let date = if self.options.short_date {
                    now.format("%d.%m.%Y").to_string()
                } else {
                    format!(
                        "{}  /  {:02} {}",
                        DAYS[now.weekday().num_days_from_monday() as usize],
                        now.day(),
                        MONTHS[now.month0() as usize].to_uppercase()
                    )
                };
                label(&mut b, &date, 206., 113., 20., PALE);
                fill(
                    &mut b,
                    &round(154., 134., 104., 3., 1.5),
                    &edge(412., 0.),
                    t,
                );
            }
            1 => trends::overview(self, &mut b, &stats),
            _ => {
                if let Some(f) = data {
                    let c = f.condition.to_lowercase();
                    let frame = if preview.is_some() {
                        0
                    } else {
                        WEATHER_FRAME.get()
                    };
                    let phase = frame as f32 * std::f32::consts::TAU / 16.;
                    let shift = phase.sin() * 2.;
                    let clear = c.contains("ясно") || c.contains("малообл");
                    if clear {
                        circle(&mut b, 43., 33., 12., PALE, t);
                        if f.night {
                            circle(&mut b, 48. + shift, 28., 10., [40, 22, 57, 255], t);
                        } else {
                            for i in 0..8 {
                                let a = i as f32 * std::f32::consts::FRAC_PI_4 + phase / 8.;
                                circle(
                                    &mut b,
                                    43. + 16. * a.cos(),
                                    33. + 16. * a.sin(),
                                    1.7,
                                    LILAC,
                                    t,
                                )
                            }
                        }
                    } else {
                        let mut cloud = PathBuilder::new();
                        cloud.move_to(32., 42.);
                        cloud.cubic_to(20., 42., 22., 30., 32., 29.);
                        cloud.cubic_to(36., 15., 49., 18., 53., 29.);
                        cloud.cubic_to(64., 29., 64., 42., 54., 42.);
                        cloud.close();
                        line(
                            &mut b,
                            &cloud.finish().unwrap(),
                            &solid(LILAC),
                            2.4,
                            t.pre_translate(shift, 0.),
                        );
                        if c.contains("дожд") || c.contains("снег") {
                            for (i, x) in [35., 43., 51.].into_iter().enumerate() {
                                let p =
                                    (phase * 0.5 / std::f32::consts::PI + i as f32 / 3.).fract();
                                let y = 45. + 9. * p;
                                let intensity = (std::f32::consts::PI * p).sin();
                                let ink = [ICE[0], ICE[1], ICE[2], (100. + intensity * 155.) as u8];
                                if c.contains("дожд") {
                                    let mut drop = PathBuilder::new();
                                    drop.move_to(x + 1., y - 1.5);
                                    drop.line_to(x - 1., y + 1.5);
                                    line(&mut b, &drop.finish().unwrap(), &solid(ink), 1.6, t);
                                } else {
                                    circle(&mut b, x + shift, y, 1. + intensity, ink, t);
                                }
                            }
                        }
                    }
                    label(&mut b, "Ульяновск", 124., 33., 21., WHITE);
                    let desc = if offline {
                        format!("кэш {}", f.at.format("%H:%M"))
                    } else if c.contains("проясн") {
                        "Облачно".into()
                    } else {
                        f.condition.clone()
                    };
                    let fs = (150. / desc.chars().count().max(1) as f32).clamp(10., 14.);
                    label(
                        &mut b,
                        &desc,
                        239.,
                        34.,
                        fs,
                        if offline { PINK } else { PALE },
                    );
                    label(&mut b, &format!("{}C", temp(f.temp)), 345., 32., 29., PINK);
                    for (x, y, w, h) in [
                        (25., 59., 362., 1.),
                        (145., 72., 1., 60.),
                        (267., 72., 1., 60.),
                    ] {
                        b.fill_rect(
                            Rect::from_xywh(x, y, w, h).unwrap(),
                            &solid([191, 145, 235, 68]),
                            t,
                            None,
                        );
                    }
                    for (j, d) in f.days.iter().enumerate() {
                        let a = f.at + Duration::days(j as i64);
                        let x = 84. + 122. * j as f32;
                        label(
                            &mut b,
                            &self.options.relative_day(j).map_or_else(
                                || {
                                    format!(
                                        "{} {}",
                                        DAYS[a.weekday().num_days_from_monday() as usize],
                                        a.format("%d.%m")
                                    )
                                },
                                str::to_owned,
                            ),
                            x,
                            78.,
                            15.,
                            LILAC,
                        );
                        label(
                            &mut b,
                            &format!("{} / {}", temp(d.low), temp(d.high)),
                            x,
                            103.,
                            19.,
                            WHITE,
                        );
                        label(
                            &mut b,
                            d.wet(),
                            x,
                            129.,
                            14.,
                            if d.wet() == "Сухо" { PALE } else { ICE },
                        );
                    }
                } else {
                    label(&mut b, "Ульяновск", 206., 55., 22., WHITE);
                    label(
                        &mut b,
                        if offline {
                            "Прогноз временно недоступен"
                        } else {
                            "Обновление прогноза…"
                        },
                        206.,
                        98.,
                        16.,
                        LILAC,
                    );
                }
            }
        }
        b
    }
}
fn temp(n: i32) -> String {
    if n == 0 {
        "0°".to_string()
    } else {
        format!("{n:+}°").replace('-', "−")
    }
}

pub(crate) fn meters(
    b: &mut Pixmap,
    values: [f32; 3],
    cfg: &crate::config::Settings,
    vram: Option<crate::metrics::Memory>,
) {
    crate::palette::with_card(cfg, 1, false, || {
        if card_page(1) == 4 {
            trends::thermal_head(b);
            return;
        }
        if card_page(1) != 0 {
            return;
        }
        let [a, c, d] = values;
        trends::bars(
            b,
            [
                a,
                c,
                d,
                crate::metrics::memory_usage(vram).unwrap_or_default() as f32,
            ],
            cfg.metric_order,
            cfg.gauge,
        )
    })
}
impl Fonts {
    pub(crate) fn sample_bars(&self, b: &mut Pixmap, s: &crate::metrics::Snapshot) {
        trends::bars(
            b,
            s.loads().map(|n| n.unwrap_or_default() as f32),
            self.options.metric_order,
            self.options.gauge,
        )
    }
}

// Glyph masks are blended directly into the premultiplied RGBA buffer.
pub(crate) fn text(
    b: &mut Pixmap,
    font: &Font,
    txt: &str,
    center: (f32, f32),
    size: f32,
    spacing: f32,
    c: Ink,
) {
    // Glyphs bypass tiny-skia paints, so apply the active theme here once.
    let c = crate::palette::map(c);
    GLYPHS.with_borrow_mut(|cache| {
        let width = txt
            .chars()
            .map(|ch| cache.get(font, ch, size).0.advance_width + spacing)
            .sum::<f32>()
            - spacing;
        let mut x = center.0 - width * 0.5;
        let baseline = (center.1 + size * 0.35).round() as i32;
        let w = b.width() as usize;
        let h = b.height() as i32;
        let bytes = b.data_mut();
        for ch in txt.chars() {
            let (m, alpha) = cache.get(font, ch, size);
            let x0 = x.round() as i32 + m.xmin;
            let y0 = baseline - m.height as i32 - m.ymin;
            x += m.advance_width + spacing;
            let left = (-x0).max(0) as usize;
            let right = m.width.min((w as i32 - x0).max(0) as usize);
            if left >= right {
                continue;
            }
            for (row, mask) in alpha.chunks_exact(m.width).enumerate() {
                let y = y0 + row as i32;
                if !(0..h).contains(&y) {
                    continue;
                }
                let offset = (y as usize * w + (x0 + left as i32) as usize) * 4;
                let dst = &mut bytes[offset..offset + 4 * (right - left)];
                for (pixel, &opacity) in dst
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&mask[left..right])
                {
                    if opacity == 0 {
                        continue;
                    }
                    if opacity == 255 {
                        *pixel = c;
                        continue;
                    }
                    let a = u32::from(opacity);
                    for (dst, ink) in pixel.iter_mut().zip(c) {
                        *dst =
                            ((u32::from(ink) * a + u32::from(*dst) * (255 - a) + 127) / 255) as u8;
                    }
                }
            }
        }
    })
}

type GlyphKey = (usize, char, u32);
type Glyph = (fontdue::Metrics, Box<[u8]>);
#[derive(Default)]
struct Glyphs {
    entries: std::collections::HashMap<GlyphKey, Glyph>,
    order: std::collections::VecDeque<GlyphKey>,
    bytes: usize,
}
impl Glyphs {
    fn get(&mut self, font: &Font, ch: char, size: f32) -> &Glyph {
        let key = (font.file_hash(), ch, size.to_bits());
        if !self.entries.contains_key(&key) {
            let (m, mask) = font.rasterize(ch, size);
            while self.bytes + mask.len() > 2 * 1024 * 1024 || self.entries.len() >= 2048 {
                let Some(old) = self.order.pop_front() else {
                    break;
                };
                self.bytes -= self.entries.remove(&old).unwrap().1.len();
            }
            self.bytes += mask.len();
            self.order.push_back(key);
            self.entries.insert(key, (m, mask.into_boxed_slice()));
        }
        &self.entries[&key]
    }
}
pub(crate) fn advance(font: &Font, ch: char, size: f32) -> f32 {
    GLYPHS.with_borrow_mut(|cache| cache.get(font, ch, size).0.advance_width)
}
type BackgroundKey = (
    i32,
    i32,
    u32,
    (bool, u8, bool),
    [Ink; 8],
    usize,
    (u8, u8, Vec<[u8; 3]>),
);
// Preserve the rounded outline, shadow and gradient together. Individually
// scaled widgets used to evict each other's background on every refresh.
const BG_BYTES: usize = 2 * 1024 * 1024;
const BG_SLOTS: usize = 4;
thread_local! {
    static GLYPHS:std::cell::RefCell<Glyphs>=std::cell::RefCell::new(Glyphs::default());
    static BACKGROUND:std::cell::RefCell<Vec<(BackgroundKey,Pixmap)>>=const{std::cell::RefCell::new(Vec::new())};
}
pub(crate) fn card_background(r: BoxPx) -> Pixmap {
    if crate::palette::isolated() {
        return Pixmap::new(r.w as u32, r.h as u32).unwrap();
    }
    let detail = crate::palette::detail();
    let (stroke, blur) = (detail.0, detail.1);
    let key = (
        r.w,
        r.h,
        crate::palette::radius(17.).to_bits(),
        crate::palette::frame_style(),
        [
            [15, 4, 25, 100],
            [40, 22, 57, 236],
            [16, 11, 30, 242],
            LILAC,
            [134, 105, 203, 255],
            [226, 104, 202, 255],
            PINK,
            [3, 1, 7, 255],
        ]
        .map(crate::palette::map),
        crate::palette::gradient_inks(&[LILAC, PINK]).len(),
        detail,
    );
    BACKGROUND.with_borrow_mut(|slot| {
        if let Some(i) = slot.iter().position(|(old, _)| old == &key) {
            slot[..=i].rotate_right(1);
            return slot[0].1.clone();
        }
        let mut b = Pixmap::new(r.w as u32, r.h as u32).unwrap();
        let s = r.w as f32 / 412.;
        let t = Transform::from_scale(s, r.h as f32 / 154.);
        let bg = round(5., 5., 402., 144., 17.);
        let shadow = crate::palette::frame_style().1;
        if shadow > 0 {
            for (width, alpha) in [(9., 0.3), (7., 0.6), (5., 0.9)] {
                line(
                    &mut b,
                    &bg,
                    &solid([3, 1, 7, (shadow as f32 * alpha) as u8]),
                    width,
                    t,
                );
            }
        }
        line(&mut b, &bg, &solid([15, 4, 25, 100]), 5., t);
        fill(
            &mut b,
            &bg,
            &gradient(155., 0., 67., 154., &[[40, 22, 57, 236], [16, 11, 30, 242]]),
            t,
        );
        if crate::palette::frame_style().0 && stroke > 0 {
            let px = stroke as f32 * 0.1;
            if blur > 0 {
                for (width, factor) in [(9., 0.12), (6., 0.24), (3., 0.48)] {
                    let mut ink = LILAC;
                    ink[3] = (blur as f32 * factor) as u8;
                    line(&mut b, &bg, &solid(ink), px + width * blur as f32 / 100., t);
                }
            }
            line(&mut b, &bg, &edge(412., 154.), px, t);
        }
        if b.data().len() <= 1024 * 1024 {
            let mut used = b.data().len();
            let keep = slot
                .iter()
                .take(BG_SLOTS - 1)
                .take_while(|(_, p)| {
                    used += p.data().len();
                    used <= BG_BYTES
                })
                .count();
            slot.truncate(keep);
            slot.insert(0, (key, b.clone()));
        }
        b
    })
}
pub fn logo() -> Pixmap {
    let mut b = Pixmap::new(23, 23).unwrap();
    let paint = gradient(
        0.,
        0.,
        23.,
        23.,
        &[[211, 185, 255, 255], LILAC, [234, 103, 221, 255], PINK],
    );
    for x in [0., 12.] {
        for y in [0., 12.] {
            b.fill_rect(
                Rect::from_xywh(x, y, 11., 11.).unwrap(),
                &paint,
                Transform::identity(),
                None,
            );
        }
    }
    b
}
pub fn frame(w: i32, h: i32, boxes: &[BoxPx], radius: f32) -> Pixmap {
    let mut b = Pixmap::new(w as u32, h as u32).unwrap();
    for r in boxes {
        let p = round(r.x as f32, r.y as f32, r.w as f32, r.h as f32, radius);
        let t = Transform::identity();
        line(&mut b, &p, &solid([175, 95, 239, 58]), 5., t);
        line(
            &mut b,
            &p,
            &gradient(r.x as f32, 0., r.w as f32, 0., &[LILAC, PINK, LILAC]),
            2.15,
            t,
        );
    }
    b
}
impl Fonts {
    pub fn player(&self, r: BoxPx, m: &crate::music::Track) -> Pixmap {
        let mut b = card_background(r);
        let s = r.w as f32 / 412.;
        let t = Transform::from_scale(s, r.h as f32 / 154.);
        if let Some(colors) = (!self.options.hide_cover)
            .then(|| cover_colors(&m.art))
            .flatten()
        {
            let bg = round(5., 5., 402., 144., 17.);
            // Album colors are image content, independent of the UI accent.
            let stops = colors
                .into_iter()
                .enumerate()
                .map(|(i, [r, g, b, a])| {
                    GradientStop::new(i as f32 / 6., Color::from_rgba8(r, g, b, a))
                })
                .collect();
            if let Some(shader) = LinearGradient::new(
                Point::from_xy(5., 5.),
                Point::from_xy(407., 105.),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                fill(
                    &mut b,
                    &bg,
                    &Paint {
                        shader,
                        ..Default::default()
                    },
                    t,
                );
            }
            if crate::palette::frame_style().0 {
                line(&mut b, &bg, &edge(412., 154.), 1.5, t);
            }
        }
        if self.options.cover_blur && !self.options.hide_cover {
            if let Some(art) = &m.cover {
                crate::player::backdrop(&mut b, art, 17.);
            }
        }
        let (center, available) = if m.lines.is_some() {
            (206., 364.)
        } else if let Some(album) = m.cover.as_ref().filter(|_| !self.options.hide_cover) {
            let ratio = 58. / album.width() as f32;
            b.draw_pixmap(
                0,
                0,
                album.as_ref().as_ref(),
                &PixmapPaint {
                    quality: FilterQuality::Bicubic,
                    ..Default::default()
                },
                t.pre_translate(27., 18.).pre_scale(ratio, ratio),
                None,
            );
            (243., 260.)
        } else {
            (206., 316.)
        };
        let mut label = |txt: &str, y: f32, size: f32, c: Ink| {
            let mut pages = Vec::new();
            let mut v = String::new();
            let mut width = 0.;
            for ch in txt.chars().filter(|ch| !ch.is_control()) {
                let advance = advance(&self.semibold, ch, size * s);
                if width + advance > available * s {
                    v.push('…');
                    pages.push(v);
                    v = String::from("…");
                    width = size * s;
                }
                v.push(ch);
                width += advance;
            }
            pages.push(v);
            let v = &pages[m.page % pages.len()];
            text(
                &mut b,
                &self.semibold,
                v,
                (center * s, y * s),
                size * s,
                0.,
                c,
            );
        };
        if let Some(lines) = &m.lines {
            label(
                &format!(
                    "ТЕКСТ   ·   {} / {}",
                    m.line / 2 + 1,
                    lines.len().div_ceil(2)
                ),
                23.,
                11.,
                PINK,
            );
            for (i, line) in lines.iter().skip(m.line).take(2).enumerate() {
                let width = line
                    .chars()
                    .map(|ch| advance(&self.semibold, ch, 16. * s))
                    .sum::<f32>();
                let size = (16. * (348. * s / width.max(1.)).min(1.)).max(10.);
                label(
                    line,
                    46. + i as f32 * 22.,
                    size,
                    if i == 0 { WHITE } else { PALE },
                );
            }
        } else {
            label("Я Н Д Е К С   М У З Ы К А", 23., 11., PINK);
            label(
                if m.title.is_empty() {
                    "Яндекс Музыка"
                } else {
                    &m.title
                },
                48.,
                21.,
                WHITE,
            );
            label(
                if m.mask == 0 {
                    "Открой вкладку в Chrome"
                } else if m.artist.is_empty() {
                    "Моя волна"
                } else {
                    &m.artist
                },
                71.,
                15.,
                PALE,
            );
        }
        if m.playing && m.lines.is_none() && self.options.player_bars {
            let paint = gradient(316., 0., 66., 0., &[LILAC, PINK]);
            for (i, h) in PLAYER_BARS.get().iter().enumerate() {
                if *h > 0 {
                    let height = *h as f32;
                    fill(
                        &mut b,
                        &round(324. + i as f32 * 4.5, 23. - height / 2., 2.6, height, 1.3),
                        &paint,
                        t,
                    );
                }
            }
        }
        if let Some(p) = m.progress.filter(|_| m.mask & 64 != 0) {
            let width = 340. * f32::from(p.min(1000)) / 1000.;
            fill(
                &mut b,
                &round(36., 84., 340., 3., 1.5),
                &solid([196, 168, 240, 75]),
                t,
            );
            if width > 0. {
                fill(
                    &mut b,
                    &round(36., 84., width.max(3.), 3., 1.5),
                    &gradient(36., 0., 340., 0., &[ICE, LILAC, PINK]),
                    t,
                );
            }
            circle(&mut b, 36. + width, 85.5, 3.2, WHITE, t);
        }
        player_buttons(&mut b, m, t, false);
        b
    }
}
mod hover;
pub(crate) use hover::PlayerHover;
pub(crate) fn player_buttons(b: &mut Pixmap, m: &crate::music::Track, t: Transform, compact: bool) {
    for (i, x) in crate::music::BUTTON_X.into_iter().enumerate() {
        let x = x as f32;
        if compact && i >= 4 {
            break;
        }
        let y = if compact { 27. } else { 117. };
        let x = if compact { x - 72. } else { x };
        let enabled = m.mask & (1 << i) != 0;
        if !enabled && i >= 4 {
            continue;
        }
        let c = if !enabled {
            [121, 103, 145, 255]
        } else if i == 3 || (i == 4 && m.shuffle) || (i == 5 && m.repeat) {
            PINK
        } else {
            WHITE
        };
        if i == 1 && enabled {
            let path = round(x - 22., y - 22., 44., 44., 22.);
            fill(
                b,
                &path,
                &gradient(x - 20., y - 20., 40., 40., &[LILAC, [208, 88, 189, 255]]),
                t,
            )
        } else {
            circle(b, x, y, 20., [104, 81, 134, 75], t);
        }
        let mut p = PathBuilder::new();
        if i >= 4 {
            for sign in [-1., 1.] {
                let start = if i == 4 { -1. } else { -sign };
                let end = if i == 4 { 1. } else { sign };
                let h = y + sign * 6.;
                p.move_to(x + start * 9., if i == 4 { y - sign * 6. } else { y });
                if i == 4 {
                    p.cubic_to(x, y - sign * 6., x, h, x + 7., h);
                } else {
                    p.quad_to(x + start * 9., h, x + start * 4., h);
                }
                p.line_to(x + end * 9., h);
                p.move_to(x + end * 6., h - 3.);
                p.line_to(x + end * 9., h);
                p.line_to(x + end * 6., h + 3.);
            }
            line(b, &p.finish().unwrap(), &solid(c), 1.8, t);
        } else if i == 3 {
            p.move_to(x, y + 9.);
            p.cubic_to(x - 19., y - 3., x - 6., y - 15., x, y - 6.);
            p.cubic_to(x + 6., y - 15., x + 19., y - 3., x, y + 9.);
            p.close();
            let path = p.finish().unwrap();
            if m.liked {
                fill(b, &path, &solid(c), t)
            } else {
                line(b, &path, &solid(c), 2., t)
            }
        } else if i == 1 && m.playing {
            for dx in [-6., 2.] {
                fill(b, &round(x + dx, y - 8., 4., 16., 1.), &solid(c), t)
            }
        } else {
            let d = if i == 0 { -1. } else { 1. };
            let e = if i == 1 { 9. } else { 6. };
            p.move_to(x + d * e, y);
            p.line_to(x - 6. * d, y - e);
            p.line_to(x - 6. * d, y + e);
            p.close();
            fill(b, &p.finish().unwrap(), &solid(c), t);
            if i != 1 {
                fill(
                    b,
                    &round(x + 7. * d - 1., y - 7., 2.5, 14., 1.),
                    &solid(c),
                    t,
                )
            }
        }
    }
}

thread_local! {
    static CARD_PAGES: std::cell::Cell<[usize;3]>=const{std::cell::Cell::new([0;3])};
}
fn card_page(i: usize) -> usize {
    CARD_PAGES.get().get(i).copied().unwrap_or_default()
}
pub(crate) mod events;
mod trends;
pub(crate) fn clock_click(x: i32, y: i32) {
    if card_page(0) == 1 && events::month_click(x, y) {
        return;
    }
    if card_page(0) == 2 && (208..=390).contains(&x) && (107..=142).contains(&y) {
        events::toggle_timer();
    } else {
        cycle_card(0);
    }
}
fn available_monitor_page(s: &crate::metrics::Snapshot, mut page: usize) -> usize {
    // Page IDs stay stable even when a provider disappears between two updates.
    loop {
        let visible = match page {
            1 => {
                s.loads().iter().any(Option::is_some)
                    || s.history.iter().flatten().any(Option::is_some)
            }
            2 => {
                s.power.iter().any(Option::is_some)
                    || s.board.is_some()
                    || s.dimms.iter().chain(&s.drives).any(Option::is_some)
                    || s.fans.iter().any(Option::is_some)
            }
            3 => s.volumes.iter().any(Option::is_some) || s.network.is_some(),
            4 => {
                s.thermal.0.iter().flatten().any(|v| *v != 0)
                    || [s.cpu_c, s.gpu_c, s.ram_c].iter().any(Option::is_some)
            }
            _ => true,
        };
        if visible {
            return page;
        }
        page = (page + 1) % 5;
    }
}
#[test]
fn monitor_skips_absent_sources() {
    let mut s = crate::metrics::Snapshot::default();
    assert_eq!(available_monitor_page(&s, 1), 0);
    s.usage[0] = Some(0);
    assert_eq!(available_monitor_page(&s, 1), 1);
    s.volumes[0] = Some(('C', 0, 50));
    assert_eq!(available_monitor_page(&s, 2), 3);
    s.power[1] = Some(75);
    assert_eq!(available_monitor_page(&s, 2), 2);
    s.thermal.0[1][1] = 100;
    assert_eq!(available_monitor_page(&s, 4), 4);
}
pub(crate) fn cycle_card(i: usize) {
    let mut pages = CARD_PAGES.get();
    if let Some(page) = pages.get_mut(i) {
        *page = (*page + 1) % [3, 5, 2][i];
        CARD_PAGES.set(pages)
    }
}
impl Fonts {
    fn extra_card(
        &self,
        b: &mut Pixmap,
        i: usize,
        page: usize,
        stats: crate::metrics::Snapshot,
        weather: Option<&Forecast>,
        offline: bool,
    ) {
        let s = b.width() as f32 / 412.;
        let t = Transform::from_scale(s, b.height() as f32 / 154.);
        let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c: Ink| {
            text(b, &self.semibold, txt, (x * s, y * s), size * s, 0., c)
        };
        let unit =
            |v: Option<i32>, u: &str| v.map_or_else(|| "—".to_string(), |n| format!("{n}{u}"));
        match (i, page) {
            (0, 2) => events::draw(self, b, t),
            (0, _) => {
                let today = local();
                let d = events::month(today);
                let offset = d.with_day(1).unwrap().weekday().num_days_from_monday();
                label(
                    b,
                    &[
                        "Январь",
                        "Февраль",
                        "Март",
                        "Апрель",
                        "Май",
                        "Июнь",
                        "Июль",
                        "Август",
                        "Сентябрь",
                        "Октябрь",
                        "Ноябрь",
                        "Декабрь",
                    ][d.month0() as usize]
                        .to_uppercase(),
                    80.,
                    48.,
                    18.,
                    LILAC,
                );
                label(b, &d.year().to_string(), 80., 78., 28., WHITE);
                let clock = if self.options.clock_12h {
                    "%I:%M %p"
                } else {
                    "%H:%M"
                };
                for (x, symbol) in [(42., "‹"), (116., "›")] {
                    label(b, symbol, x, 22., 22., ICE)
                }
                label(b, "МЕСЯЦ", 80., 22., 10., PALE);
                label(b, &today.format(clock).to_string(), 80., 108., 16., PINK);
                label(b, "События  ›", 80., 131., 13., ICE);
                for (n, name) in DAYS.iter().enumerate() {
                    label(
                        b,
                        name,
                        165. + n as f32 * 36.,
                        23.,
                        12.,
                        if n > 4 { PINK } else { ICE },
                    );
                }
                for day in 1..=31 {
                    let Some(date) = d.with_day(day) else { break };
                    let n = offset + day - 1;
                    let x = 165. + (n % 7) as f32 * 36.;
                    let y = 42. + (n / 7) as f32 * 18.;
                    if events::has_date(date.date()) {
                        circle(b, x + 14., y - 6., 2., PINK, t);
                    }
                    if date.date() == today.date() {
                        fill(
                            b,
                            &round(x - 14., y - 8., 28., 17., 8.),
                            &solid([162, 58, 139, 255]),
                            t,
                        );
                    }
                    label(
                        b,
                        &day.to_string(),
                        x,
                        y,
                        13.,
                        if date.date() != today.date() && n % 7 > 4 {
                            LILAC
                        } else {
                            WHITE
                        },
                    );
                }
            }
            (1, 1) => trends::loads(self, b, &stats),
            (1, 2) => {
                let mut rows = Vec::with_capacity(4);
                let mut push = |title: &str, values: &[Option<i32>], suffix: &str| {
                    let parts = values
                        .iter()
                        .flatten()
                        .map(i32::to_string)
                        .collect::<Vec<_>>();
                    if !parts.is_empty() {
                        rows.push((title.to_owned(), format!("{} {suffix}", parts.join("   "))))
                    }
                };
                let power = match stats.power {
                    [Some(_), Some(_)] => "CPU  /  GPU",
                    [Some(_), _] => "CPU",
                    _ => "GPU",
                };
                push(power, &stats.power.map(|v| v.map(|n| n as i32)), "Вт");
                let memory = match (
                    stats.board.is_some(),
                    stats.dimms.iter().any(Option::is_some),
                ) {
                    (true, true) => "Плата  /  RAM",
                    (true, false) => "Плата",
                    _ => "RAM",
                };
                push(memory, &[stats.board, stats.dimms[0], stats.dimms[1]], "°C");
                push("Диски", &stats.drives, "°C");
                push(
                    "Вентиляторы",
                    &stats.fans.map(|v| v.map(|n| n as i32)),
                    "об/мин",
                );
                if rows.len() == 1 {
                    if let Some(clock) = stats.gpu_clock {
                        rows.push(("Частота GPU".to_string(), format!("{clock} МГц")));
                    }
                    if let Some(temp) = stats.gpu_c {
                        rows.push(("Нагрев GPU".to_string(), format!("{temp} °C")));
                    }
                }
                let count = rows.len();
                for (n, (name, value)) in rows.iter().enumerate() {
                    let y = 77. + 30. * (n as f32 - (count as f32 - 1.) / 2.);
                    label(b, name, 84., y, 14., [ICE, LILAC, PALE, PINK][n]);
                    label(
                        b,
                        value,
                        266.,
                        y,
                        if value.len() > 26 { 12. } else { 15. },
                        WHITE,
                    );
                }
            }
            (1, 4) => trends::thermal(self, b, &stats),
            (1, 3) => {
                label(
                    b,
                    if stats.volumes.iter().any(Option::is_some) {
                        "Свободно"
                    } else {
                        "Сеть"
                    },
                    72.,
                    27.,
                    16.,
                    PALE,
                );
                label(
                    b,
                    &format!(
                        "Работает  {} ч {:02} мин",
                        stats.uptime / 60,
                        stats.uptime % 60
                    ),
                    292.,
                    27.,
                    15.,
                    LILAC,
                );
                for (n, volume) in stats.volumes.iter().enumerate() {
                    let x = 113. + (n % 2) as f32 * 186.;
                    let y = 60. + (n / 2) as f32 * 28.;
                    if let Some((letter, free, total)) = volume {
                        label(
                            b,
                            &format!("{letter}   {free} / {total} ГБ"),
                            x,
                            y,
                            16.,
                            if *free < *total / 10 { PINK } else { WHITE },
                        );
                    }
                }
                if let Some((a, z)) = stats.network {
                    let transfer =
                        format!("Приём  {a:.1}     Отдача  {z:.1}   КБ/с").replace('.', ",");
                    label(
                        b,
                        &transfer,
                        206.,
                        if stats.volumes.iter().any(Option::is_some) {
                            124.
                        } else {
                            82.
                        },
                        15.,
                        ICE,
                    );
                }
            }
            _ => {
                let Some(f) = weather else {
                    label(b, "Нет данных о погоде", 206., 76., 16., PALE);
                    return;
                };
                if page == 7 {
                    return sky::draw(self, b, f, offline);
                }
                if page == 6 {
                    return trends::rain(self, b, f, offline);
                }
                if page == 5 {
                    return trends::week(self, b, f, offline);
                }
                let d = &f.details;
                if let Some(day) = page
                    .checked_sub(2)
                    .filter(|n| *n < 3 && d.periods[*n].len() == 4)
                {
                    let date = f.at + Duration::days(day as i64);
                    let weekday = DAYS[date.weekday().num_days_from_monday() as usize];
                    label(
                        b,
                        &self.options.relative_day(day).map_or_else(
                            || format!("{weekday}   {}", date.format("%d.%m")),
                            str::to_owned,
                        ),
                        68.,
                        27.,
                        16.,
                        WHITE,
                    );
                    label(b, "Ощущается", 197., 27., 14., LILAC);
                    if offline {
                        label(
                            b,
                            &format!("кэш {}", f.at.format("%H:%M")),
                            326.,
                            27.,
                            13.,
                            PINK,
                        )
                    } else {
                        label(b, "Ульяновск", 326., 27., 14., PINK);
                    }
                    for (n, item) in d.periods[day].iter().take(4).enumerate() {
                        let y = 53. + n as f32 * 25.;
                        label(b, ["Утро", "День", "Вечер", "Ночь"][n], 55., y, 14., PALE);
                        label(b, &temp(item.temp), 119., y, 16., WHITE);
                        label(b, &unit(item.feels, "°"), 197., y, 15., ICE);
                        let desc = if item.condition.chars().count() > 17 {
                            format!("{}…", item.condition.chars().take(16).collect::<String>())
                        } else {
                            item.condition.clone()
                        };
                        label(
                            b,
                            &desc,
                            319.,
                            y,
                            if desc.chars().count() > 13 { 12. } else { 14. },
                            PALE,
                        );
                    }
                    return;
                }
                if offline {
                    label(
                        b,
                        &format!("Ощущается  {}", unit(d.feels, "°")),
                        83.,
                        26.,
                        14.,
                        WHITE,
                    );
                    label(
                        b,
                        &format!("кэш {}", f.at.format("%H:%M")),
                        194.,
                        26.,
                        12.,
                        PINK,
                    );
                } else {
                    label(
                        b,
                        &format!("Ощущается  {}", unit(d.feels, "°")),
                        96.,
                        26.,
                        16.,
                        WHITE,
                    );
                }
                label(
                    b,
                    &d.daylight.as_ref().map_or_else(
                        || "Ветер   ›".into(),
                        |(rise, set)| format!("День  {rise} – {set}  ›"),
                    ),
                    if offline { 311. } else { 298. },
                    26.,
                    if offline { 14. } else { 15. },
                    LILAC,
                );
                label(
                    b,
                    &format!(
                        "Ветер {} м/с     Влажность {}     {} мм",
                        d.wind.as_deref().unwrap_or("—"),
                        unit(d.humidity, "%"),
                        unit(d.pressure, "")
                    ),
                    206.,
                    51.,
                    14.,
                    PALE,
                );
                if d.hours.is_empty() {
                    label(
                        b,
                        "При следующем обновлении прогноза",
                        206.,
                        99.,
                        15.,
                        LILAC,
                    );
                }
                let base = hour_start(&d.hours);
                for (n, (h, v, _)) in d.hours.iter().skip(base).take(6).enumerate() {
                    let x = 51. + n as f32 * 62.;
                    label(b, &format!("{h:02}:00"), x, 79., 13., LILAC);
                    label(b, &temp(*v), x, 103., 18., WHITE);
                }
                // Keep each reported probability in its hour. Join adjacent descriptions
                // only where Yandex omitted the probabilities.
                let mut start = 0;
                let hours = &d.hours[base..d.hours.len().min(base + 6)];
                while start < hours.len() {
                    let rain = hours[start].2;
                    let condition = d.hourly_conditions.get(base + start);
                    let mut end = start + 1;
                    while rain.is_none()
                        && condition.is_some()
                        && end < hours.len()
                        && hours[end].2.is_none()
                        && d.hourly_conditions.get(base + end) == condition
                    {
                        end += 1;
                    }
                    let mut caption = match rain {
                        Some(n) => format!("{n}%"),
                        None => condition.cloned().unwrap_or_else(|| "—".into()),
                    };
                    let width = 62. * (end - start) as f32 - 5.;
                    let left = 22.5 + 62. * start as f32;
                    let measure = |value: &str| {
                        value
                            .chars()
                            .map(|ch| advance(&self.semibold, ch, 12. * s))
                            .sum::<f32>()
                            / s
                    };
                    if measure(&caption) > width - 4. {
                        let ellipsis = measure("…");
                        while measure(&caption) + ellipsis > width - 4. && caption.pop().is_some() {
                        }
                        caption.push('…');
                    }
                    fill(
                        b,
                        &round(left, 117., width, 21., 7.),
                        &solid([191, 145, 235, 26]),
                        t,
                    );
                    label(b, &caption, left + width / 2., 127., 12., ICE);
                    start = end;
                }
                if d.hours.len() > 6 {
                    label(b, "›", 394., 89., 18., PINK);
                }
            }
        }
    }
}

#[test]
fn clock_noon_midnight_and_relative_dates() {
    let at = chrono::NaiveDate::from_ymd_opt(2026, 3, 20)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    let options = CardOptions {
        clock_12h: true,
        relative_days: true,
        ..Default::default()
    };
    assert_eq!(options.clock_hour(at), (12, Some("AM")));
    assert_eq!(
        options.clock_hour(at + Duration::hours(12)),
        (12, Some("PM"))
    );
    assert_eq!(
        options.clock_hour(at + Duration::hours(23)),
        (11, Some("PM"))
    );
    assert_eq!(CardOptions::default().clock_hour(at), (0, None));
    assert_eq!(options.relative_day(0), Some("Сегодня"));
    assert_eq!(options.relative_day(1), Some("Завтра"));
    assert_eq!(options.relative_day(2), None);
}
#[test]
fn card_pages_wrap() {
    for (i, count) in [3, 5, 2].into_iter().enumerate() {
        for n in 0..count {
            assert_eq!(card_page(i), n);
            cycle_card(i);
        }
        assert_eq!(card_page(i), 0);
    }
}

// Downsample the 14×14 artwork into seven softly blended vertical bands.
fn cover_colors(art: &str) -> Option<[Ink; 7]> {
    if art.len() != 14 * 14 * 6 || !art.is_ascii() {
        return None;
    }
    let mut totals = [[0u32; 3]; 7];
    for i in 0..196 {
        for (k, channel) in totals[(i % 14) / 2].iter_mut().enumerate() {
            let p = i * 6 + k * 2;
            *channel += u32::from(u8::from_str_radix(&art[p..p + 2], 16).ok()?);
        }
    }
    Some(totals.map(|c| [(c[0] / 28) as u8, (c[1] / 28) as u8, (c[2] / 28) as u8, 74]))
}
#[test]
fn artwork_gradient() {
    assert_eq!(
        cover_colors(&"ff00aa".repeat(196)).unwrap()[3],
        [255, 0, 170, 74]
    );
    assert!(cover_colors(&"🙃".repeat(294)).is_none());
}

#[test]
#[ignore = "uses Windows fonts and a live Yandex forecast"]
fn live_widget_pages() {
    if std::env::var_os("NEON_WIDGET_CHECK").is_none() {
        return;
    }
    let forecast = Forecast::fetch().expect("Yandex forecast unavailable");
    assert_eq!(forecast.at.date(), crate::weather::now().date());
    assert!(forecast.details.periods.iter().all(|day| day.len() == 4));
    assert!(forecast.details.feels.is_some());
    assert_eq!(forecast.details.extended.iter().flatten().count(), 4);
    assert!((6..=24).contains(&forecast.details.hours.len()));
    assert_eq!(
        forecast.details.hourly_conditions.len(),
        forecast.details.hours.len()
    );
    check_widget_pages(forecast, false);
}
#[test]
#[ignore = "renders weather from the local cache when offline"]
fn cached_widget_pages() {
    if std::env::var_os("NEON_CHECK_CACHE").is_none() {
        return;
    }
    check_widget_pages(Forecast::cached().expect("No current local cache"), true);
}
#[cfg(test)]
fn check_widget_pages(forecast: Forecast, offline: bool) {
    let fonts = Fonts::load().unwrap();
    let mut stats = crate::metrics::Metrics::new().sample();
    stats.history[29] = stats.loads().map(|n| n.map(|v| v as u8));
    let r = BoxPx::new(0, 0, 412, 154);
    let render = |i| {
        let card = fonts.card(i, r, stats, Some(&forecast), offline);
        if offline && i == 2 {
            let online = fonts.card(i, r, stats, Some(&forecast), false);
            assert_ne!(
                card.data(),
                online.data(),
                "no cache marker on page {}",
                card_page(2)
            );
            if card_page(2) > 0 {
                let offset = 44 * 412 * 4;
                assert_eq!(
                    &card.data()[offset..],
                    &online.data()[offset..],
                    "offline changed forecast rows"
                );
            }
        }
        card
    };
    let _overview = render(2);
    for page in [1, 6, 5, 0] {
        weather_click(100, 30, Some(&forecast));
        assert_eq!(card_page(2), page);
        let _card = render(2);
    }
    for (j, x) in [84, 206, 328].into_iter().enumerate() {
        weather_click(x, 95, Some(&forecast));
        if !offline {
            assert_eq!(card_page(2), j + 2);
        }
        let _card = render(2);
        weather_click(x, 95, Some(&forecast));
        assert_eq!(card_page(2), 0);
    }
    let mut image = Pixmap::new(824, 462).unwrap();
    for (n, i) in [0, 1, 1, 1, 2].into_iter().enumerate() {
        cycle_card(i);
        let card = render(i);
        image.draw_pixmap(
            (n % 2) as i32 * 412,
            (n / 2) as i32 * 154,
            card.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    let track = crate::music::Track {
        title: "Длинное название для проверки перелистывания".into(),
        artist: "Предпросмотр".into(),
        mask: 127,
        liked: true,
        playing: true,
        progress: Some(427),
        shuffle: true,
        ..Default::default()
    };
    let card = fonts.player(r, &track);
    image.draw_pixmap(
        412,
        308,
        card.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        image
            .save_png(std::path::PathBuf::from(dir).join("widgets-preview.png"))
            .unwrap();
    }
}

thread_local! {
    static WEATHER_FRAME:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};
    static WEATHER_NEXT:std::cell::Cell<Option<std::time::Instant>>=const{std::cell::Cell::new(None)};
}

pub(crate) fn weather_animate(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    if !matches!(card_page(2), 0 | 5 | 7) {
        return false;
    }
    let now = std::time::Instant::now();
    if WEATHER_NEXT.get().is_some_and(|at| now < at) {
        return false;
    }
    WEATHER_NEXT.set(Some(now + std::time::Duration::from_millis(240)));
    let pos = crate::layer::cursor();
    let inside = crate::layer::bounds(hwnd)
        .is_some_and(|r| pos.x >= r.x && pos.x < r.right() && pos.y >= r.y && pos.y < r.bottom());
    if !inside
        || unsafe { windows_sys::Win32::UI::WindowsAndMessaging::WindowFromPoint(pos) } != hwnd
        || !crate::ui::animations_enabled()
    {
        return false;
    }
    WEATHER_FRAME.set((WEATHER_FRAME.get() + 1) % 16);
    true
}

thread_local! {static HOUR_START:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
fn hour_start(hours: &[(u8, i32, Option<u8>)]) -> usize {
    let first = HOUR_START.get();
    if first < hours.len() {
        first
    } else {
        0
    }
}
pub(crate) fn weather_click(x: i32, y: i32, forecast: Option<&Forecast>) {
    let Some(f) = forecast else { return };
    let mut pages = CARD_PAGES.get();
    if pages[2] == 0 {
        HOUR_START.set(0);
    }
    pages[2] = if pages[2] == 1 && x >= 232 && y < 60 {
        7
    } else if pages[2] == 7 {
        1
    } else if pages[2] == 1 && y >= 60 && f.details.hours.len() > 6 {
        let next = hour_start(&f.details.hours) + 6;
        HOUR_START.set(if next >= f.details.hours.len() {
            0
        } else {
            next
        });
        1
    } else if pages[2] == 1 {
        6
    } else if pages[2] == 6 {
        5
    } else if pages[2] != 0 {
        0
    } else if (60..144).contains(&y) && (22..390).contains(&x) {
        let n = if x < 145 {
            0
        } else if x < 267 {
            1
        } else {
            2
        };
        if f.details.periods[n].len() == 4 {
            2 + n
        } else {
            1
        }
    } else {
        1
    };
    CARD_PAGES.set(pages)
}

thread_local! {
    static PLAYER_BARS:std::cell::Cell<[u8;12]>=const{std::cell::Cell::new([0;12])};
    static NEXT_BARS:std::cell::Cell<Option<std::time::Instant>>=const{std::cell::Cell::new(None)};
}
pub(crate) fn player_levels(levels: &crate::audio::Levels) -> bool {
    let now = std::time::Instant::now();
    if NEXT_BARS.get().is_some_and(|at| at > now) {
        return false;
    }
    NEXT_BARS.set(Some(now + std::time::Duration::from_millis(65)));
    let next = std::array::from_fn(|i| {
        let peak = levels[i * levels.len() / 12..(i + 1) * levels.len() / 12]
            .iter()
            .copied()
            .fold(0., f32::max);
        if peak < 0.015 {
            0
        } else {
            (2. + peak.min(1.).sqrt() * 13.).round() as u8
        }
    });
    PLAYER_BARS.replace(next) != next
}
#[test]
fn player_spectrum_throttled() {
    assert!(player_levels(&[0.6; crate::audio::BANDS]));
    assert!(!player_levels(&[0.; crate::audio::BANDS]));
    NEXT_BARS.set(None);
    assert!(player_levels(&[0.; crate::audio::BANDS]));
    NEXT_BARS.set(None);
    assert!(!player_levels(&[0.; crate::audio::BANDS]));
}

#[test]
#[ignore = "benchmark mixed-scale card rendering with Windows fonts"]
fn mixed_scale_widget_benchmark() {
    let f = Fonts::load().unwrap();
    let sizes = [(330, 123), (412, 154), (494, 185), (618, 231)];
    let render = |i: usize| {
        let (w, h) = sizes[i];
        f.card(
            1,
            BoxPx::new(0, 0, w, h),
            crate::metrics::Snapshot::default(),
            None,
            false,
        )
    };
    let clear = || BACKGROUND.with_borrow_mut(Vec::clear);
    let reference: Vec<_> = (0..4)
        .map(|i| {
            clear();
            render(i)
        })
        .collect();
    for (i, p) in reference.iter().enumerate() {
        assert_eq!(p.data(), render(i).data());
    }
    for mixed in [false, true] {
        clear();
        let start = std::time::Instant::now();
        for i in 0..160 {
            std::hint::black_box(render(i % 4));
            if !mixed {
                BACKGROUND.with_borrow_mut(|v| v.truncate(1));
            }
        }
        println!(
            "mixed={mixed} 160 full cards in {:?}, per card {:?}",
            start.elapsed(),
            start.elapsed() / 160
        );
    }
    for n in 0..10 {
        card_background(BoxPx::new(0, 0, 616 + n, 300));
        BACKGROUND.with_borrow(|slot| {
            assert!(slot.len() <= BG_SLOTS);
            assert!(slot.iter().map(|(_, b)| b.data().len()).sum::<usize>() <= BG_BYTES)
        });
    }
}
#[test]
#[ignore = "local rendering benchmark with Windows fonts"]
fn widget_render_benchmark() {
    use std::{hint::black_box, time::Instant};
    let fonts = Fonts::load().unwrap();
    let mut image = Pixmap::new(700, 80).unwrap();
    let r = BoxPx::new(0, 0, 412, 154);
    let mut stats = crate::metrics::Snapshot {
        usage: [Some(47), Some(18), Some(55)],
        ghz: Some(4.72),
        cpu_c: Some(58),
        gpu_c: Some(46),
        ..Default::default()
    };
    let track = crate::music::Track {
        title: "Ночной город и огни".into(),
        artist: "Предпросмотр".into(),
        playing: true,
        mask: 127,
        progress: Some(700),
        ..Default::default()
    };
    for pass in 0..4 {
        let now = Instant::now();
        for n in 0..2000 {
            text(
                &mut image,
                &fonts.semibold,
                "Погода в Ульяновске · Процессор 4,72 ГГц · 58 °C",
                (340., 40.),
                [14., 16., 18., 21.][n % 4],
                0.,
                PALE,
            );
            black_box(&image);
        }
        let glyphs = now.elapsed().as_micros();
        let now = Instant::now();
        for n in 0..200 {
            stats.usage[0] = Some(n % 101);
            black_box(fonts.card(1, r, stats, None, false));
            black_box(fonts.player(r, &track));
        }
        println!(
            "pass {pass} labels-us {glyphs} cards-us {}",
            now.elapsed().as_micros()
        );
    }
}

#[test]
#[ignore = "uses Windows fonts"]
fn bounded_widget_cache() {
    let fonts = Fonts::load().unwrap();
    let mut image = Pixmap::new(220, 48).unwrap();
    let render = |img: &mut Pixmap| {
        text(
            img,
            &fonts.semibold,
            "  Пример №42 · 18 °C",
            (8., 20.),
            18.,
            0.,
            PINK,
        );
        text(img, &fonts.light, "08:27", (219., 50.), 58., 0., ICE);
    };
    render(&mut image);
    GLYPHS.with_borrow_mut(|cache| {
        for i in 0..2100 {
            cache.get(&fonts.semibold, 'А', 10. + i as f32 / 400.);
        }
        assert!(cache.bytes <= 2 * 1024 * 1024 && cache.entries.len() <= 2048);
    });
    let mut again = Pixmap::new(220, 48).unwrap();
    render(&mut again);
    assert_eq!(image.data(), again.data());
    let mut cfg = crate::config::Settings::new(BoxPx::new(0, 0, 2560, 1440));
    let rect = BoxPx::new(0, 0, 412, 154);
    let base = card_background(rect);
    assert_eq!(base.data(), card_background(rect).data());
    cfg.card_opacity = 45;
    crate::palette::select(&cfg, None, None);
    assert_ne!(base.data(), card_background(rect).data());
    cfg.card_opacity = 100;
    crate::palette::select(&cfg, None, None);
}

thread_local! {static SAMPLE_PHASE:std::cell::Cell<f32>=const{std::cell::Cell::new(0.)};}
pub(crate) fn sample_phase(t: f32) {
    SAMPLE_PHASE.set(t);
}
pub(crate) fn preview_player<T>(render: impl FnOnce() -> T) -> T {
    let t = SAMPLE_PHASE.get();
    let old = PLAYER_BARS.replace(std::array::from_fn(|i| {
        (9. + 6. * (i as f32 * 1.72 + t * 7.).sin()) as u8
    }));
    let image = render();
    PLAYER_BARS.set(old);
    image
}

pub(super) fn card_overlay(b: &Pixmap) -> Transform {
    let z = if crate::palette::isolated() {
        1.
    } else {
        crate::palette::zoom()
    };
    let (w, h) = (b.width() as f32, b.height() as f32);
    Transform::from_scale(z * w / 412., z * h / 154.)
        .post_translate(w * (1. - z) * 0.5, h * (1. - z) * 0.5)
}
