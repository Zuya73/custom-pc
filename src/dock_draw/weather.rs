use super::*;
fn sky_icon(b: &mut Pixmap, condition: &str) {
    use crate::draw::circle;
    let t = Transform::identity();
    let c = condition.to_lowercase();
    let snow = c.contains("снег") || c.contains("метел");
    let rain = c.contains("дожд") || c.contains("лив") || c.contains("морос");
    let storm = c.contains("гроз");
    let clear = c.contains("ясно") || c.contains("малообл") || c.contains("проясн");
    if clear {
        let (x, y) = if c.contains("ясно") {
            (31., 24.)
        } else {
            (35., 20.)
        };
        let sun = [255, 197, 121, 255];
        circle(b, x, y, 6., sun, t);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            circle(b, x + a.cos() * 9.7, y + a.sin() * 9.7, 1.3, sun, t);
        }
        if c.contains("ясно") {
            return;
        }
    }
    let wet = rain || snow || storm;
    let y = if wet { 28. } else { 31. };
    let mut p = PathBuilder::new();
    p.move_to(24., y);
    p.cubic_to(16., y, 17., y - 10., 24., y - 10.);
    p.cubic_to(26., y - 19., 38., y - 17., 38., y - 10.);
    p.cubic_to(46., y - 10., 46., y, 38., y);
    p.close();
    fill(
        b,
        &p.finish().unwrap(),
        &gradient(25., y - 14., 7., 14., &[PALE, ICE]),
        t,
    );
    if storm {
        let mut p = PathBuilder::new();
        p.move_to(31., 26.);
        p.line_to(35., 26.);
        p.line_to(32., 30.);
        p.line_to(35., 30.);
        p.line_to(28., 38.);
        p.line_to(30., 32.);
        p.line_to(27., 32.);
        p.close();
        fill(b, &p.finish().unwrap(), &solid([255, 205, 120, 255]), t);
    } else if wet {
        for x in [25., 31., 37.] {
            if snow {
                circle(b, x, 32.5, 1.35, WHITE, t)
            } else {
                let mut p = PathBuilder::new();
                p.move_to(x + 0.8, 31.);
                p.line_to(x - 0.8, 34.);
                line(
                    b,
                    &p.finish().unwrap(),
                    &solid([124, 213, 255, 255]),
                    1.8,
                    t,
                );
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherChip {
    pub city: String,
    pub temp: Option<i32>,
    pub condition: String,
    pub cached: bool,
    pub url: String,
}
impl WeatherChip {
    pub fn from_forecast(f: Option<&crate::weather::Forecast>) -> Self {
        Self {
            city: f.map_or("", |v| v.city.trim()).to_owned(),
            temp: f.map(|v| v.temp),
            condition: f.map_or("", |v| v.condition.as_str()).to_owned(),
            cached: f.is_some_and(|v| v.from_cache),
            url: f.map_or_else(|| crate::weather::URL.to_owned(), |v| v.url()),
        }
    }

    pub fn title(&self) -> &str {
        if self.city.is_empty() {
            "Погода"
        } else {
            &self.city
        }
    }
}

// Match the renderer's glyph advances, leaving room for the temperature.
fn city_label(fonts: &Fonts, city: &str) -> (String, f32) {
    let font = &fonts.semibold;
    const LIMIT: f32 = 95.;
    for size in [14., 13., 12., 11.] {
        let mut width = 0.;
        let mut cut = 0;
        let dots = font.metrics('…', size).advance_width;
        for (i, ch) in city.char_indices() {
            width += font.metrics(ch, size).advance_width;
            if width + dots <= LIMIT {
                cut = i + ch.len_utf8();
            }
            if width > LIMIT {
                break;
            }
        }
        if width <= LIMIT {
            return (city.into(), size);
        }
        if size == 11. {
            return (format!("{}…", city[..cut].trim_end()), size);
        }
    }
    unreachable!()
}

#[test]
fn weather_chip_long_city_stays_inside_pill() {
    let fonts = Fonts::load().unwrap();
    let mut chip = WeatherChip::from_forecast(None);
    chip.city = "Петропавловск-Камчатский".into();
    chip.temp = Some(-39);
    let (label, size) = city_label(&fonts, chip.title());
    assert!(label.ends_with('…'));
    assert!(
        label
            .chars()
            .map(|ch| fonts.semibold.metrics(ch, size).advance_width)
            .sum::<f32>()
            <= 95.
    );
    assert_eq!(city_label(&fonts, "Омск"), ("Омск".to_string(), 14.));
    let plain = background(920, &fonts, None, false);
    let current = background(920, &fonts, Some(&chip), false);
    chip.cached = true;
    let cached = background(920, &fonts, Some(&chip), false);
    assert_ne!(current.data(), cached.data());
    for (a, b) in plain
        .data()
        .as_chunks::<{ 920 * 4 }>()
        .0
        .iter()
        .zip(cached.data().as_chunks::<{ 920 * 4 }>().0)
    {
        assert_eq!(&a[200 * 4..], &b[200 * 4..]);
    }
    assert_eq!(
        background(919, &fonts, None, false).data(),
        background(919, &fonts, Some(&chip), false).data()
    );
}

pub fn background(
    width: i32,
    fonts: &Fonts,
    weather: Option<&WeatherChip>,
    highlight: bool,
) -> Pixmap {
    let w = width.max(1) as u32;
    let mut b = Pixmap::new(w, 48).unwrap();
    let t = Transform::identity();
    b.fill(crate::draw::color([17, 11, 26, 255]));
    b.fill_rect(
        tiny_skia::Rect::from_xywh(0., 0., w as f32, 48.).unwrap(),
        &gradient(
            0.,
            0.,
            w as f32,
            0.,
            &[
                [28, 18, 40, 255],
                [18, 11, 29, 255],
                [34, 18, 41, 255],
                [17, 12, 28, 255],
            ],
        ),
        t,
        None,
    );
    b.fill_rect(
        tiny_skia::Rect::from_xywh(0., 0., w as f32, 1.).unwrap(),
        &gradient(
            0.,
            0.,
            w as f32,
            0.,
            &[
                [108, 74, 148, 255],
                [64, 42, 90, 255],
                [129, 55, 109, 255],
                [84, 59, 114, 255],
            ],
        ),
        t,
        None,
    );
    if let Some(weather) = weather.filter(|_| width >= 920) {
        let p = round(8., 5., 190., 38., 16.);
        fill(
            &mut b,
            &p,
            &gradient(8., 5., 190., 38., &[[52, 35, 74, 255], [34, 21, 49, 255]]),
            t,
        );
        if highlight {
            fill(&mut b, &p, &solid([214, 164, 255, 32]), t);
        }
        line(
            &mut b,
            &p,
            &if highlight {
                edge(198., 38.)
            } else {
                solid([126, 89, 167, 175])
            },
            1.2,
            t,
        );
        sky_icon(&mut b, &weather.condition);
        if let Some(temp) = weather.temp {
            let degrees = format!(
                "{}{}°",
                if temp < 0 { "−" } else { "" },
                temp.unsigned_abs()
            );
            text(
                &mut b,
                &fonts.semibold,
                &degrees,
                (71., 24.),
                17.,
                0.,
                WHITE,
            );
            let (label, size) = city_label(fonts, weather.title());
            if weather.cached {
                text(
                    &mut b,
                    &fonts.semibold,
                    &label,
                    (141., 17.),
                    size.min(13.),
                    0.,
                    PALE,
                );
                text(&mut b, &fonts.semibold, "кэш", (141., 31.), 11., 0., LILAC);
            } else {
                text(&mut b, &fonts.semibold, &label, (141., 24.), size, 0., PALE);
            }
        } else {
            text(
                &mut b,
                &fonts.semibold,
                "Погода",
                (115., 17.),
                13.,
                0.,
                WHITE,
            );
            text(
                &mut b,
                &fonts.semibold,
                "Нет данных",
                (115., 31.),
                11.,
                0.,
                PALE,
            );
        }
    }
    b
}
