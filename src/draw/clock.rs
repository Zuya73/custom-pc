use super::*;
use std::f32::consts::TAU;

fn stroke(b: &mut Pixmap, t: Transform, a: (f32, f32), z: (f32, f32), width: f32, ink: Ink) {
    let mut p = PathBuilder::new();
    p.move_to(a.0, a.1);
    p.line_to(z.0, z.1);
    line(b, &p.finish().unwrap(), &solid(ink), width, t);
}
fn digit(b: &mut Pixmap, t: Transform, x: f32, n: u32, ink: Ink) {
    let mask = [0x3f, 6, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 7, 0x7f, 0x6f][n as usize];
    for (i, (a, y, w, h)) in [
        (4., 0., 34., 6.),
        (37., 5., 6., 30.),
        (37., 41., 6., 30.),
        (4., 70., 34., 6.),
        (0., 41., 6., 30.),
        (0., 5., 6., 30.),
        (4., 35., 34., 6.),
    ]
    .into_iter()
    .enumerate()
    {
        let mut c = ink;
        if mask & (1 << i) == 0 {
            c[3] = 16
        }
        fill(b, &round(x + a, y + 23., w, h, 2.), &solid(c), t)
    }
}
pub(super) fn face(f: &Fonts, b: &mut Pixmap, t: Transform, now: NaiveDateTime) {
    let s = b.width() as f32 / 412.;
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &f.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    let (h, suffix) = f.options.clock_hour(now);
    let m = now.minute();
    let date = if f.options.short_date {
        now.format("%d.%m.%Y").to_string()
    } else {
        format!(
            "{}   ·   {:02} {}",
            DAYS[now.weekday().num_days_from_monday() as usize],
            now.day(),
            MONTHS[now.month0() as usize].to_uppercase()
        )
    };
    let pos = |x: f32, y: f32, angle: f32, r: f32| (x + angle.cos() * r, y + angle.sin() * r);
    let shift = if suffix.is_some() { 16. } else { 0. };
    match f.options.clock_style {
        2 => {
            let p = |v: f32, r: f32| pos(85., 77., (v - 0.25) * TAU, r);
            circle(b, 85., 77., 59., [179, 142, 255, 24], t);
            for k in 0..60 {
                let a = k as f32 / 60.;
                let big = k % 5 == 0;
                stroke(
                    b,
                    t,
                    p(a, if big { 46. } else { 51. }),
                    p(a, 54.),
                    if big { 2.8 } else { 1. },
                    if big { LILAC } else { [179, 142, 255, 108] },
                )
            }
            stroke(
                b,
                t,
                (85., 77.),
                p((h as f32 + m as f32 / 60.) / 12., 29.),
                5.,
                WHITE,
            );
            stroke(b, t, (85., 77.), p(m as f32 / 60., 42.), 3., PINK);
            circle(b, 85., 77., 4., PINK, t);
            label(b, &format!("{h:02}:{m:02}"), 267. - shift, 59., 50., WHITE);
            if let Some(am) = suffix {
                label(b, am, 349., 60., 17., PINK)
            }
            label(b, &date, 267., 106., 17., PALE);
            return;
        }
        4 => {
            for (x, v, max, name, ink) in [
                (
                    121.,
                    h,
                    if suffix.is_some() { 12 } else { 24 },
                    suffix.unwrap_or("ЧАСЫ"),
                    ICE,
                ),
                (291., m, 60, "МИН", PINK),
            ] {
                for j in 0..=48 {
                    let a = (144. + 252. * j as f32 / 48.).to_radians();
                    let mut c = ink;
                    if j * max > 48 * v {
                        c[3] = 48;
                    }
                    stroke(
                        b,
                        t,
                        pos(x, 73., a, if j % 4 == 0 { 43. } else { 48. }),
                        pos(x, 73., a, 54.),
                        2.3,
                        c,
                    )
                }
                label(b, &format!("{v:02}"), x, 65., 41., WHITE);
                label(b, name, x, 96., 12., ink)
            }
        }
        kind => {
            for (i, v) in [h / 10, h % 10, m / 10, m % 10].into_iter().enumerate() {
                let x = [89., 153., 216., 280.][i] - shift + if i < 2 { -5. } else { 5. };
                if kind == 3 {
                    fill(
                        b,
                        &round(x - 7., 19., 57., 85., 9.),
                        &gradient(
                            0.,
                            19.,
                            0.,
                            85.,
                            &[[179, 142, 255, 76], [179, 142, 255, 24]],
                        ),
                        t,
                    );
                    label(b, &v.to_string(), x + 21.5, 60., 67., WHITE);
                    stroke(b, t, (x - 7., 62.), (x + 50., 62.), 2., [23, 13, 35, 225])
                } else {
                    digit(b, t, x, v, if i < 2 { ICE } else { PALE })
                }
            }
            for y in [49., 74.] {
                circle(b, 206. - shift, y, 3.8, PINK, t)
            }
            if let Some(am) = suffix {
                label(b, am, 353., 61., 17., LILAC)
            }
        }
    }
    label(b, &date, 206., 127., 17., PALE);
}
