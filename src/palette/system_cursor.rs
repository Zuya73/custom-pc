//! Session-scoped replacements. Never persist changes to the user scheme.
use super::{pointer_image, Pointer, PointerKey, STEPS};
use crate::draw::{circle, fill, gradient, line, solid, ICE, LILAC, PINK};
use tiny_skia::{PathBuilder, Pixmap, Transform};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(crate) fn hand(size: i32) -> Option<Pixmap> {
    let mut image = Pixmap::new(size as u32, size as u32)?;
    let t = Transform::from_scale(size as f32 / 32., size as f32 / 32.);
    let mut p = PathBuilder::new();
    p.move_to(10., 16.);
    p.line_to(10., 5.);
    p.cubic_to(10., 1.5, 15., 1.5, 15., 5.);
    p.line_to(15., 11.);
    p.cubic_to(15., 8.5, 19.5, 8.5, 19.5, 11.);
    p.line_to(19.5, 12.);
    p.cubic_to(19.5, 10., 24., 10., 24., 13.);
    p.line_to(24., 14.);
    p.cubic_to(24., 12., 28., 12., 28., 15.);
    p.line_to(28., 19.);
    p.cubic_to(28., 24., 25., 25., 25., 29.);
    p.line_to(13., 29.);
    p.cubic_to(13., 26., 9., 24., 7., 21.);
    p.line_to(4., 17.);
    p.cubic_to(2., 14., 5., 12., 7., 13.5);
    p.close();
    let path = p.finish()?;
    let dark = solid([12, 7, 23, 255]);
    line(&mut image, &path, &dark, 2.8, t);
    fill(
        &mut image,
        &path,
        &gradient(10., 3., 15., 25., &[ICE, LILAC, PINK]),
        t,
    );
    line(&mut image, &path, &solid([255, 255, 255, 230]), 0.8, t);
    for (x, y) in [(15., 11.), (19.5, 12.), (24., 14.)] {
        let mut seam = PathBuilder::new();
        seam.move_to(x, y);
        seam.line_to(x, y + 5.);
        line(
            &mut image,
            &seam.finish()?,
            &solid([22, 10, 35, 180]),
            1.2,
            t,
        );
    }
    Some(image)
}
fn help(size: i32) -> Option<Pixmap> {
    let mut image = pointer_image(size)?;
    let t = Transform::from_scale(size as f32 / 32., size as f32 / 32.);
    circle(&mut image, 24., 8., 7., [12, 7, 23, 255], t);
    circle(&mut image, 24., 8., 6., ICE, t);
    let mut mark = PathBuilder::new();
    mark.move_to(21.5, 6.8);
    mark.cubic_to(21.5, 3., 26.5, 3., 26.5, 6.);
    mark.cubic_to(26.5, 8., 24., 7.5, 24., 10.);
    line(
        &mut image,
        &mark.finish()?,
        &solid([12, 7, 23, 255]),
        1.6,
        t,
    );
    circle(&mut image, 24., 11.8, 0.95, [12, 7, 23, 255], t);
    Some(image)
}

const ROLES: [SYSTEM_CURSOR_ID; 14] = [
    OCR_NORMAL,
    OCR_HAND,
    OCR_HELP,
    OCR_WAIT,
    OCR_APPSTARTING,
    OCR_NO,
    OCR_CROSS,
    OCR_IBEAM,
    OCR_UP,
    OCR_SIZEWE,
    OCR_SIZENS,
    OCR_SIZENESW,
    OCR_SIZENWSE,
    OCR_SIZEALL,
];

