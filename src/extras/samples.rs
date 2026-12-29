//! Settings previews only. No Extras, Layer, time source or background sampler.
use super::*;
#[cfg(test)]
use crate::draw;
use crate::{metrics::Memory, weather::Forecast};
use tiny_skia::PixmapPaint;

fn stats() -> Snapshot {
    Snapshot {
        gpu_c: Some(62),
        usage: [Some(23), Some(68), Some(44)],
        ghz: Some(4.65),
        vram: Some(Memory {
            used: 6 << 30,
            total: 12 << 30,
        }),
        ram: Some(Memory {
            used: 14 << 30,
            total: 32 << 30,
        }),
        gpu_clock: Some(2640),
        gpu_fans: [Some(1040), Some(1040)],
        power: [None, Some(152)],
        clocks: [None, Some(10500)],
        network: Some((13414., 3140.)),
        traffic: std::array::from_fn(|i| {
            let x = i as f32;
            Some([
                9100. + 3240. * (x * 0.51).sin() + 1480. * (x * 1.83).cos(),
                2870. + 1360. * (x * 0.36).cos() + 490. * (x * 1.73).sin(),
            ])
        }),
        volumes: [
            Some(('C', 248, 512)),
            Some(('D', 632, 1024)),
            Some(('E', 91, 256)),
            Some(('F', 1550, 2048)),
        ],
        ..Default::default()
    }
}
fn forecast() -> &'static Forecast {
    static EXAMPLE: std::sync::OnceLock<Forecast> = std::sync::OnceLock::new();
    EXAMPLE.get_or_init(|| {
        serde_json::from_str(
            r#"{
        "city":"Ваш город","at":"2026-03-20T20:45:00","temp":6,"condition":"Облачно","night":false,
        "days":[
          {"low":1,"high":7,"snow":false,"rain":false,"storm":false},
          {"low":2,"high":8,"snow":false,"rain":true,"storm":false},
          {"low":4,"high":11,"snow":false,"rain":false,"storm":false}
        ]
    }"#,
        )
        .expect("fixed forecast fixture")
    })
}
fn extra(f: &Fonts, r: Rect, index: usize, stats: &Snapshot) -> Pixmap {
    let mut data = Sample::default();
    let state = State::default();
    match index {
        0 => data.ping.record(Some((1, Some(12)))),
        2 => {
            data.batteries = ["Наушники  ·  82 %", "Клавиатура  ·  64 %", "Мышь  ·  32 %"]
                .map(String::from)
                .into()
        }
        3 => {
            data.downloads = Some(
                [
                    ("Город ночью.png", "8 МБ"),
                    ("Проект.zip", "128 МБ"),
                    ("Расписание.pdf", "420 КБ"),
                ]
                .map(|(n, s)| (n.to_owned(), s.to_owned()))
                .into(),
            )
        }
        5 => {
            data.notes = ["Собрать плейлист", "Зарядить наушники", "Вечерняя прогулка"]
                .map(String::from)
                .into()
        }
        6 => {
            data.games = [
                ("Midnight Circuit", 1310),
                ("Skyline Drift", 825),
                ("Aurora Atlas", 315),
            ]
            .map(|(name, v)| sources::Game {
                id: 0,
                name: name.into(),
                minutes: Some(v),
                last: 0,
            })
            .into()
        }
        7 => data.discord = [Some(true), Some(false)],
        11 => data.bin = Some((17, 1342 << 20)),
        12 => {
            data.processes.rows = std::sync::Arc::new(
                [
                    ("Игра", 5640, 384),
                    ("Браузер", 1216, 83),
                    ("Терминал", 230, 25),
                ]
                .map(|(name, mib, cpu)| monitor::Row {
                    name: name.into(),
                    mib,
                    cpu: Some(cpu),
                })
                .into(),
            )
        }
        _ => {}
    }
    render(f, r, index, stats, &data, &state)
}
pub(crate) fn card_sample(f: &Fonts, cfg: &Settings, i: usize) -> Pixmap {
    // Keep the 412x154 desktop layout intact and remove only the transparent
    // top/bottom margins. Per-card opacity normally lives on the native window.
    let mut result = Pixmap::new(412, 150).unwrap();
    if i == 3 || !crate::config::CARD_IDS.contains(&i) {
        return result;
    }
    let r = Rect::new(0, 0, 412, 154);
    let image = stack::decorated(cfg, i, f, |fonts| {
        let s = stats();
        match i {
            0..=2 => {
                let mut sample;
                let data = if i == 2
                    && !cfg.weather_city.is_empty()
                    && !cfg.weather_city.starts_with("https://")
                {
                    sample = forecast().clone();
                    sample.city.clone_from(&cfg.weather_city);
                    &sample
                } else {
                    forecast()
                };
                let mut b = fonts.card_frame(i, r, s, Some(data), false, Some(data.at));
                if i == 1 {
                    fonts.sample_bars(&mut b, &s);
                }
                b
            }
            _ => extra(fonts, r, i - 4, &s),
        }
    });
    let paint = PixmapPaint {
        opacity: f32::from(cfg.widget_alpha[i].clamp(40, 100)) / 100.,
        ..Default::default()
    };
    result.draw_pixmap(0, -2, image.as_ref(), &paint, Transform::identity(), None);
    result
}

