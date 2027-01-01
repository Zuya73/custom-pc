use super::render::{menu_opacity, part};
use super::sync::{same_tip, sync_weather};
use super::*;
#[test]
fn weather_chip_scaled_hit_on_left_monitor() {
    let bar = Rect::new(-1920, 200, 1920, 72);
    let mut layout = Layout::new(bar, 5);
    let p = POINT { x: -1710, y: 230 };
    assert_eq!(layout.hit(p), None);
    layout.show_weather = true;
    assert_eq!(layout.hit(p), Some(Hit::Weather));
    assert_ne!(layout.hit(POINT { x: -1600, y: 230 }), Some(Hit::Weather));
}
#[test]
fn weather_chip_updates_both_monitors_even_if_temperature_matches() {
    let day = serde_json::json!({"low":1,"high":4,"rain":false,"snow":false,"storm":false});
    let mut f: Forecast = serde_json::from_value(serde_json::json!({
        "at":crate::weather::now(),"city":"Казань","slug":"kazan","temp":2,"condition":"Облачно",
        "night":false,"days":[day,day,day]
    }))
    .unwrap();
    let mut chips = [None, None];
    for chip in &mut chips {
        assert!(!sync_weather(chip, false, None, false));
        assert!(sync_weather(chip, true, None, false));
        let empty = chip.as_ref().unwrap();
        assert_eq!(empty.title(), "Погода");
        assert_eq!(empty.url, crate::weather::URL);
        assert!(sync_weather(chip, true, Some(&f), false));
        assert!(!sync_weather(chip, true, Some(&f), true));
    }
    let old_url = f.url();
    let mut next = serde_json::to_value(&f).unwrap();
    next["city"] = "Нижний Новгород".into();
    next["slug"] = "nizhny-novgorod".into();
    f = serde_json::from_value(next).unwrap();
    assert_ne!(old_url, f.url());
    for chip in &mut chips {
        assert!(sync_weather(chip, true, Some(&f), false));
        assert_eq!(chip.as_ref().unwrap().title(), f.city);
        assert_eq!(chip.as_ref().unwrap().url, f.url());
    }
    f.from_cache = true;
    for chip in &mut chips {
        assert!(sync_weather(chip, true, Some(&f), false));
        assert!(chip.as_ref().unwrap().cached);
        assert!(sync_weather(chip, true, None, false));
        assert!(sync_weather(chip, false, None, false));
        assert!(chip.is_none());
    }
}

