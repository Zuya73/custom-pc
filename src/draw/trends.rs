use super::*;

pub(super) fn thermal(fonts: &Fonts, b: &mut Pixmap, sample: &crate::metrics::Snapshot) {
    let current = [sample.cpu_c, sample.gpu_c, sample.ram_c];
    let visible: [bool; 3] = std::array::from_fn(|j| {
        current[j].is_some() || sample.thermal.0.iter().any(|row| row[j] != 0)
    });
    let head = (sample.thermal.0[59], visible);
    if HEAD.get().0 != head {
        HEAD.set((head, Some(std::time::Instant::now())))
    }
    let s = b.width() as f32 / 412.;
    let t = Transform::from_scale(s, b.height() as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    label(b, "Пики за час", 81., 23., 15., WHITE);
    label(b, "1 мин / столбец", 206., 23., 12., PALE);
    label(b, "Сейчас", 350., 23., 14., LILAC);
    for (j, ink) in [ICE, LILAC, PINK].into_iter().enumerate() {
        if !visible[j] {
            continue;
        }
        let y = thermal_y(visible, j);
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
    fonts.weather_label(
        b,
        city_name(f),
        if offline { (89., 24.) } else { (146., 24.) },
        if offline { 130. } else { 244. },
        16.,
        WHITE,
    );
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
        let relative = fonts.options.relative_day(i);
        label(
            b,
            &relative.map_or_else(
                || format!("{} {:02}", DAYS[weekday], date.day()),
                str::to_owned,
            ),
            x,
            55.,
            if relative.is_some() { 10.5 } else { 12. },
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

fn thermal_y(visible: [bool; 3], j: usize) -> f32 {
    let count = visible.into_iter().filter(|v| *v).count() as f32;
    let before = visible[..j].iter().filter(|v| **v).count() as f32;
    88. + 35. * (before - (count - 1.) / 2.)
}
type ThermalHead = (([u8; 3], [bool; 3]), Option<std::time::Instant>);
thread_local! {static HEAD:std::cell::Cell<ThermalHead>=const{std::cell::Cell::new((([0;3],[false;3]),None))};}
pub(super) fn thermal_head(b: &mut Pixmap) {
    let ((head, visible), at) = HEAD.get();
    let Some(at) = at else { return };
    let k = at.elapsed().as_secs_f32() / 0.32;
    if k >= 1. || !crate::motion::animations_enabled() {
        return;
    }
    let t = crate::draw::card_overlay(b);
    for (j, p) in head.into_iter().enumerate() {
        if p == 0 {
            continue;
        }
        let h = 2. + 0.19 * (i32::from(p) - 41).clamp(0, 100) as f32;
        let y = thermal_y(visible, j) + 10.5 - h * (1. - (1. - k).powi(3));
        let mut ink = [ICE, LILAC, PINK][j];
        ink[3] = ((1. - k) * 220.) as u8;
        circle(b, 303.7, y, 3.8, ink, t);
    }
}
pub(super) fn rain(fonts: &Fonts, b: &mut Pixmap, f: &Forecast, offline: bool) {
    let s = b.width() as f32 / 412.;
    let t = Transform::from_scale(s, b.height() as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    label(b, "Осадки", 65., 26., 17., WHITE);
    if offline {
        label(
            b,
            &format!("кэш {}", f.at.format("%H:%M")),
            206.,
            26.,
            12.,
            PINK,
        );
    }
    label(b, "По часам   ›", 327., 26., 14., LILAC);
    if f.details.hours.is_empty() {
        label(b, "Нет почасового прогноза", 206., 94., 16., PALE);
        return;
    }
    for (i, (hour, _, percent)) in f.details.hours.iter().take(6).enumerate() {
        let x = 51. + i as f32 * 62.;
        label(b, &format!("{hour:02}:00"), x, 126., 13., PALE);
        fill(
            b,
            &round(x - 16., 63., 32., 47., 6.),
            &solid([132, 116, 188, 47]),
            t,
        );
        if let Some(v) = percent.filter(|n| *n <= 100) {
            if v > 0 {
                let h = (47. * v as f32 / 100.).max(2.);
                fill(
                    b,
                    &round(x - 16., 110. - h, 32., h, 6.),
                    &gradient(0., 110., 0., -47., &[ICE, LILAC, PINK]),
                    t,
                );
            }
            label(
                b,
                &format!("{v}%"),
                x,
                50.,
                15.,
                if v >= 70 { PINK } else { ICE },
            );
        } else {
            label(b, "—", x, 50., 15., LILAC);
        }
    }
}

const LABELS: [&str; 4] = ["CPU", "GPU", "RAM", "VRAM"];
const TINT: [Ink; 4] = [ICE, LILAC, PINK, [237, 173, 255, 255]];
fn tick(b: &mut Pixmap, t: Transform, x: f32, ratio: f32, start: f32, ink: Ink) {
    let a = (144. + 252. * ratio).to_radians();
    let (dy, dx) = a.sin_cos();
    let mut p = PathBuilder::new();
    p.move_to(x + start * dx, 66. + start * dy);
    p.line_to(x + 40. * dx, 66. + 40. * dy);
    line(
        b,
        &p.finish().unwrap(),
        &solid(ink),
        if start < 34. { 2.4 } else { 1.5 },
        t,
    );
}
fn metric(n: usize, order: u8) -> usize {
    (n + usize::from(order)) % 4
}

pub(super) fn overview(f: &Fonts, b: &mut Pixmap, s: &crate::metrics::Snapshot) {
    use crate::metrics::gb;
    let z = b.width() as f32 / 412.;
    let t = Transform::from_scale(z, b.height() as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &f.semibold, txt, (x * z, y * z), size * z, 0., c)
    };
    let load = s.loads();
    let memo = |m: crate::metrics::Memory| format!("{} / {} ГБ", gb(m.used), gb(m.total));
    let detail = [
        s.ghz.map(|v| format!("{v:.2} ГГц").replace('.', ",")),
        s.gpu_clock.map(|v| format!("{v} МГц")),
        s.ram.map(memo),
        s.vram.map(memo),
    ];
    let temps = [s.cpu_c, s.gpu_c, s.ram_c, None];
    for n in 0..4 {
        let j = metric(n, f.options.metric_order);
        let value = load[j].map_or_else(|| "—".into(), |v| format!("{v}%"));
        let temp = temps[j].map(|v| format!("{v} °C"));
        let info = detail[j].as_deref();
        let ink = TINT[j];
        if f.options.gauge {
            let x = 65. + 94. * n as f32;
            circle(b, x, 66., 42., [10, 7, 23, 165], t);
            circle(b, x, 66., 32., [125, 94, 194, 44], t);
            for k in 0..=30 {
                tick(
                    b,
                    t,
                    x,
                    k as f32 / 30.,
                    if k % 5 == 0 { 32. } else { 36. },
                    if k >= 26 {
                        [255, 92, 134, 165]
                    } else {
                        [191, 158, 246, 95]
                    },
                );
            }
            label(b, LABELS[j], x, 52., 12., ink);
            label(
                b,
                &value,
                x,
                75.,
                if value.len() > 3 { 20. } else { 24. },
                WHITE,
            );
            label(
                b,
                temp.as_deref().or(info).unwrap_or_default(),
                x,
                121.,
                if temp.is_some() { 16. } else { 12. },
                PALE,
            );
        } else {
            let y = 25. + 32. * n as f32;
            circle(b, 29., y + 4., 3.2, ink, t);
            label(b, LABELS[j], 66., y + 4., 16., WHITE);
            if let Some(info) = info {
                label(
                    b,
                    info,
                    if temp.is_some() { 172. } else { 208.5 },
                    y,
                    if info.chars().count() > 14 { 12. } else { 14. },
                    PALE,
                );
            }
            if let Some(temp) = temp {
                label(
                    b,
                    &temp,
                    if info.is_some() { 278. } else { 208.5 },
                    y,
                    14.,
                    ink,
                );
            }
            label(b, &value, 352., y + 4., 18., WHITE);
            fill(
                b,
                &round(108., y + 10., 201., 4., 2.),
                &solid([159, 126, 187, 72]),
                t,
            );
        }
    }
}
pub(super) fn bars(b: &mut Pixmap, values: [f32; 4], order: u8, gauge: bool) {
    let t = crate::draw::card_overlay(b);
    for n in 0..4 {
        let j = metric(n, order);
        let value = values[j].clamp(0., 100.);
        if value <= 0. {
            continue;
        }
        let ink = TINT[j];
        if gauge {
            let x = 65. + 94. * n as f32;
            for k in 0..=(value * 0.3).round() as usize {
                tick(
                    b,
                    t,
                    x,
                    k as f32 / 30.,
                    if k % 5 == 0 { 32. } else { 36. },
                    if k >= 26 { [255, 69, 105, 255] } else { ink },
                );
            }
            tick(b, t, x, value / 100., 30., WHITE);
        } else {
            let mut dim = ink;
            dim[3] = 145;
            let w = (2.01 * value).max(4.);
            fill(
                b,
                &round(108., 35. + 32. * n as f32, w, 4., 2.),
                &gradient(108., 0., w, 0., &[dim, ink]),
                t,
            );
        }
    }
}
pub(super) fn loads(f: &Fonts, b: &mut Pixmap, s: &crate::metrics::Snapshot) {
    let z = b.width() as f32 / 412.;
    let t = Transform::from_scale(z, b.height() as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &f.semibold, txt, (x * z, y * z), size * z, 0., c)
    };
    label(b, "Загрузка", 64., 21., 13., PALE);
    label(b, "Последние 60 с", 203., 21., 13., LILAC);
    label(b, "Сейчас", 354., 21., 13., PALE);
    let loads = s.loads();
    for n in 0..4 {
        let j = metric(n, f.options.metric_order);
        let y = 45. + 27. * n as f32;
        label(b, LABELS[j], 59., y, 14., TINT[j]);
        label(
            b,
            &loads[j].map_or_else(|| "—".into(), |v| format!("{v}%")),
            354.,
            y,
            15.,
            WHITE,
        );
        fill(
            b,
            &round(101., y - 11., 208., 22., 6.),
            &solid([100, 75, 129, 55]),
            t,
        );
        for (p, sample) in s.history.iter().enumerate() {
            if let Some(v) = sample[j] {
                let h = 2. + 0.15 * v as f32;
                fill(
                    b,
                    &round(106. + 6.7 * p as f32, y + 8. - h, 4.2, h, 2.),
                    &solid(TINT[j]),
                    t,
                );
            }
        }
    }
}
