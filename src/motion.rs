//! Common animation time for the UI thread. Pass unscaled elapsed / duration.
use std::cell::Cell;
thread_local! {static TIMING:Cell<(f32,u8)>=const{Cell::new((1.,0))};}
pub fn configure(c: &crate::config::Settings) {
    TIMING.set((c.motion_speed.clamp(50, 200) as f32 / 100., c.motion_curve));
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