fn hotspot(id: SYSTEM_CURSOR_ID) -> (i32, i32) {
    match id {
        OCR_HAND => (12, 3),
        OCR_NORMAL | OCR_HELP | OCR_APPSTARTING => (2, 2),
        OCR_UP => (16, 3),
        _ => (16, 16),
    }
}
pub(crate) fn strokes(id: SYSTEM_CURSOR_ID, size: i32) -> Option<Pixmap> {
    let mut image = if id == OCR_APPSTARTING {
        pointer_image(size)?
    } else {
        Pixmap::new(size as u32, size as u32)?
    };
    let t = Transform::from_scale(size as f32 / 32., size as f32 / 32.);
    let mut p = PathBuilder::new();
    let mut segment = |x, y, u, v| {
        p.move_to(x, y);
        p.line_to(u, v);
    };
    let width = match id {
        OCR_CROSS => {
            segment(16., 2., 16., 12.5);
            segment(16., 19.5, 16., 30.);
            segment(2., 16., 12.5, 16.);
            segment(19.5, 16., 30., 16.);
            1.4
        }
        OCR_IBEAM => {
            segment(16., 5., 16., 27.);
            for (cap, join) in [(4., 6.), (28., 26.)] {
                segment(11., cap, 16., join);
                segment(16., join, 21., cap);
            }
            1.6
        }
        OCR_UP => {
            segment(16., 3., 16., 29.);
            segment(16., 3., 7., 13.);
            segment(16., 3., 25., 13.);
            2.8
        }
        OCR_NO => {
            p.push_circle(16., 16., 11.);
            p.move_to(8., 8.);
            p.line_to(24., 24.);
            3.2
        }
        OCR_WAIT | OCR_APPSTARTING => {
            // A broken ring leaves the target visible. Use a smaller badge
            // beside the pointer when the application is still interactive.
            let (x, y, r) = if id == OCR_WAIT {
                (16., 16., 11.)
            } else {
                (24., 8., 5.2)
            };
            for i in 0..=32 {
                let angle = i as f32 * 0.17;
                let (s, c) = angle.sin_cos();
                if i == 0 {
                    p.move_to(x + r * c, y + r * s);
                } else {
                    p.line_to(x + r * c, y + r * s);
                }
            }
            if id == OCR_WAIT {
                3.4
            } else {
                2.
            }
        }
        OCR_SIZEALL | OCR_SIZEWE | OCR_SIZENS | OCR_SIZENESW | OCR_SIZENWSE => {
            // Each pair shares a centered hotspot, including both diagonals.
            let mut axis = |dx: f32, dy: f32| {
                segment(16. - dx, 16. - dy, 16. + dx, 16. + dy);
                for sign in [-1., 1.] {
                    let (u, v) = (16. + sign * dx, 16. + sign * dy);
                    for side in [-1., 1.] {
                        segment(
                            u,
                            v,
                            u - 0.4 * sign * dx + 0.38 * side * dy,
                            v - 0.4 * sign * dy - 0.38 * side * dx,
                        );
                    }
                }
            };
            match id {
                OCR_SIZENWSE => axis(9., 9.),
                OCR_SIZENESW => axis(9., -9.),
                OCR_SIZEWE => axis(12., 0.),
                OCR_SIZENS => axis(0., 12.),
                _ => {
                    axis(12., 0.);
                    axis(0., 12.);
                }
            }
            2.2
        }
        _ => return None,
    };
    let path = p.finish()?;
    line(&mut image, &path, &solid([10, 5, 21, 255]), width + 2.3, t);
    let paint = if id == OCR_APPSTARTING {
        gradient(18., 2., 11., 11., &[ICE, LILAC, PINK])
    } else {
        gradient(4., 4., 24., 24., &[ICE, LILAC, PINK])
    };
    line(&mut image, &path, &paint, width, t);
    Some(image)
}
fn prepare(key: PointerKey) -> Option<Vec<(SYSTEM_CURSOR_ID, Pointer)>> {
    ROLES
        .into_iter()
        .map(|role| {
            let image = match role {
                OCR_NORMAL => pointer_image(key.size)?,
                OCR_HAND => hand(key.size)?,
                OCR_HELP => help(key.size)?,
                _ => strokes(role, key.size)?,
            };
            let (x, y) = hotspot(role);
            Some((role, Pointer::from_image(key, &image, x, y)?))
        })
        .collect()
}