#[test]
fn progress_updates_do_not_dismiss_tooltips() {
    let old = [dock_apps::test_pin(0)];
    let mut next = old.clone();
    next[0].progress = Some(30);
    next[0].notifications = 2;
    assert!(same_tip(Some(Hit::Dock(2)), &old, &next));
    assert!(same_tip(Some(Hit::Tray(0)), &old, &[]));
    assert!(!same_tip(Some(Hit::Dock(2)), &old, &[]));
    next[0].running = true;
    assert!(!same_tip(Some(Hit::Dock(2)), &old, &next));
    next[0] = dock_apps::test_pin(1);
    assert!(!same_tip(Some(Hit::Dock(2)), &old, &next));
}
#[test]
fn reversing_start_does_not_flash_or_restart_from_zero() {
    for value in [0., 0.17, 0.5, 0.91, 1.] {
        assert_eq!(menu_opacity(value, false, 0.), value);
        assert_eq!(menu_opacity(value, true, 0.), value);
        assert_eq!(menu_opacity(value, false, 1.), 0.);
        assert_eq!(menu_opacity(value, true, 1.), 1.);
        assert!(menu_opacity(value, false, 0.5) <= value);
        assert!(menu_opacity(value, true, 0.5) >= value);
    }
}
#[test]
fn tray_hover_keeps_base_and_replaces_open_state() {
    let fonts = Fonts::load().unwrap();
    let base = art::background(
        1280,
        &fonts,
        Some(&art::WeatherChip::from_forecast(None)),
        false,
    );
    let mut cache = Backdrop {
        base: base.clone(),
        tray: None,
    };
    let paint = |cache: &mut Backdrop, hover: Option<usize>, k: f32, open: bool| {
        cache.compose(1020, &fonts, hover.map(Hit::Tray), k, "РУС", open)
    };
    let idle = paint(&mut cache, None, 1., false);
    let hot = paint(&mut cache, Some(1), 1., false);
    assert_ne!(idle.data(), hot.data());
    let next = paint(&mut cache, Some(2), 0.45, false);
    assert_ne!(next.data(), hot.data());
    assert_eq!(paint(&mut cache, None, 1., false).data(), idle.data());
    assert_ne!(paint(&mut cache, None, 1., true).data(), idle.data());
    assert_eq!(paint(&mut cache, None, 1., false).data(), idle.data());
    assert_eq!(base.data(), cache.base.data());
    for (src, dst) in base
        .data()
        .as_chunks::<5120>()
        .0
        .iter()
        .zip(next.data().as_chunks::<5120>().0)
    {
        assert_eq!(&src[..1020 * 4], &dst[..1020 * 4]);
    }
}
#[test]
#[ignore = "creates only hidden helper windows and reads audio endpoint names"]
fn outputs_without_taskbar() {
    let _ = register(Some(DefWindowProcW));
    let mut dock = Dock::new();
    dock.outputs();
    assert!(dock.flyout.visible() && !dock.enabled);
    assert!(dock.tick_on(null_mut(), None).is_none());
    dock.outputs();
    assert!(dock.flyout.visible() && !visible(dock.bar.hwnd));
    dock.flyout.verify_output_panel();
    dock.hide();
    assert!(!dock.flyout.visible());
}
#[test]
fn custom_dimensions_keep_hit_regions_aligned() {
    for pitch in [38, 44, 58] {
        for height in [40, 48] {
            for margin in [0, 6, 28] {
                let geo = Geometry {
                    pitch,
                    height,
                    margin,
                    ..Geometry::default()
                };
                for width in [800, 1280, 2560] {
                    let b = Rect::new(0, 900, width, 48);
                    let l = Layout::configured(b, 40, geo);
                    assert!(l.dock + 108 + l.count as i32 * pitch <= l.tray);
                    assert_eq!(l.tray + 254 + margin, width);
                    for i in 0..l.count {
                        let x = l.dock + 98 + pitch * i as i32 + pitch / 2;
                        assert_eq!(l.hit(POINT { x, y: 924 }), Some(Hit::Dock(i + 2)));
                    }
                }
            }
        }
    }
}
#[test]
fn shelf_never_overlaps_tray_or_sensors_when_dock_grows() {
    for (width, pitch, margin, temps) in [
        (800, 58, 28, false),
        (960, 58, 28, true),
        (1920, 44, 6, false),
        (1920, 44, 6, true),
    ] {
        let geo = Geometry {
            pitch,
            margin,
            temps,
            ..Geometry::default()
        };
        let bar = Rect::new(-width, 900, width, 48);
        let mut layout = Layout::configured(bar, 40, geo);
        let old = Layout::configured(bar, layout.count - 1, geo);
        let boundary = layout.tray - if temps { 88 } else { 0 };
        let from = layout.fit_dock_x(old.dock);
        assert!(from >= layout.dock);
        for x in layout.dock..=from {
            layout.dock = x;
            let right = layout.tab(false).unwrap() + 34;
            assert!(right + 4 <= boundary);
            assert_eq!(
                layout.hit(POINT {
                    x: bar.x + right - 1,
                    y: 920
                }),
                Some(Hit::Shelf(false))
            );
            assert_eq!(
                layout.hit(POINT {
                    x: bar.x + layout.tray,
                    y: 920
                }),
                Some(Hit::Tray(0))
            );
        }
    }
}
#[test]
fn menu_alignment_and_sensor_clearance() {
    for width in [800, 960, 1280, 2560] {
        for side in 0..=2 {
            for scale in [80, 100, 120] {
                let work = Rect::new(-width, -500, width, 1000);
                let bar = Rect::new(-width, 500, width, 48);
                let l = Layout::configured(
                    bar,
                    80,
                    Geometry {
                        side,
                        scale,
                        temps: true,
                        ..Geometry::default()
                    },
                );
                let m = l.menu_in(work, 10);
                assert!(
                    m.x >= work.x
                        && m.y >= work.y
                        && m.right() <= work.right()
                        && m.bottom() == bar.y - 10
                );
                match side {
                    1 => assert_eq!(m.x, work.x + 10),
                    2 => assert_eq!(m.right(), work.right() - 10),
                    _ => assert!(((m.x - work.x) - (work.right() - m.right())).abs() <= 1),
                }
                let end = l.dock + 108 + l.count as i32 * l.geo.pitch;
                assert!(end <= l.tray - if l.geo.thermal(width) { 88 } else { 0 });
            }
        }
    }
}
#[test]
fn physical_targets_at_each_windows_scale() {
    for width in [1920, 2560, 3840] {
        for height in [48, 60, 72, 84, 96] {
            let b = Rect::new(0, width * 9 / 16 - height, width, height);
            assert!(Layout::supported(b));
            let l = Layout::new(b, 100);
            let hit = |x: i32| {
                l.hit(POINT {
                    x: l.px(x),
                    y: b.y + l.px(24),
                })
            };
            for i in 0..l.count + 2 {
                assert_eq!(hit(l.dock + 32 + i as i32 * 44), Some(Hit::Dock(i)));
            }
            for (i, x) in [20, 55, 90, 125, 214, 160].into_iter().enumerate() {
                assert_eq!(hit(l.tray + x), Some(Hit::Tray(i)));
            }
            let m = l.menu();
            assert!(m.y >= 0 && m.bottom() < b.y && m.x >= 0 && m.right() <= width);
            if height == 48 {
                assert_eq!(m, Rect::new((width - W) / 2, b.y - H - 10, W, H));
            }
            if height == 60 && width == 1920 {
                assert_eq!((m.w, m.h), (880, 860));
            }
            assert_eq!(
                menu_point(
                    m,
                    POINT {
                        x: m.right(),
                        y: m.bottom()
                    }
                ),
                (W, H)
            );
            assert_eq!(
                menu_point(
                    m,
                    POINT {
                        x: m.x - 1,
                        y: m.y - 1
                    }
                ),
                (-1, -1)
            );
            for (x, y) in [(82, 157), (622, 157), (650, 646), (505, 483)] {
                let p = POINT {
                    x: m.x + (x * m.w + W - 1) / W,
                    y: m.y + (y * m.h + H - 1) / H,
                };
                assert_eq!(menu_point(m, p), (x, y));
            }
        }
    }
    assert!(!Layout::supported(Rect::new(0, 900, 1920, 54)));
}
#[test]
fn dpi_resampling_preserves_opaque_taskbar() {
    for height in [48, 60, 72, 84, 96] {
        let b = Rect::new(0, 1080 - height, 1919, height);
        let mut opaque = Pixmap::new(Layout::width(b) as u32, 48).unwrap();
        opaque.fill(tiny_skia::Color::BLACK);
        let ptr = opaque.data().as_ptr();
        let fit = fit_image(opaque, b);
        assert_eq!(fit.width(), b.w as u32);
        assert_eq!(fit.height(), b.h as u32);
        if height == 48 {
            assert_eq!(fit.data().as_ptr(), ptr);
        }
        assert!(
            fit.data().as_chunks::<4>().0.iter().all(|px| px[3] == 255),
            "height {height}"
        );
    }
}
#[test]
fn hit_targets_and_limits() {
    for w in [800, 920, 1366, 1920, 2560, 3840] {
        let l = Layout::new(Rect::new(0, 900, w, 48), 200);
        assert!(l.dock + 108 + l.count as i32 * 44 <= l.tray);
        assert_eq!(
            l.hit(POINT {
                x: l.dock + 32,
                y: 920
            }),
            Some(Hit::Dock(0))
        );
        assert_eq!(
            l.hit(POINT {
                x: l.dock + 76,
                y: 920
            }),
            Some(Hit::Dock(1))
        );
        for (i, x) in [20, 55, 90, 125, 214, 160].into_iter().enumerate() {
            assert_eq!(
                l.hit(POINT {
                    x: l.tray + x,
                    y: 920
                }),
                Some(Hit::Tray(i))
            )
        }
        assert_eq!(l.hit(POINT { x: 100, y: 899 }), None);
    }
}
#[test]
#[ignore = "uses the local Windows Start index and pinned shortcuts"]
fn render_local_panel() {
    let fonts = Fonts::load().unwrap();
    let mut apps = Apps::new();
    let mut launcher = Launcher::new();
    launcher.show(false);
    for _ in 0..20 {
        apps.request(38);
        apps.receive(38);
        launcher.tick();
        std::thread::sleep(Duration::from_millis(100));
    }
    let list = apps.list();
    println!(
        "app count {} with icons {}",
        list.len(),
        list.iter().filter(|a| a.icon.is_some()).count()
    );
    assert!(!list.is_empty());
    let l = Layout::new(Rect::new(0, 1392, 2560, 48), list.len());
    let mut bg = art::background(
        2560,
        &fonts,
        Some(&art::WeatherChip {
            city: "Казань".into(),
            condition: "Облачно".into(),
            temp: Some(-7),
            ..art::WeatherChip::from_forecast(None)
        }),
        false,
    );
    part(
        &mut bg,
        &art::dock(&fonts, list, &mut art::Motion::new(), true),
        l.dock,
    );
    part(
        &mut bg,
        &art::tray(&fonts, None, 1., &language(), false),
        l.tray,
    );
    assert!(bg.data().as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    let start = launcher.draw(&fonts, list, None);
    for c in "chrome".chars() {
        launcher.character(c)
    }
    assert!(launcher.tick());
    let search = launcher.draw(&fonts, list, None);
    assert_ne!(start.data(), search.data());
    assert!(launcher.key(27));
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        let dir = std::path::PathBuf::from(dir);
        bg.save_png(dir.join("bar.png")).unwrap();
        start.save_png(dir.join("launcher.png")).unwrap();
        search.save_png(dir.join("search.png")).unwrap();
    }
}

