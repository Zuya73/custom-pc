use super::*;
pub fn thermal(fonts: &Fonts, values: [Option<i32>; 2]) -> Pixmap {
    let count = values.iter().flatten().count();
    if count == 0 {
        return Pixmap::new(82, 48).unwrap();
    }
    let mut b = plate(82, 46.);
    for (i, value) in values.into_iter().enumerate() {
        let Some(value) = value else { continue };
        let y = if count == 1 {
            24.
        } else {
            16. + i as f32 * 16.
        };
        text(
            &mut b,
            &fonts.semibold,
            ["CPU", "GPU"][i],
            (22., y),
            11.,
            0.,
            [ICE, LILAC][i],
        );
        let s = format!("{value}°");
        text(&mut b, &fonts.semibold, &s, (57., y), 13., 0., WHITE);
    }
    b
}
pub fn tray(
    fonts: &Fonts,
    hover: Option<usize>,
    progress: f32,
    language: &str,
    expanded: bool,
) -> Pixmap {
    tray_at(fonts, hover, progress, language, expanded, local())
}
pub(crate) fn tray_at(
    fonts: &Fonts,
    hover: Option<usize>,
    progress: f32,
    language: &str,
    expanded: bool,
    now: chrono::NaiveDateTime,
) -> Pixmap {
    let mut b = plate(254, 48.);
    let t = Transform::identity();
    fill(
        &mut b,
        &round(177., 11., 1., 26., 0.5),
        &solid([191, 150, 230, 76]),
        t,
    );
    for (i, x) in [20., 55., 90., 125., 214., 160.].into_iter().enumerate() {
        let k = if expanded && i == 0 {
            1.
        } else {
            hover_value(hover, progress, i)
        };
        highlight(&mut b, x, if i == 4 { 70. } else { 34. }, k);
        if i == 5 {
            text(
                &mut b,
                &fonts.semibold,
                language,
                (x, 24. - k),
                12.,
                0.,
                PALE,
            );
            continue;
        }
        if i == 4 {
            text(
                &mut b,
                &fonts.semibold,
                &now.format("%H:%M").to_string(),
                (x, 16. - k),
                14.,
                0.3,
                WHITE,
            );
            text(
                &mut b,
                &fonts.semibold,
                &now.format("%d.%m.%Y").to_string(),
                (x, 32. - k),
                11.,
                0.1,
                PALE,
            );
            continue;
        }
        let tr = Transform::from_translate(x, 24. - 2. * k);
        let ink = solid(if k > 0.5 { WHITE } else { PALE });
        let mut p = PathBuilder::new();
        match i {
            0 => {
                let dir = if expanded { -1. } else { 1. };
                p.move_to(-5., 2. * dir);
                p.line_to(0., -3. * dir);
                p.line_to(5., 2. * dir);
            }
            1 => {
                line(&mut b, &round(-8., -7., 16., 11., 2.), &ink, 1.55, tr);
                p.move_to(0., 4.);
                p.line_to(0., 7.);
                p.move_to(-4., 7.);
                p.line_to(4., 7.);
            }
            2 => {
                p.move_to(-8., -3.);
                p.line_to(-5., -3.);
                p.line_to(-1., -7.);
                p.line_to(-1., 7.);
                p.line_to(-5., 3.);
                p.line_to(-8., 3.);
                p.close();
                p.move_to(2., -3.);
                p.cubic_to(4., -1.6, 4., 1.6, 2., 3.);
                p.move_to(5., -6.);
                p.cubic_to(9., -3., 9., 3., 5., 6.);
            }
            _ => {
                p.move_to(-7., 5.);
                p.cubic_to(-3., 0., -8., -7., 0., -7.);
                p.cubic_to(8., -7., 3., 0., 7., 5.);
                p.close();
                p.move_to(-1.7, 7.5);
                p.quad_to(0., 9., 1.7, 7.5);
                p.move_to(0., -8.5);
                p.line_to(0., -7.);
            }
        }
        line(
            &mut b,
            &p.finish().unwrap(),
            &ink,
            if i == 0 { 1.9 } else { 1.55 },
            tr,
        );
    }
    b
}
