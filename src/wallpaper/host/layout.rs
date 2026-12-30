//! Physical monitor rectangles relative to the wallpaper's client origin.
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::{ClientToScreen, EnumDisplayMonitors, HDC, HMONITOR},
};

use super::Screen as Region;

fn origin(hwnd: HWND, extent: (u32, u32)) -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    (super::size(hwnd) == Some(extent) && unsafe { ClientToScreen(hwnd, &mut p) } != 0)
        .then_some((p.x, p.y))
}

/// Return None while Explorer and the display topology disagree, e.g. on
/// hotplug. Never present a partially clipped monitor as a smaller display.
pub(super) fn monitors(hwnd: HWND, extent: (u32, u32)) -> Option<Vec<Region>> {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> BOOL {
        // With no DC or clip rectangle, Windows supplies the entire monitor
        // in screen coordinates, including the taskbar. Enumeration is synchronous.
        let Some(rect) = r.as_ref() else { return 0 };
        (*(data as *mut Vec<RECT>)).push(*rect);
        1
    }

    let start = origin(hwnd, extent)?;
    let mut screens = Vec::<RECT>::new();
    let ok = unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(add),
            std::ptr::addr_of_mut!(screens) as LPARAM,
        )
    };
    if ok == 0 || origin(hwnd, extent)? != start {
        return None;
    }
    regions(&screens, start, extent)
}

fn regions(screens: &[RECT], (ox, oy): (i32, i32), extent: (u32, u32)) -> Option<Vec<Region>> {
    let mut result = Vec::with_capacity(screens.len());
    let mut bounds = (i32::MAX, i32::MAX, 0, 0);
    for r in screens {
        let x = r.left.checked_sub(ox)?;
        let y = r.top.checked_sub(oy)?;
        let right = r.right.checked_sub(ox)?;
        let bottom = r.bottom.checked_sub(oy)?;
        if x < 0 || y < 0 || right <= x || bottom <= y {
            return None;
        }
        let region = (x, y, (right - x) as u32, (bottom - y) as u32);
        if result.contains(&region) {
            continue; // Mirrored outputs share one destination.
        }
        if result
            .iter()
            .any(|&(a, b, w, h)| a < right && b < bottom && x < a + w as i32 && y < b + h as i32)
        {
            return None;
        }
        bounds.0 = bounds.0.min(x);
        bounds.1 = bounds.1.min(y);
        bounds.2 = bounds.2.max(right);
        bounds.3 = bounds.3.max(bottom);
        result.push(region);
    }
    // The bounding box must match. Gaps above or beside shorter monitors
    // are legitimate and never need a separate wallpaper frame.
    if bounds.0 != 0 || bounds.1 != 0 || (bounds.2 as u32, bounds.3 as u32) != extent {
        return None;
    }
    result.sort_unstable();
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn mixed_sizes_negative_axes_and_mirrored_outputs() {
        let main = rect(0, 0, 2560, 1440);
        let left = rect(-1920, 180, 0, 1260);
        let above = rect(100, -1920, 1180, 0);
        let layout = regions(&[main, above, left, main], (-1920, -1920), (4480, 3360));
        assert_eq!(
            layout,
            Some(vec![
                (0, 2100, 1920, 1080),
                (1920, 1920, 2560, 1440),
                (2020, 0, 1080, 1920)
            ])
        );
    }

    #[test]
    fn disconnect_requires_matching_extent_and_origin() {
        let main = rect(0, 0, 2560, 1440);
        for (origin, extent) in [
            ((-1920, 0), (4480, 1440)),
            ((0, 0), (4480, 1440)),
            ((0, -1), (2560, 1441)),
            ((0, 0), (2560, 1439)),
            ((1, 0), (2560, 1440)),
        ] {
            assert!(regions(&[main], origin, extent).is_none());
        }
        assert_eq!(
            regions(&[main], (0, 0), (2560, 1440)),
            Some(vec![(0, 0, 2560, 1440)])
        );
    }

    #[test]
    fn rejects_empty_overlapping_and_overflowing_snapshots() {
        let check = |s: &[RECT]| regions(s, (0, 0), (100, 100));
        assert!(check(&[]).is_none());
        assert!(check(&[rect(0, 0, 60, 100), rect(50, 0, 100, 100)]).is_none());
        assert!(check(&[rect(0, 0, 100, 100), rect(0, 0, 0, 5)]).is_none());
        assert!(regions(&[rect(0, 0, 1, 1)], (i32::MIN, 0), (1, 1)).is_none());
    }
}
