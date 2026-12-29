//! Session-scoped replacements. Never persist a cursor scheme or replace the
//! precision, text, resize, busy, or accessibility-specific cursor roles.
use super::{pointer_image, Pointer, PointerKey, STEPS};
use crate::draw::{circle, fill, gradient, line, solid, ICE, LILAC, PINK};
use tiny_skia::{PathBuilder, Pixmap, Transform};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn hand(size: i32) -> Option<Pixmap> {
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

fn prepare(key: PointerKey) -> Option<[(SYSTEM_CURSOR_ID, Pointer); 3]> {
    Some([
        (OCR_NORMAL, Pointer::new(key)?),
        (OCR_HAND, Pointer::from_image(key, &hand(key.size)?, 12, 3)?),
        (OCR_HELP, Pointer::from_image(key, &help(key.size)?, 2, 2)?),
    ])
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
            assert_eq!(
                roles.each_ref().map(|r| r.0),
                [OCR_NORMAL, OCR_HAND, OCR_HELP]
            );
            assert_ne!(roles[0].1.handle, roles[1].1.handle);
            for (id, p) in roles {
                let (x, y) = if id == OCR_HAND { (12, 3) } else { (2, 2) };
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