#[test]
#[ignore = "requires interactive primary monitor with stock taskbar"]
fn live_dock() {
    if std::env::var_os("NEON_LIVE_DOCK").is_none() {
        return;
    }
    let _ = register(Some(DefWindowProcW));
    let fonts = Fonts::load().unwrap();
    let mut d = Dock::new();
    let span = d.tick(None).unwrap();
    d.animate(&fonts);
    let l = d.layout;
    assert_eq!(span.w, l.bar.w);
    assert_eq!(
        l.hit(POINT {
            x: 75,
            y: l.bar.y + 22
        }),
        None
    );
    let point = |x| POINT {
        x: l.px(x),
        y: l.bar.y + l.px(22),
    };
    assert!(visible(d.bar.hwnd));
    d.click(d.bar.hwnd, point(l.dock + 32), &fonts);
    assert!(d.open && visible(d.menu.hwnd));
    d.character(d.menu.hwnd, 'a');
    d.key(d.menu.hwnd, 27, None);
    std::thread::sleep(Duration::from_millis(300));
    d.animate(&fonts);
    assert!(!d.open && !visible(d.menu.hwnd));
    let mut guard = crate::tray_guard::Guard::default();
    guard.sync(d.handle());

    let mut misses = 0;
    let mut samples = 0;
    for open in [true, false, true, false, true, false] {
        d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
        let start = Instant::now();
        let mut frame = Instant::now();
        let mut poll = frame;
        let overflow = || visible(find("TopLevelWindowForOverflowXamlIsland"));
        while start.elapsed() < Duration::from_secs(2) {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if poll.elapsed() >= Duration::from_millis(40) {
                d.tick(None);
                poll = Instant::now();
            }
            if frame.elapsed() >= Duration::from_millis(10) {
                d.animate(&fonts);
                frame = Instant::now();
            }
            samples += 1;
            if [l.tray + 26, l.dock + 32, l.logical_width - 35]
                .iter()
                .any(|&x| unsafe { WindowFromPoint(point(x)) } != d.bar.hwnd)
            {
                misses += 1;
                let who = unsafe { WindowFromPoint(point(l.tray + 26)) };
                println!(
                    "overlap at {}ms tray target shell={} dock={} popup={}",
                    start.elapsed().as_millis(),
                    who == find("Shell_TrayWnd"),
                    who == d.bar.hwnd,
                    overflow()
                );
            }
            assert!(!overflow(), "Explorer popup appeared");
            if start.elapsed() >= Duration::from_millis(450) && d.overflow.visible() == open {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(d.overflow.visible(), open);
        assert_eq!(d.overflow.on_screen(), open);
        if open {
            assert!(
                d.overflow.has_entries(),
                "visible tray must contain live items"
            );
        }
    }
    for _ in 0..20 {
        d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
        d.animate(&fonts);
        assert!(!visible(find("TopLevelWindowForOverflowXamlIsland")));
    }
    assert!(!d.overflow.visible() && !d.overflow.on_screen());
    // Switch between real taskbars and exercise outside clicks and Escape.
    let mut other = Others::default();
    other.sync(true, true, None);
    let mut tested = 0;
    for d2 in &other.bars {
        println!(
            "secondary host {:?} bounds {:?} visible {} enabled {}",
            d2.host,
            bounds(d2.host),
            visible(d2.host),
            d2.enabled
        );
    }
    if !other.has_active() {
        println!("No active secondary Windows taskbar, testing off-screen at 150% DPI");
        let mut test = Dock::for_monitor(true);
        test.enabled = true;
        test.layout = Layout::new(Rect::new(-12000, -12000, 1920, 72), 0);
        other.bars.push(test);
    }
    for secondary in other.bars.iter_mut().filter(|v| v.enabled) {
        secondary.animate(&fonts);
        let l2 = secondary.layout;
        let arrow = POINT {
            x: l2.bar.x + l2.px(l2.tray + 20),
            y: l2.bar.y + l2.px(24),
        };
        assert_eq!(l2.hit(arrow), Some(Hit::Tray(0)));
        d.click(d.bar.hwnd, point(l.tray + 26), &fonts);
        d.animate(&fonts);
        assert!(d.overflow.visible());
        d.tray_press(secondary.handle(), arrow, false);
        secondary.tray_press(secondary.handle(), arrow, false);
        secondary.click(secondary.handle(), arrow, &fonts);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(330) {
            secondary.animate(&fonts);
            assert!(!visible(find("TopLevelWindowForOverflowXamlIsland")));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!d.overflow.on_screen() && !d.overflow.visible());
        assert!(secondary.overflow.on_screen());
        secondary.overflow.key(27);
        assert!(!secondary.overflow.on_screen());
        tested += 1;
    }
    println!("secondary docks checked: {tested}");
    println!("overlap samples: {misses}/{samples}");
    assert_eq!(misses, 0);
    d.hide();
    assert!(!visible(d.bar.hwnd));
}

#[test]
fn secondary_above_left() {
    let b = Rect::new(-1920, -48, 1920, 48);
    let l = Layout::new(b, 5);
    assert_eq!(
        l.hit(POINT {
            x: b.x + l.dock + 30,
            y: -24
        }),
        Some(Hit::Dock(0))
    );
    assert_eq!(l.hit(POINT { x: 20, y: -24 }), None);
}
