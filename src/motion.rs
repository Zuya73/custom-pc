//! Common animation time for the UI thread. Pass unscaled elapsed / duration.
use std::cell::Cell;
thread_local! {static TIMING:Cell<(f32,u8)>=const{Cell::new((1.,0))};}
pub fn configure(c: &crate::config::Settings) {
    ANIMATIONS.set(c.animations);
    TIMING.set((c.motion_speed.clamp(50, 200) as f32 / 100., c.motion_curve));
}
pub fn scaled(elapsed: f32) -> f32 {
    elapsed * TIMING.get().0
}
pub fn fraction(t: f32) -> f32 {
    let (rate, curve) = TIMING.get();
    let x = (t * rate).clamp(0., 1.);
    match curve {
        1 => x,
        2 => 1. - (1. - x).powi(3),
        _ => x * x * (3. - 2. * x),
    }
}
#[test]
fn transitions_finish_for_each_speed() {
    for speed in [0.5, 1., 2.] {
        for curve in 0..=2 {
            TIMING.set((speed, curve));
            assert_eq!(fraction(0.), 0.);
            assert_eq!(fraction(1. / speed), 1.);
            for i in 1..=201 {
                let x = i as f32 / 100.;
                assert!(fraction(x) >= fraction(x - 0.01));
            }
        }
    }
    TIMING.set((1., 0));
}

use windows_sys::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
};
thread_local! {
 static ANIMATIONS:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};
 static SYSTEM_MOTION:std::cell::Cell<Option<bool>>=const{std::cell::Cell::new(None)};
}
pub(crate) fn invalidate() {
    SYSTEM_MOTION.set(None);
}
pub(crate) fn animations_enabled() -> bool {
    if !ANIMATIONS.get() {
        return false;
    }
    if let Some(value) = SYSTEM_MOTION.get() {
        return value;
    }
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        );
    }
    SYSTEM_MOTION.set(Some(enabled != 0));
    enabled != 0
}
