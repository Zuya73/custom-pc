use crate::draw::Ink;
use std::cell::Cell;
thread_local! {static THEME:Cell<Option<[u8;3]>>=const{Cell::new(None)};}
pub fn select(mode: u8, cover: Option<[u8; 3]>, wall: Option<[u8; 3]>) -> bool {
    let color = match mode {
        1 => Some([71, 215, 255]),
        2 => Some([255, 126, 77]),
        3 => cover,
        4 => wall,
        _ => None,
    };
    THEME.replace(color) != color
}
// Only remap purple/blue design colors. Application icons are separate bitmaps.
pub fn map(c: Ink) -> Ink {
    let Some(rgb) = THEME.get() else { return c };
    let [r, g, b, _] = c;
    if b <= g.saturating_add(5) || b < r / 2 {
        return c;
    }
    let low = r.min(g);
    let high = r.max(b);
    let floor = *rgb.iter().min().unwrap() as f32;
    let range = *rgb.iter().max().unwrap() as f32 - floor;
    if range < 10. {
        return c;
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
    select(2, None, None);
    assert_eq!(map([245, 245, 245, 180]), [245, 245, 245, 180]);
    let c = map(crate::draw::PINK);
    assert!(c[0] > c[2]);
    assert_eq!(c[3], 255);
    select(0, None, None);
}