fn install(key: PointerKey) -> bool {
    let Some(roles) = prepare(key) else {
        return false;
    };
    for (role, pointer) in roles {
        // USER32 consumes the private cursor on successful substitution.
        if unsafe { SetSystemCursor(pointer.handle, role) } == 0 {
            return false;
        }
        std::mem::forget(pointer);
    }
    true
}

fn reload() -> bool {
    unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, std::ptr::null_mut(), 0) != 0 }
}

#[derive(Default)]
struct State {
    last: Option<PointerKey>,
    dirty: bool,
}
impl State {
    fn sync(
        &mut self,
        requested: Option<PointerKey>,
        apply: impl FnOnce(PointerKey) -> bool,
        reset: impl FnOnce() -> bool,
    ) {
        if let Some(key) = requested {
            if key.step < STEPS || self.last == Some(key) {
                return;
            }
            self.last = Some(key);
            // Set before the first mutation so unwinding also restores the scheme.
            self.dirty = true;
            if apply(key) {
                return;
            }
            eprintln!("Не удалось применить курсор Neon");
        } else {
            self.last = None;
        }
        if self.dirty {
            self.dirty = !reset();
            if self.dirty {
                eprintln!("Не удалось восстановить курсоры Windows");
            }
        }
    }
}

#[derive(Default)]
pub struct CursorSession(State);
impl CursorSession {
    pub fn sync(&mut self, enabled: bool) {
        let key = enabled
            .then(|| PointerKey::current(unsafe { GetSystemMetrics(SM_CXCURSOR) }.clamp(24, 128)));
        self.0.sync(key, install, reload)
    }
}
impl Drop for CursorSession {
    fn drop(&mut self) {
        self.sync(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_handles_are_private_and_have_correct_hotspots() {
        use windows_sys::Win32::Graphics::Gdi::DeleteObject;
        for size in [24, 32, 40, 48, 64, 96, 128] {
            let roles = prepare(PointerKey::current(size)).unwrap();
            assert_eq!(roles.len(), 14);
            assert_eq!(
                roles
                    .iter()
                    .map(|r| r.0)
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                14
            );
            assert_ne!(roles[0].1.handle, roles[1].1.handle);
            for (id, p) in roles {
                let (x, y) = match id {
                    OCR_NORMAL | OCR_HELP | OCR_APPSTARTING => (2, 2),
                    OCR_HAND => (12, 3),
                    OCR_UP => (16, 3),
                    _ => (16, 16),
                };
                unsafe {
                    let mut info: ICONINFO = std::mem::zeroed();
                    assert_ne!(GetIconInfo(p.handle, &mut info), 0);
                    DeleteObject(info.hbmMask);
                    DeleteObject(info.hbmColor);
                    assert_eq!(info.fIcon, 0);
                    assert_eq!(info.xHotspot, ((size * x + 16) / 32) as u32);
                    assert_eq!(info.yHotspot, ((size * y + 16) / 32) as u32);
                }
            }
        }
    }
    #[test]
    fn rollback_and_retries_without_touching_user32() {
        let mut s = State::default();
        let k = PointerKey::current(32);
        s.sync(None, |_| panic!(), || panic!());
        s.sync(Some(k), |_| true, || panic!());
        s.sync(Some(k), |_| panic!(), || panic!());
        s.sync(Some(PointerKey { step: 1, ..k }), |_| panic!(), || panic!());
        assert!(s.dirty);
        s.sync(Some(PointerKey { size: 48, ..k }), |_| false, || true);
        assert!(!s.dirty);
        s.sync(Some(k), |_| true, || panic!());
        s.sync(None, |_| panic!(), || false);
        assert!(s.dirty);
        s.sync(None, |_| panic!(), || true);
        assert!(!s.dirty);
        s.sync(None, |_| panic!(), || panic!());
    }
}