#[test]
#[ignore = "render synthetic telemetry and joined column in memory"]
fn rx7_and_history_preview() {
    let fonts = Fonts::load().unwrap();
    let area = Rect::new(0, 0, 1920, 1080);
    let r = Rect::new(0, 0, 412, 154);
    let mut cfg = Settings::new(area);
    let mut gallery = Pixmap::new(824, 462).unwrap();
    let mut put = |pic: &Pixmap, col: i32, row: i32| {
        gallery.draw_pixmap(
            col * 412,
            row * 154,
            pic.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        )
    };
    let base = card_sample(&fonts, &cfg, 1);
    put(&base, 1, 0);
    cfg.gauge = true;
    let rx = card_sample(&fonts, &cfg, 1);
    assert_ne!(base.data(), rx.data());
    put(&rx, 1, 1);
    cfg.metric_order = 3;
    assert_ne!(card_sample(&fonts, &cfg, 1).data(), rx.data());
    let mut s = stats();
    s.history = std::array::from_fn(|i| {
        std::array::from_fn(|j| Some((50. + 37. * (i as f32 * 0.52 + j as f32 * 1.6).sin()) as u8))
    });
    draw::cycle_card(1);
    put(&fonts.for_card(&cfg, 1).card(1, r, s, None, false), 1, 2);
    for _ in 0..4 {
        draw::cycle_card(1)
    }
    cfg.column[..3].fill(true);
    cfg.arrange_cards(area, crate::layer::work_for);
    for i in 0..3 {
        let img = stack::decorated(&cfg, i, &fonts, |f| {
            let mut image = f.card_frame(i, r, s, Some(forecast()), false, Some(forecast().at));
            if i == 1 {
                f.sample_bars(&mut image, &s)
            }
            image
        });
        if i > 0 {
            assert!(img.pixel(206, 0).unwrap().alpha() > 180);
        }
        if i < 2 {
            assert!(img.pixel(206, 153).unwrap().alpha() > 180);
        }
        put(&img, 0, i as i32);
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        gallery
            .save_png(std::path::PathBuf::from(dir).join("rx7-preview.png"))
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn city_headers_keep_forecast_and_temperature_clear() {
        let fonts = Fonts::load().unwrap();
        let mut city = forecast().clone();
        city.temp = -43;
        city.city = "Щёлково".into();
        let mut long = city.clone();
        long.city = "Петропавловск-Камчатский Северо-Восточный".into();
        let mut gallery = Pixmap::new(824, 462).unwrap();
        let mut show = |pic: &Pixmap, col: i32, row: i32| {
            gallery.draw_pixmap(
                col * 412,
                row * 154,
                pic.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        };
        for w in [268, 412, 618] {
            let h = (154 * w + 206) / 412;
            let rect = Rect::new(0, 0, w, h);
            let render = |data: Option<&Forecast>, offline: bool| {
                fonts.card_frame(2, rect, stats(), data, offline, Some(city.at))
            };
            for offline in [false, true] {
                let a = render(Some(&city), offline);
                let b = render(Some(&long), offline);
                assert!(a != b);
                for (y, (left, right)) in a
                    .data()
                    .chunks_exact(w as usize * 4)
                    .zip(b.data().chunks_exact(w as usize * 4))
                    .enumerate()
                {
                    let start = if y >= 60 * w as usize / 412 {
                        0
                    } else {
                        296 * w as usize / 412 * 4
                    };
                    assert_eq!(&left[start..], &right[start..]);
                }
                if w == 412 {
                    show(&a, 0, i32::from(offline));
                    show(&b, 1, i32::from(offline));
                    show(&render(None, offline), i32::from(offline), 2);
                }
            }
            let mut other_day = city.clone();
            other_day.at += chrono::Duration::days(1);
            assert!(render(Some(&other_day), false) != render(Some(&city), false));
            assert!(render(None, true) != render(None, false));
        }
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            gallery
                .save_png(std::path::PathBuf::from(dir).join("weather-cities.png"))
                .unwrap();
        }
    }
    #[test]
    fn preview_switches_are_scoped_to_the_selected_card() {
        let fonts = Fonts::load().unwrap();
        let mut cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
        let original = [0, 1, 2].map(|i| card_sample(&fonts, &cfg, i));
        cfg.clock_12h = true;
        let twelve = card_sample(&fonts, &cfg, 0);
        assert_ne!(original[0].data(), twelve.data());
        cfg.short_date = true;
        let compact = card_sample(&fonts, &cfg, 0);
        assert_ne!(compact.data(), twelve.data());
        cfg.relative_days = true;
        let weather = card_sample(&fonts, &cfg, 2);
        assert_ne!(weather.data(), original[2].data());
        assert_eq!(card_sample(&fonts, &cfg, 1).data(), original[1].data());
        assert_eq!(card_sample(&fonts, &cfg, 0).data(), compact.data());
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            let mut gallery = Pixmap::new(824, 300).unwrap();
            for (i, p) in [twelve, compact, original[2].clone(), weather]
                .iter()
                .enumerate()
            {
                gallery.draw_pixmap(
                    (i % 2) as i32 * 412,
                    (i / 2) as i32 * 150,
                    p.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
            gallery
                .save_png(std::path::PathBuf::from(dir).join("card-options.png"))
                .unwrap();
        }
    }
    #[test]
    fn all_sample_cards_are_distinct_and_respect_opacity() {
        let fonts = Fonts::load().unwrap();
        let mut cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
        let mut gallery = Pixmap::new(412 * 3, 150 * 5).unwrap();
        let mut previous = Vec::<Pixmap>::new();
        for id in [3, 12, 14, 18] {
            assert!(card_sample(&fonts, &cfg, id).data().iter().all(|v| *v == 0));
        }
        for (slot, i) in crate::config::CARD_IDS.into_iter().enumerate() {
            let image = crate::extras::card_sample(&fonts, &cfg, i);
            assert_eq!((image.width(), image.height()), (412, 150));
            assert_ne!(image.pixel(206, 75).unwrap().alpha(), 0);
            assert!(previous.iter().all(|other| other.data() != image.data()));
            cfg.widget_alpha[i] = 40;
            let faint = card_sample(&fonts, &cfg, i);
            assert!(faint.pixel(206, 75).unwrap().alpha() < image.pixel(206, 75).unwrap().alpha());
            cfg.widget_alpha[i] = 100;
            gallery.draw_pixmap(
                slot as i32 % 3 * 412,
                slot as i32 / 3 * 150,
                image.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            previous.push(image);
        }
        // A live clock can be on a private agenda page. Samples must always
        // show the fixed clock, overview and weather, regardless of the live page.
        for (i, pages) in [3, 5, 2].into_iter().enumerate() {
            for _ in 0..pages {
                draw::cycle_card(i);
                assert_eq!(card_sample(&fonts, &cfg, i).data(), previous[i].data());
            }
        }
        cfg.widget_glow[1] = 100;
        assert_ne!(card_sample(&fonts, &cfg, 1).data(), previous[1].data());
        cfg.widget_font[0] = 1;
        assert_ne!(card_sample(&fonts, &cfg, 0).data(), previous[0].data());
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            gallery
                .save_png(std::path::PathBuf::from(dir).join("card-samples.png"))
                .unwrap();
        }
    }
}

#[test]
#[ignore = "render synthetic telemetry with Windows fonts"]
#[allow(clippy::field_reassign_with_default)]
fn clock_and_sensor_views() {
    let f = Fonts::load().unwrap();
    let mut cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
    let r = Rect::new(0, 0, 412, 154);
    let mut gallery = Pixmap::new(1236, 616).unwrap();
    let mut put = |pic: &Pixmap, n: i32| {
        gallery.draw_pixmap(
            412 * (n % 3),
            154 * (n / 3),
            pic.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    };
    let mut seen = Vec::new();
    for i in 0..5 {
        cfg.clock_style = i;
        let base = card_sample(&f, &cfg, 0);
        cfg.clock_12h = true;
        let am = card_sample(&f, &cfg, 0);
        assert_ne!(base.data(), am.data());
        assert!(!seen.contains(&base.data().to_vec()));
        seen.push(base.data().to_vec());
        put(&am, i as i32);
        cfg.clock_12h = false;
    }
    let mut s = stats();
    s.frames =
        std::array::from_fn(|i| (i != 7).then_some((120. + 23. * (i as f32 * 0.7).sin()) as u16));
    s.silicon = [Some(55), Some(46), Some(42), Some(49)];
    s.volts = [Some(1.122), Some(1.25), Some(0.95), Some(12.04)];
    s.gpu_fans = [Some(1200), Some(1180)];
    s.clocks = [Some(3200), Some(10500)];
    let mut data = Sample::default();
    for i in 0..30 {
        data.ping.record(Some((1, (i != 12).then_some(3 + i % 7))))
    }
    let mut state = State::default();
    state.pages[4] = 1;
    state.latency = true;
    state.sensors = 1;
    for (n, i) in [0, 4, 13].into_iter().enumerate() {
        put(&render(&f, r, i, &s, &data, &state), 6 + n as i32);
    }
    state.sensors = 2;
    put(&render(&f, r, 13, &s, &data, &state), 9);
    draw::clock_click(42, 25);
    put(&f.card(0, r, s, None, false), 5);
    draw::clock_click(80, 131);
    draw::cycle_card(0);
    let mut w = forecast().clone();
    w.at = w.at.date().and_hms_opt(14, 0, 0).unwrap();
    w.details.wind = Some("4,5".into());
    w.details.direction = Some("ЮЗ".into());
    w.details.daylight = Some(("06:35".into(), "19:34".into()));
    w.details.hours = (0..12)
        .map(|h| (14 + h % 10, h as i32 - 5, Some(5 * h)))
        .collect();
    draw::weather_click(80, 30, Some(&w));
    let first = f.card(2, r, s, Some(&w), false);
    draw::weather_click(210, 86, Some(&w));
    let next = f.card(2, r, s, Some(&w), false);
    assert_ne!(first.data(), next.data());
    put(&first, 10);
    draw::weather_click(300, 25, Some(&w));
    put(&f.card(2, r, s, Some(&w), true), 11);
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        gallery
            .save_png(std::path::PathBuf::from(dir).join("widgets14.png"))
            .unwrap()
    }
}

#[test]
#[ignore = "render simulated widget pages to memory"]
fn activity_pages() {
    let f = Fonts::load().unwrap();
    let mut gallery = Pixmap::new(1236, 462).unwrap();
    let mut state = State::default();
    let data = Sample {
        downloads: Some(vec![]),
        folder: pages::Folder {
            files: 92,
            partial: 3,
            bytes: 1024 * 1024 * 3470,
            pending: 563232,
        },
        batteries: vec!["Мышь  ·  15 %".into(), "Клавиатура  ·  86 %".into()],
        games: ["Даунтаун", "Зимний перевал", "Северное побережье"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| sources::Game {
                id: i as u32,
                name: name.into(),
                minutes: Some(4000 * i as u32 + 211),
                last: 0,
            })
            .collect(),
        ..Default::default()
    };
    let mut values = stats();
    values.drives = [Some(32), Some(41), Some(53), Some(49)];
    values.drive_secondary = [None, Some(62), Some(57), Some(65)];
    values.disk_activity = [Some(18), Some(77), Some(5), Some(100)];
    values.battery = Some(75);
    values.silicon = [None, None, None, Some(54)];
    values.gpu_fans = [Some(1130), Some(1070)];
    state.servers[0].poll("squad.example.org:27015");
    state.servers[0].text = "22:51  74/100   ·   Gorodok".into();
    state.servers[1].poll("pz.example.org:16262");
    let start = Instant::now();
    for i in 0..1800 {
        let k = i as f32;
        values.power = [None, Some((90. + 84. * (k / 70.).cos()) as u32)];
        state
            .energy
            .record(start + Duration::from_secs(i * 2), &values);
    }
    for (n, (index, page)) in [
        (4, 2),
        (1, 1),
        (2, 1),
        (3, 1),
        (6, 1),
        (7, 1),
        (13, 1),
        (13, 2),
        (13, 3),
    ]
    .into_iter()
    .enumerate()
    {
        state.pages[index] = page;
        if index == 13 {
            state.sensors = page;
        }
        for scale in [65, 100, 150] {
            let r = Rect::new(0, 0, 412 * scale / 100, 154 * scale / 100);
            let pic = render(&f, r, index, &values, &data, &state);
            let first = render(&f, r, index, &values, &data, &State::default());
            assert_ne!(pic.data(), first.data());
            if scale == 100 {
                gallery.draw_pixmap(
                    412 * (n as i32 % 3),
                    154 * (n as i32 / 3),
                    pic.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        gallery
            .save_png(std::path::PathBuf::from(dir).join("widgets15.png"))
            .unwrap();
    }
}
