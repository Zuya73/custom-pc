use super::*;

#[test]
#[ignore = "renders live CPU readings with local Windows fonts and a sensor provider"]
fn live_cpu_temperature_cards() {
    let mut fonts = Fonts::load().unwrap();
    let mut metrics = crate::metrics::Metrics::new();
    let mut stats = metrics.sample();
    for _ in 0..15 {
        if stats.cpu_c.is_some() && stats.ghz.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        stats = metrics.sample();
    }
    println!(
        "{:?} {:?} °C, {:?} GHz",
        stats.cpu_source, stats.cpu_c, stats.ghz
    );
    assert!(stats.cpu_c.is_some() && stats.ghz.is_some());
    for gauge in [false, true] {
        fonts.options.gauge = gauge;
        let render = |s| fonts.card(1, BoxPx::new(0, 0, 412, 154), s, None, false);
        let card = render(stats);
        for variant in [
            crate::metrics::Snapshot {
                cpu_c: None,
                cpu_source: None,
                ..stats
            },
            crate::metrics::Snapshot { ghz: None, ..stats },
        ] {
            assert_ne!(card.data(), render(variant).data());
        }
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            let file = if gauge {
                "cpu-dials.png"
            } else {
                "cpu-bars.png"
            };
            card.save_png(std::path::Path::new(&dir).join(file))
                .unwrap();
        }
    }
}

#[test]
fn clock_noon_midnight_and_relative_dates() {
    let at = chrono::NaiveDate::from_ymd_opt(2026, 3, 20)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    let options = CardOptions {
        clock_12h: true,
        relative_days: true,
        ..Default::default()
    };
    assert_eq!(options.clock_hour(at), (12, Some("AM")));
    assert_eq!(
        options.clock_hour(at + Duration::hours(12)),
        (12, Some("PM"))
    );
    assert_eq!(
        options.clock_hour(at + Duration::hours(23)),
        (11, Some("PM"))
    );
    assert_eq!(CardOptions::default().clock_hour(at), (0, None));
    assert_eq!(options.relative_day(0), Some("Сегодня"));
    assert_eq!(options.relative_day(1), Some("Завтра"));
    assert_eq!(options.relative_day(2), None);
}
#[test]
fn weather_detail_titles_stay_in_the_header() {
    let fonts = Fonts::load().unwrap();
    let day = serde_json::json!({"low":-31,"high":-20,"snow":true,"rain":false,"storm":false});
    let mut forecast: Forecast = serde_json::from_value(serde_json::json!({
        "at":"2026-03-20T14:00:00","city":"Омск","condition":"Снег","temp":-21,"night":false,
        "days":[day,day,day]
    }))
    .unwrap();
    forecast.details.periods[0] = vec![
        crate::weather::Period {
            temp: -17,
            feels: Some(-21),
            condition: "Продолжительный снег с сильным ветром".into()
        };
        4
    ];
    forecast.details.daylight = Some(("06:35".into(), "19:34".into()));
    let mut long = forecast.clone();
    long.city = "Петропавловск-Камчатский Северо-Восточный".into();
    let mut gallery = Pixmap::new(824, 462).unwrap();
    for (row, page) in [2, 5, 7].into_iter().enumerate() {
        for offline in [false, true] {
            let render = |w: &Forecast| {
                let mut b = card_background(BoxPx::new(0, 0, 412, 154));
                fonts.extra_card(
                    &mut b,
                    2,
                    page,
                    crate::metrics::Snapshot::default(),
                    Some(w),
                    offline,
                );
                b
            };
            let a = render(&forecast);
            let b = render(&long);
            assert!(a != b);
            let first_row = 412 * 44 * 4;
            assert_eq!(&a.data()[first_row..], &b.data()[first_row..]);
            gallery.draw_pixmap(
                412 * i32::from(offline),
                154 * row as i32,
                b.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        gallery
            .save_png(std::path::PathBuf::from(dir).join("weather-details.png"))
            .unwrap();
    }
}
#[test]
fn card_pages_wrap() {
    for (i, count) in [3, 5, 2].into_iter().enumerate() {
        for n in 0..count {
            assert_eq!(card_page(i), n);
            cycle_card(i);
        }
        assert_eq!(card_page(i), 0);
    }
}

#[test]
#[ignore = "uses Windows fonts and a live Yandex forecast"]
fn live_widget_pages() {
    if std::env::var_os("NEON_WIDGET_CHECK").is_none() {
        return;
    }
    let forecast = crate::weather::fetch().expect("Yandex forecast unavailable");
    assert_eq!(
        forecast.at.date(),
        crate::weather::local_now(&forecast).date()
    );
    assert!(forecast.details.periods.iter().all(|day| day.len() == 4));
    assert!(forecast.details.feels.is_some());
    assert_eq!(forecast.details.extended.iter().flatten().count(), 4);
    assert!((6..=24).contains(&forecast.details.hours.len()));
    assert_eq!(
        forecast.details.hourly_conditions.len(),
        forecast.details.hours.len()
    );
    check_widget_pages(forecast, false);
}
#[test]
#[ignore = "renders weather from the local cache when offline"]
fn cached_widget_pages() {
    if std::env::var_os("NEON_CHECK_CACHE").is_none() {
        return;
    }
    check_widget_pages(
        crate::weather::cached().expect("No current local cache"),
        true,
    );
}
#[cfg(test)]
fn check_widget_pages(forecast: Forecast, offline: bool) {
    let fonts = Fonts::load().unwrap();
    let mut stats = crate::metrics::Metrics::new().sample();
    stats.history[29] = stats.loads().map(|n| n.map(|v| v as u8));
    let r = BoxPx::new(0, 0, 412, 154);
    let render = |i| {
        let card = fonts.card(i, r, stats, Some(&forecast), offline);
        if offline && i == 2 {
            let online = fonts.card(i, r, stats, Some(&forecast), false);
            assert_ne!(
                card.data(),
                online.data(),
                "no cache marker on page {}",
                card_page(2)
            );
            if card_page(2) > 0 {
                let offset = 44 * 412 * 4;
                assert_eq!(
                    &card.data()[offset..],
                    &online.data()[offset..],
                    "offline changed forecast rows"
                );
            }
        }
        card
    };
    let _overview = render(2);
    for page in [1, 6, 5, 0] {
        weather_click(100, 30, Some(&forecast));
        assert_eq!(card_page(2), page);
        let _card = render(2);
    }
    for (j, x) in [84, 206, 328].into_iter().enumerate() {
        weather_click(x, 95, Some(&forecast));
        if !offline {
            assert_eq!(card_page(2), j + 2);
        }
        let _card = render(2);
        weather_click(x, 95, Some(&forecast));
        assert_eq!(card_page(2), 0);
    }
    let mut image = Pixmap::new(824, 462).unwrap();
    for (n, i) in [0, 1, 1, 1, 2, 2].into_iter().enumerate() {
        cycle_card(i);
        let card = render(i);
        image.draw_pixmap(
            (n % 2) as i32 * 412,
            (n / 2) as i32 * 154,
            card.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        image
            .save_png(std::path::PathBuf::from(dir).join("widgets-preview.png"))
            .unwrap();
    }
}
