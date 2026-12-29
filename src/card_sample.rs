//! Settings previews only. No Extras, Layer, time source, player or background sampler.
use super::*;
use crate::{draw, metrics::Memory, music::Track, weather::Forecast};
use tiny_skia::PixmapPaint;

fn stats() -> Snapshot {
    Snapshot {
        cpu_c: Some(54),
        gpu_c: Some(62),
        ram_c: Some(38),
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
        fps: Some(144),
        gpu_clock: Some(2640),
        gpu_hot: Some(73),
        power: [Some(66), Some(152)],
        fans: [Some(1080), Some(920), Some(1140), Some(1160)],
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
        "at":"2026-03-20T20:45:00","temp":6,"condition":"Облачно","night":false,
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
fn player() -> Track {
    let t = Transform::identity();
    let mut art = Pixmap::new(58, 58).unwrap();
    fill(
        &mut art,
        &round(0., 0., 58., 58., 9.),
        &gradient(
            0.,
            0.,
            12.,
            58.,
            &[[26, 12, 71, 255], [138, 45, 165, 255], [252, 117, 166, 255]],
        ),
        t,
    );
    draw::circle(&mut art, 35., 23., 13., [255, 195, 142, 255], t);
    for j in 0..5 {
        fill(
            &mut art,
            &round(21., 21. + j as f32 * 3., 28., 1. + j as f32 * 0.25, 0.),
            &solid([175, 54, 149, 255]),
            t,
        );
    }
    for (n, h) in [17., 8., 25., 11., 16., 6., 10., 15., 20.]
        .into_iter()
        .enumerate()
    {
        let x = 2. + 6. * n as f32;
        fill(
            &mut art,
            &round(x, 46. - h, 6., h, 0.),
            &solid([30, 13, 65, 255]),
            t,
        );
        for j in 0..(h as i32 / 4) {
            fill(
                &mut art,
                &round(x + 1., 48. - h + j as f32 * 4., 2., 1., 0.),
                &solid(ICE),
                t,
            )
        }
    }
    for j in 0..3 {
        fill(
            &mut art,
            &round(
                6. + j as f32 * 6.,
                47. + j as f32 * 3.,
                46. - j as f32 * 12.,
                1.5,
                0.75,
            ),
            &solid([42, 14, 78, 255]),
            t,
        );
    }
    Track {
        title: "Ночной экспресс".into(),
        artist: "Neon Avenue".into(),
        liked: true,
        mask: 127,
        cover: Some(std::rc::Rc::new(art)),
        progress: Some(475),
        art: "34226268204b".repeat(98),
        ..Default::default()
    }
}
fn extra(f: &Fonts, r: Rect, index: usize, stats: &Snapshot) -> Pixmap {
    let mut data = Sample::default();
    let mut state = State::default();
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
        10 => {
            for (title, artist) in [
                ("Лунная орбита", "Solstice FM"),
                ("Рассвет", "Blue Avenue"),
                ("Ночной экспресс", "Neon Avenue"),
            ] {
                state.remember(&Track {
                    title: title.into(),
                    artist: artist.into(),
                    playing: true,
                    ..Default::default()
                });
            }
        }
        11 => data.bin = Some((17, 1342 << 20)),
        12 => {
            data.processes.rows = std::sync::Arc::new(
                [
                    ("Игра", 5640, 384),
                    ("Браузер", 1216, 83),
                    ("Плеер", 230, 25),
                ]
                .map(|(name, mib, cpu)| monitor::Row {
                    name: name.into(),
                    mib,
                    cpu: Some(cpu),
                })
                .into(),
            )
        }
        14 => {
            state.session = game::Summary {
                name: "Skyline Drift".into(),
                seconds: 3952,
                frames: 1340,
                samples: 10,
                peak: [Some(71), Some(68), Some(43)],
                ..Default::default()
            }
        }
        _ => {}
    }
    render(f, r, index, stats, &data, &state)
}
pub(crate) fn card_sample(f: &Fonts, cfg: &Settings, i: usize) -> Pixmap {
    // Keep the 412x154 desktop layout intact and remove only the transparent
    // top/bottom margins. Per-card opacity normally lives on the native window.
    let mut result = Pixmap::new(412, 150).unwrap();
    if i >= 19 {
        return result;
    }
    let r = Rect::new(0, 0, 412, 154);
    let image = stack::decorated(cfg, i, f, |fonts| {
        let s = stats();
        match i {
            0..=2 => {
                let mut b = fonts.card_frame(i, r, s, Some(forecast()), false, Some(forecast().at));
                if i == 1 {
                    fonts.sample_bars(&mut b, &s);
                }
                b
            }
            3 => crate::draw::preview_player(|| fonts.player(r, &player())),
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
    cfg.arrange_cards(area);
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
    fn preview_switches_are_scoped_to_the_selected_card() {
        let fonts = Fonts::load().unwrap();
        let mut cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
        let original = [0, 1, 2, 3].map(|i| card_sample(&fonts, &cfg, i));
        cfg.clock_12h = true;
        let twelve = card_sample(&fonts, &cfg, 0);
        assert_ne!(original[0].data(), twelve.data());
        cfg.short_date = true;
        let compact = card_sample(&fonts, &cfg, 0);
        assert_ne!(compact.data(), twelve.data());
        cfg.relative_days = true;
        cfg.hide_cover = true;
        let weather = card_sample(&fonts, &cfg, 2);
        let music = card_sample(&fonts, &cfg, 3);
        assert_ne!(weather.data(), original[2].data());
        assert_ne!(music.data(), original[3].data());
        assert_eq!(card_sample(&fonts, &cfg, 1).data(), original[1].data());
        assert_eq!(card_sample(&fonts, &cfg, 0).data(), compact.data());
        let styled = fonts.for_card(&cfg, 3);
        let r = Rect::new(0, 0, 412, 154);
        let mut track = player();
        let hidden = styled.player(r, &track);
        track.cover = None;
        track.art.clear();
        assert_eq!(hidden.data(), styled.player(r, &track).data());
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            let mut gallery = Pixmap::new(824, 300).unwrap();
            for (i, p) in [twelve, compact, weather, music].iter().enumerate() {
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
        let mut gallery = Pixmap::new(412 * 4, 150 * 5).unwrap();
        let mut previous = Vec::<Pixmap>::new();
        for i in 0..19 {
            let image = crate::extras::card_sample(&fonts, &cfg, i);
            assert_eq!((image.width(), image.height()), (412, 150));
            assert_ne!(image.pixel(206, 75).unwrap().alpha(), 0);
            assert!(previous.iter().all(|other| other.data() != image.data()));
            cfg.widget_alpha[i] = 40;
            let faint = card_sample(&fonts, &cfg, i);
            assert!(faint.pixel(206, 75).unwrap().alpha() < image.pixel(206, 75).unwrap().alpha());
            cfg.widget_alpha[i] = 100;
            gallery.draw_pixmap(
                i as i32 % 4 * 412,
                i as i32 / 4 * 150,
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
    state.servers[0].poll("squad.example.org:27015");
    state.servers[0].text = "22:51  74/100   ·   Gorodok".into();
    state.servers[1].poll("pz.example.org:16262");
    let start = Instant::now();
    for i in 0..1800 {
        let k = i as f32;
        values.fps = Some((110. + 32. * (k / 40.).sin()) as u32);
        values.power = [Some(64), Some((90. + 84. * (k / 70.).cos()) as u32)];
        state
            .session
            .hour
            .record(start + Duration::from_secs(i * 2), &values);
    }
    state.energy = state.session.hour.clone();
    for (n, (index, page)) in [
        (4, 2),
        (14, 1),
        (14, 2),
        (1, 1),
        (2, 1),
        (3, 1),
        (6, 1),
        (7, 1),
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
