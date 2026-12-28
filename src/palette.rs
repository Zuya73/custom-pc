use crate::{config::Settings, draw::Ink};
use std::cell::Cell;
pub const THEMES: [&str; 18] = [
    "Neon",
    "Лёд",
    "Закат",
    "Обложка",
    "Обои",
    "Свой",
    "Сакура",
    "Матча",
    "Океан",
    "Янтарь",
    "Рубин",
    "Аврора",
    "Графит",
    "Лаванда",
    "Коралл",
    "Токио",
    "Медь",
    "Лагуна",
];
// Each set defines a cool highlight, the main accent and a contrasting hot stop.
const STOPS: [[u32; 3]; 18] = [
    [0x95adff, 0xb38eff, 0xff57bb],
    [0xb2eeff, 0x68cdff, 0x839dff],
    [0xffd68c, 0xff9461, 0xff6880],
    [0; 3],
    [0; 3],
    [0; 3],
    [0xffd6e4, 0xff9ec7, 0xef79bb],
    [0xc5f59d, 0x8eda98, 0x55d8bb],
    [0x65e5ff, 0x739eff, 0x9b85fa],
    [0xffedac, 0xffcd61, 0xff9148],
    [0xffb5c3, 0xff7185, 0xff5261],
    [0x67f2c4, 0x70caff, 0xc996ff],
    [0xe8ecf1, 0xadb8c6, 0xc5d5e0],
    [0xd6caff, 0xb89afa, 0xe68cfc],
    [0xffdbbf, 0xff9e8d, 0xff708e],
    [0x60edff, 0x899cff, 0xff509e],
    [0xf8dcc0, 0xe7ad7b, 0xe88063],
    [0x97ffed, 0x44d9cd, 0x66afff],
];
fn rgb(v: u32) -> [u8; 3] {
    let [_, r, g, b] = v.to_be_bytes();
    [r, g, b]
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Style {
    index: u8,
    color: Option<[u8; 3]>,
    radius: u8,
    alpha: u8,
    limits: [i32; 3],
}
thread_local! {static THEME:Cell<Style>=const{Cell::new(Style{index:0,color:None,radius:17,alpha:100,limits:[90,85,70]})};}
pub fn select(cfg: &Settings, cover: Option<[u8; 3]>, wall: Option<[u8; 3]>) -> bool {
    let color = match cfg.accent {
        1 => Some([71, 215, 255]),
        2 => Some([255, 126, 77]),
        3 => cover,
        4 => wall,
        5 => Some(cfg.custom_color),
        _ => None,
    };
    let next = Style {
        index: cfg.accent,
        color,
        radius: cfg.radius,
        alpha: cfg.card_opacity,
        limits: cfg.temp_limits,
    };
    THEME.replace(next) != next
}
pub fn radius(r: f32) -> f32 {
    // Keep fine strokes, audio bars and small circular details intact.
    if r < 9. {
        r
    } else {
        r * (THEME.get().radius as f32 / 17.)
    }
}
pub fn threshold(i: usize) -> i32 {
    THEME.get().limits[i]
}
// Only remap purple/blue design colors. Application icons are separate bitmaps.
pub fn map(mut c: Ink) -> Ink {
    let theme = THEME.get();
    // Only the two base stops of the desktop cards use variable opacity.
    // Explorer must never show through the taskbar.
    if matches!(c, [40, 22, 57, 236] | [16, 11, 30, 242]) {
        c[3] = ((c[3] as u16 * theme.alpha as u16 + 50) / 100) as u8;
    }
    if theme.index != 0 && !(3..=5).contains(&theme.index) {
        if let Some(stops) = STOPS.get(theme.index as usize) {
            let [r, g, b, a] = c;
            if b <= g.saturating_add(4) || b < r / 2 {
                return c;
            }
            let low = r.min(g).min(b);
            let high = r.max(g).max(b);
            let hue = r as f32 - b as f32;
            let (i, k) = if hue < -76. {
                (0, ((hue + 106.) / 30.).clamp(0., 1.))
            } else {
                (1, ((hue + 76.) / 144.).clamp(0., 1.))
            };
            let x = rgb(stops[i]);
            let y = rgb(stops[i + 1]);
            let mut out = [0, 0, 0, a];
            for j in 0..3 {
                let v = x[j] as f32 * (1. - k) + y[j] as f32 * k;
                let value = if high < 130 {
                    low as f32 + (high - low) as f32 * (v / 255.).powf(2.) * 0.66
                } else if low > 155 {
                    low as f32 + (high - low) as f32 * v / 255.
                } else {
                    v * (high as f32 / 255.)
                };
                out[j] = value.round() as u8;
            }
            return out;
        }
    }
    let Some(rgb) = theme.color else { return c };
    let [r, g, b, _] = c;
    if b <= g.saturating_add(5) || b < r / 2 {
        return c;
    }
    let low = r.min(g);
    let high = r.max(b);
    let floor = *rgb.iter().min().unwrap() as f32;
    let range = *rgb.iter().max().unwrap() as f32 - floor;
    if range < 10. {
        let gray = ((r as u16 * 3 + g as u16 * 5 + b as u16 * 2) / 10) as u8;
        return [gray, gray, gray, c[3]];
    }
    let mix = (b as f32 - r as f32) / 190.;
    let mut out = c;
    for j in 0..3 {
        let t = (rgb[j] as f32 - floor) / range;
        let delta = if j == 2 {
            mix * 0.36
        } else if j == 0 {
            -mix * 0.36
        } else {
            mix * 0.12
        };
        out[j] = low + ((high - low) as f32 * (t + delta).clamp(0., 1.)) as u8;
    }
    if high >= 220 && low >= 76 {
        let l = (out[0] as f32 * 0.213 + out[1] as f32 * 0.715 + out[2] as f32 * 0.072).min(162.);
        let k = (162. - l) / (255. - l);
        for v in &mut out[..3] {
            *v = (*v as f32 + (255. - *v as f32) * k).round() as u8;
        }
    } else if high < 100 {
        for v in &mut out[..3] {
            *v = low + ((*v - low) as f32 * 0.62) as u8;
        }
    }
    out
}
// Sample only points belonging to the desktop, without storing a screenshot.
pub fn desktop_color() -> Option<[u8; 3]> {
    use std::ptr::null_mut;
    use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
    let area = crate::layer::area();
    let mut sum = [0u32; 3];
    let mut weights = 0;
    unsafe {
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return None;
        }
        for y in 1..5 {
            for x in 1..7 {
                let p = POINT {
                    x: area.w * x / 7,
                    y: area.h * y / 5,
                };
                let root = GetAncestor(WindowFromPoint(p), GA_ROOT);
                if root.is_null() || !crate::shell::desktop(root) {
                    continue;
                }
                let [r, g, b, _] = GetPixel(dc, p.x, p.y).to_le_bytes();
                let weight = (r.max(g).max(b) - r.min(g).min(b)) as u32;
                for (v, c) in sum.iter_mut().zip([r, g, b]) {
                    *v += weight * c as u32;
                }
                weights += weight;
            }
        }
        ReleaseDC(null_mut(), dc);
    }
    (weights > 60).then(|| sum.map(|v| (v / weights) as u8))
}
#[test]
fn preserve_contrast() {
    let mut cfg = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
    cfg.accent = 2;
    select(&cfg, None, None);
    assert_eq!(map([245, 245, 245, 180]), [245, 245, 245, 180]);
    let c = map(crate::draw::PINK);
    assert!(c[0] > c[2]);
    assert_eq!(c[3], 255);
    cfg.accent = 0;
    select(&cfg, None, None);
}

#[test]
fn all_themes_keep_text_legible() {
    use crate::draw::{ICE, LILAC, PALE, PINK, WHITE};
    let mut s = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
    let luma = |c: Ink| {
        let [r, g, b, _] = c.map(|v| {
            let v = v as f32 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        r * 0.2126 + g * 0.7152 + b * 0.0722
    };
    for (i, title) in THEMES.iter().enumerate() {
        s.accent = i as u8;
        select(&s, Some([42, 201, 156]), Some([97, 122, 230]));
        for c in [WHITE, PALE, ICE, LILAC, PINK] {
            let ink = map(c);
            let bg = map([40, 22, 57, 236]);
            assert_eq!(ink[3], 255);
            assert!(
                (luma(ink) + 0.05) / (luma(bg) + 0.05) >= 4.5,
                "{title} {ink:?} / {bg:?}"
            );
        }
    }
    s.accent = 0;
    select(&s, None, None);
}
