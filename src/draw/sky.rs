use super::*;
use std::f32::consts::TAU;

fn daylight(d: &crate::weather::Details) -> Option<(u32, u32)> {
    let (a, b) = d.daylight.as_ref()?;
    let minutes = |s: &str| {
        chrono::NaiveTime::parse_from_str(s, "%H:%M")
            .ok()
            .map(|t| t.hour() * 60 + t.minute())
    };
    let start = minutes(a)?;
    let end = minutes(b)?;
    (end > start).then_some((start, end))
}

pub(super) fn draw(f: &Fonts, b: &mut Pixmap, w: &Forecast, offline: bool) {
    let s = b.width() as f32 / 412.;
    let t = Transform::from_scale(s, b.height() as f32 / 154.);
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &f.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    let d = &w.details;
    let phase = WEATHER_FRAME.get() as f32 * TAU / 16.;
    label(b, "Солнце и ветер", 88., 25., 16., WHITE);
    if offline {
        label(
            b,
            &format!("кэш {}", w.at.format("%H:%M")),
            211.,
            25.,
            12.,
            PINK,
        );
    }
    f.weather_label(
        b,
        city_name(w),
        if offline { (316., 25.) } else { (269., 25.) },
        if offline { 113. } else { 206. },
        14.,
        LILAC,
    );
    label(b, "›", 385., 25., 16., LILAC);
    if let Some((rise, set)) = daylight(d) {
        let now = w.at.hour() * 60 + w.at.minute();
        let delta = set - rise;
        let pos = |v: f32| (62. + 288. * v, 86. - 40. * (v * TAU / 2.).sin());
        let mut path = PathBuilder::new();
        path.move_to(62., 86.);
        for k in 1..=64 {
            let (x, y) = pos(k as f32 / 64.);
            path.line_to(x, y);
        }
        line(
            b,
            &path.finish().unwrap(),
            &gradient(62., 0., 288., 0., &[ICE, PINK, LILAC]),
            2.,
            t,
        );
        for (x, n, name) in [(62., rise, "Восход"), (350., set, "Закат")] {
            circle(b, x, 86., 3.7, LILAC, t);
            label(
                b,
                &format!("{name} {:02}:{:02}", n / 60, n % 60),
                x + if x < 200. { 14. } else { -14. },
                103.,
                14.,
                WHITE,
            )
        }
        if (rise..=set).contains(&now) {
            let (x, y) = pos((now - rise) as f32 / delta as f32);
            circle(b, x, y, 10. + 1.8 * phase.sin(), [255, 87, 187, 68], t);
            circle(b, x, y, 5., PALE, t)
        }
        label(
            b,
            &format!("{} ч {:02} мин", delta / 60, delta % 60),
            206.,
            81.,
            16.,
            PALE,
        )
    } else {
        label(b, "Нет данных о восходе и закате", 206., 78., 15., PALE)
    }
    let wind = match &d.wind {
        Some(v) => format!("Ветер   {}  {v} м/с", d.direction.as_deref().unwrap_or("")),
        None => "Ветер   —".into(),
    };
    if d.wind.is_some() {
        for j in 0..3 {
            let wave = (phase + j as f32).sin() * 4.;
            fill(
                b,
                &round(
                    44. + wave,
                    122. + 5. * j as f32,
                    if j == 1 { 32. } else { 22. },
                    2.,
                    1.,
                ),
                &solid(ICE),
                t,
            )
        }
    }
    label(b, &wind, 206., 127., 16., ICE)
}
#[test]
fn validates_sun_times() {
    let mut d = crate::weather::Details {
        daylight: Some(("09:07".into(), "16:28".into())),
        ..Default::default()
    };
    assert_eq!(daylight(&d), Some((547, 988)));
    d.daylight = Some(("25:01".into(), "--".into()));
    assert_eq!(daylight(&d), None)
}
