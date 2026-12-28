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
pub(crate) fn color([r, g, b, a]: Ink) -> Color {
    Color::from_rgba8(r, g, b, a)
}
pub(crate) fn solid(c: Ink) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(color(c)),
        ..Default::default()
    }
}
pub(crate) fn gradient(x: f32, y: f32, w: f32, h: f32, inks: &[Ink]) -> Paint<'static> {
    let stops = inks
        .iter()
        .enumerate()
        .map(|(i, c)| GradientStop::new(i as f32 / (inks.len() - 1) as f32, color(*c)))
        .collect();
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
    let r = r.min(w / 2.).min(h / 2.);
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
pub struct Fonts {
    pub(crate) light: Font,
    pub(crate) semibold: Font,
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
        Some(Self {
            light: get("segoeuil.ttf")?,
            semibold: get("seguisb.ttf")?,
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
        if i == 1 {
            meters(&mut b, stats.usage.map(|v| v.unwrap_or_default() as f32));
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
        match i {
            0 => {
                let now = local();
                label(&mut b, &format!("{:02}", now.hour()), 125., 59., 94., WHITE);
                label(
                    &mut b,
                    &format!("{:02}", now.minute()),
                    287.,
                    59.,
                    94.,
                    WHITE,
                );
                for y in [47., 74.] {
                    circle(&mut b, 206., y, 4., PINK, t)
                }
                let date = format!(
                    "{}  /  {:02} {}",
                    DAYS[now.weekday().num_days_from_monday() as usize],
                    now.day(),
                    MONTHS[now.month0() as usize].to_uppercase()
                );
                label(&mut b, &date, 206., 113., 20., PALE);
                fill(
                    &mut b,
                    &round(154., 134., 104., 3., 1.5),
                    &edge(412., 0.),
                    t,
                );
            }
            1 => {
                use crate::metrics::gb;
                let details = [
                    stats.ghz.map(|f| format!("{f:.2} ГГц").replace('.', ",")),
                    stats
                        .vram
                        .map(|m| format!("VRAM  {} / {} ГБ", gb(m.used), gb(m.total))),
                    stats.ram.map(|m| {
                        format!(
                            "{} / {} ГБ",
                            gb(m.used),
                            gb(stats.installed.unwrap_or(m.total))
                        )
                    }),
                ];
                for (j, val) in stats.usage.into_iter().enumerate() {
                    let y = 35. + 42. * j as f32;
                    let ink = [ICE, LILAC, PINK][j];
                    circle(&mut b, 33., y, 4., ink, t);
                    label(&mut b, ["CPU", "GPU", "RAM"][j], 73., y, 21., WHITE);
                    let value = val.map(|v| format!("{v}%")).unwrap_or_else(|| "—".into());
                    label(&mut b, &value, 356., y, 21., WHITE);
                    let detail = details[j].as_deref().unwrap_or("—");
                    if j < 2 || stats.ram_c.is_some() {
                        let temp = [stats.cpu_c, stats.gpu_c, stats.ram_c][j]
                            .map(|c| format!("{c} °C"))
                            .unwrap_or_else(|| "— °C".into());
                        let size = if detail.chars().count() > 16 {
                            13.
                        } else {
                            15.
                        };
                        label(&mut b, detail, 174., y - 6., size, PALE);
                        label(&mut b, &temp, 279., y - 6., 16., ink);
                    } else {
                        label(&mut b, detail, 210., y - 6., 16., PALE);
                    }
                    fill(
                        &mut b,
                        &round(119., y + 8., 182., 6., 3.),
                        &solid([159, 126, 187, 72]),
                        t,
                    );
                }
            }
            _ => {
                if let Some(f) = data {
                    let c = f.condition.to_lowercase();
                    let clear = c.contains("ясно") || c.contains("малообл");
                    if clear {
                        circle(&mut b, 43., 33., 12., PALE, t);
                        if f.night {
                            circle(&mut b, 48., 28., 10., [40, 22, 57, 255], t);
                        } else {
                            for i in 0..8 {
                                let a = i as f32 * std::f32::consts::FRAC_PI_4;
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
                        line(&mut b, &cloud.finish().unwrap(), &solid(LILAC), 2.4, t);
                        if c.contains("дожд") || c.contains("снег") {
                            for x in [35., 43., 51.] {
                                circle(&mut b, x, 48., 1.65, ICE, t)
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
                            &format!(
                                "{} {}",
                                DAYS[a.weekday().num_days_from_monday() as usize],
                                a.format("%d.%m")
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

pub(crate) fn meters(b: &mut Pixmap, values: [f32; 3]) {
    let t = Transform::from_scale(b.width() as f32 / 412., b.height() as f32 / 154.);
    for (j, v) in values.into_iter().enumerate() {
        if v <= 0. {
            continue;
        }
        let ink = [ICE, LILAC, PINK][j];
        let width = (v.min(100.) * 1.82).max(6.);
        let mut dim = ink;
        dim[3] = 145;
        fill(
            b,
            &round(119., 43. + 42. * j as f32, width, 6., 3.),
            &gradient(119., 0., width, 0., &[dim, ink]),
            t,
        );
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
    let width = txt
        .chars()
        .map(|ch| font.metrics(ch, size).advance_width + spacing)
        .sum::<f32>()
        - spacing;
    let mut x = center.0 - width * 0.5;
    let baseline = (center.1 + size * 0.35).round() as i32;
    let w = b.width() as i32;
    let h = b.height() as i32;
    let bytes = b.data_mut();
    for ch in txt.chars() {
        let (m, alpha) = font.rasterize(ch, size);
        let x0 = x.round() as i32 + m.xmin;
        let y0 = baseline - m.height as i32 - m.ymin;
        for (i, a) in alpha.into_iter().enumerate() {
            let xx = x0 + (i % m.width) as i32;
            let yy = y0 + (i / m.width) as i32;
            if a == 0 || xx < 0 || yy < 0 || xx >= w || yy >= h {
                continue;
            }
            let offset = 4 * (yy * w + xx) as usize;
            for channel in 0..4 {
                let dst = &mut bytes[offset + channel];
                *dst = ((c[channel] as u32 * a as u32 + *dst as u32 * (255 - a as u32) + 127) / 255)
                    as u8;
            }
        }
        x += m.advance_width + spacing;
    }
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
pub fn spectrum(width: i32, levels: &[f32]) -> Pixmap {
    let mut b = Pixmap::new(width as u32, 54).unwrap();
    if levels.is_empty() || !levels.iter().any(|v| *v > 0.001) {
        return b;
    }
    // Keep a constant visual pitch independently of the FFT band count.
    let half = (width / 12).max(1);
    let margin = (width - half * 12) / 2;
    let last = levels.len() - 1;
    let band = |i: usize| {
        (levels[i.saturating_sub(1)] + 2. * levels[i] + levels[(i + 1).min(last)]) * 0.25
    };
    let palette = [ICE, LILAC, PINK, LILAC, ICE];
    let pixels = b.data_mut();
    for i in 0..half {
        let u = (i as f32 + 0.5) / half as f32;
        let pos = u * last as f32;
        let a = pos as usize;
        let v = band(a) + (band((a + 1).min(last)) - band(a)) * pos.fract();
        let edge = ((1. - u) * 16.).min(1.);
        let height = 1. + 33. * v.clamp(0., 1.).powf(0.82) * edge;
        let top = 51. - height;
        let t = u * 4.;
        let j = t as usize;
        let color: [f32; 3] = std::array::from_fn(|k| {
            palette[j][k] as f32 * (1. - t.fract()) + palette[j + 1][k] as f32 * t.fract()
        });
        // Rasterize each pair of rounded bars directly into premultiplied RGBA.
        for y in (top as i32 - 3)..54 {
            let dy = (top - y as f32).max(y as f32 - 51.).max(0.);
            let light = 1. - 0.28 * ((y as f32 - top) / height).clamp(0., 1.);
            for dx in -2i32..=2 {
                let d = ((dx * dx) as f32 + dy * dy).sqrt();
                let alpha =
                    ((2. - d).clamp(0., 1.) + 0.09 * (3. - d).clamp(0., 1.)).min(1.) * light;
                let rgba = [
                    (color[0] * alpha) as u8,
                    (color[1] * alpha) as u8,
                    (color[2] * alpha) as u8,
                    (255. * alpha) as u8,
                ];
                let x = margin + (half + i) * 6 + 3 + dx;
                for col in [x, width - 1 - x] {
                    if (0..width).contains(&col) {
                        let off = ((y * width + col) * 4) as usize;
                        pixels[off..off + 4].copy_from_slice(&rgba);
                    }
                }
            }
        }
    }
    b
}

#[test]
fn wide_spectrum() {
    assert!(spectrum(2560, &[0.; 68]).data().iter().all(|v| *v == 0));
    let mut bands = [0.6; 68];
    bands[0] = 0.;
    let image = spectrum(2560, &bands);
    let row = &image.data()[51 * 2560 * 4..52 * 2560 * 4];
    let count = row
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 120)
        .count();
    assert_eq!(count, 426 * 3);
    for (a, b) in row
        .as_chunks::<4>()
        .0
        .iter()
        .zip(row.as_chunks::<4>().0.iter().rev())
    {
        assert_eq!(a, b);
    }
}
impl Fonts {
    pub fn player(&self, r: BoxPx, m: &crate::music::Track) -> Pixmap {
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
        let mut label = |txt: &str, y: f32, size: f32, c: Ink| {
            let mut v = String::new();
            let mut width = 0.;
            for ch in txt.chars().filter(|ch| !ch.is_control()) {
                width += self.semibold.metrics(ch, size * s).advance_width;
                if width > 332. * s {
                    v.push('…');
                    break;
                }
                v.push(ch);
            }
            text(
                &mut b,
                &self.semibold,
                &v,
                (206. * s, y * s),
                size * s,
                0.,
                c,
            );
        };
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
        for (i, x) in [105., 172., 239., 306.].into_iter().enumerate() {
            let y = 112.;
            let enabled = m.mask & (1 << i) != 0;
            let c = if !enabled {
                [121, 103, 145, 255]
            } else if i == 3 {
                PINK
            } else {
                WHITE
            };
            if i == 1 && enabled {
                let path = round(x - 22., y - 22., 44., 44., 22.);
                fill(
                    &mut b,
                    &path,
                    &gradient(x - 20., y - 20., 40., 40., &[LILAC, [208, 88, 189, 255]]),
                    t,
                )
            } else {
                circle(&mut b, x, y, 20., [104, 81, 134, 75], t);
            }
            let mut p = PathBuilder::new();
            if i == 3 {
                p.move_to(x, y + 9.);
                p.cubic_to(x - 19., y - 3., x - 6., y - 15., x, y - 6.);
                p.cubic_to(x + 6., y - 15., x + 19., y - 3., x, y + 9.);
                p.close();
                let path = p.finish().unwrap();
                if m.liked {
                    fill(&mut b, &path, &solid(c), t)
                } else {
                    line(&mut b, &path, &solid(c), 2., t)
                }
            } else if i == 1 && m.playing {
                for dx in [-6., 2.] {
                    fill(&mut b, &round(x + dx, y - 8., 4., 16., 1.), &solid(c), t)
                }
            } else {
                let d = if i == 0 { -1. } else { 1. };
                let e = if i == 1 { 9. } else { 6. };
                p.move_to(x + d * e, y);
                p.line_to(x - 6. * d, y - e);
                p.line_to(x - 6. * d, y + e);
                p.close();
                fill(&mut b, &p.finish().unwrap(), &solid(c), t);
                if i != 1 {
                    fill(
                        &mut b,
                        &round(x + 7. * d - 1., y - 7., 2.5, 14., 1.),
                        &solid(c),
                        t,
                    )
                }
            }
        }
        b
    }
}
