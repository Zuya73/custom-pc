use super::*;

pub(super) fn thermal(fonts: &Fonts, b: &mut Pixmap, sample: &crate::metrics::Snapshot) {
    let s = b.width() as f32 / 412.;
    let t = Transform::from_scale(s, b.height() as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    label(b, "Пики за час", 81., 23., 15., WHITE);
    label(b, "1 мин / столбец", 206., 23., 12., PALE);
    label(b, "Сейчас", 350., 23., 14., LILAC);
    for (j, ink) in [ICE, LILAC, PINK].into_iter().enumerate() {
        let y = 53. + 35. * j as f32;
        label(b, ["CPU", "GPU", "RAM"][j], 52., y, 16., ink);
        let now = [sample.cpu_c, sample.gpu_c, sample.ram_c][j];
        label(
            b,
            &now.map_or_else(|| "—".into(), |v| format!("{v} °C")),
            350.,
            y,
            16.,
            WHITE,
        );
        fill(
            b,
            &round(86., y - 13., 223., 26., 7.),
            &solid([130, 105, 159, 42]),
            t,
        );
        for (i, p) in sample.thermal.0.iter().enumerate() {
            if p[j] == 0 {
                continue;
            }
            let value = i32::from(p[j]) - 41;
            let h = 2. + 0.19 * value.clamp(0, 100) as f32;
            fill(
                b,
                &round(90. + i as f32 * 3.6, y + 10.5 - h, 2.5, h, 1.25),
                &solid(if value >= crate::palette::threshold(j) {
                    PINK
                } else {
                    ink
                }),
                t,
            );
        }
    }
}

pub(super) fn week(fonts: &Fonts, b: &mut Pixmap, f: &Forecast, offline: bool) {
    let s = b.width() as f32 / 412.;
    let t = Transform::from_scale(s, b.height() as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    label(b, "Ульяновск", 76., 24., 16., WHITE);
    if offline {
        label(
            b,
            &format!("кэш {}", f.at.format("%H:%M")),
            206.,
            24.,
            12.,
            PINK,
        );
    }
    label(b, "7 дней   ›", 341., 24., 15., LILAC);
    let phase = WEATHER_FRAME.get() as f32 * std::f32::consts::TAU / 16.;
    for i in 0..7 {
        let date = f.at + Duration::days(i as i64);
        let weekday = date.weekday().num_days_from_monday() as usize;
        let x = 50. + 52. * i as f32;
        if i == 0 {
            fill(
                b,
                &round(x - 24., 42., 48., 96., 10.),
                &solid([176, 129, 244, 48]),
                t,
            )
        }
        label(
            b,
            &format!("{} {:02}", DAYS[weekday], date.day()),
            x,
            55.,
            12.,
            if weekday >= 5 { PINK } else { PALE },
        );
        let day = if i < 3 {
            Some(&f.days[i])
        } else {
            f.details.extended[i - 3].as_ref()
        };
        let Some(day) = day else {
            label(b, "—", x, 96., 16., PALE);
            continue;
        };
        label(b, &temp(day.high), x, 79., 17., WHITE);
        label(b, &temp(day.low), x, 101., 15., ICE);
        let wet = match day.wet() {
            "Снег с дождём" => "Смеш.",
            v => v,
        };
        let ink = if wet == "Сухо" { PALE } else { LILAC };
        label(b, wet, x, 123., 11., ink);
        let a = phase + i as f32 * 0.7;
        if wet == "Сухо" {
            // A dry day can still be overcast.
            fill(
                b,
                &round(x - 7. + 2. * a.sin(), 135., 14., 2., 1.),
                &solid(ink),
                t,
            );
        } else if wet == "Гроза" {
            let mut flash = PathBuilder::new();
            flash.move_to(x + 2., 130.);
            flash.line_to(x - 2., 135.);
            flash.line_to(x + 2., 135.);
            flash.line_to(x - 2., 141.);
            line(
                b,
                &flash.finish().unwrap(),
                &solid(if a.cos() > 0.6 { WHITE } else { PINK }),
                1.6,
                t,
            );
        } else {
            for j in 0..3 {
                let p = (a / std::f32::consts::TAU + j as f32 / 3.).fract();
                let xx = x + (j as f32 - 1.) * 7.;
                let yy = 131. + 10. * p;
                let opacity = (p * std::f32::consts::PI).sin();
                let color = [ICE[0], ICE[1], ICE[2], (230. * opacity) as u8];
                if wet == "Снег" || wet == "Смеш." && j == 1 {
                    circle(b, xx + a.sin(), yy, 1.8, color, t);
                } else {
                    let mut drop = PathBuilder::new();
                    drop.move_to(xx + 1., yy - 2.);
                    drop.line_to(xx - 1., yy + 2.);
                    line(b, &drop.finish().unwrap(), &solid(color), 1.6, t);
                }
            }
        }
    }
}
