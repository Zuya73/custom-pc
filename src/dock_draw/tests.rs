use super::*;
#[test]
fn launch_emphasis_stays_on_the_clicked_slot() {
    let mut m = Motion::new();
    m.pulse = Some((
        3,
        std::time::Instant::now() - std::time::Duration::from_millis(110),
    ));
    assert!(m.bounce(3) > 0.5);
    assert_eq!(m.bounce(2), 0.);
    m.set_effects(false);
    assert!(!m.advance(None, 3, false));
    assert_eq!(m.bounce(3), 0.);
}
#[test]
fn active_mark_fades_and_color_comes_from_icon() {
    let mut m = Motion::new();
    m.last -= std::time::Duration::from_millis(12);
    assert!(m.activity(&[], true, true));
    assert!(m.opacity > 0. && m.opacity < 1.);
    assert_eq!(m.cursor, Some(32.));
    assert!(!m.activity(&[], false, false));
    assert!(m.cursor.is_none());
    let mut p = Pixmap::new(32, 32).unwrap();
    p.fill(tiny_skia::Color::from_rgba8(25, 203, 72, 255));
    let [r, g, b] = accent(Some(&p));
    assert!(g > r && g > b);
}
#[test]
fn dock_motion_respects_reduced_motion() {
    let mut m = Motion::new();
    m.last -= std::time::Duration::from_millis(15);
    assert!(m.advance(Some(3), 4, true));
    assert!(m.level(2) > 0. && m.level(2) < m.level(3) && m.level(3) < 1.);
    assert!(!m.advance(Some(2), 4, false));
    assert_eq!((m.level(2), m.level(3)), (1., 0.));
}
#[test]
fn dock_preview_effects() {
    let f = Fonts::load().unwrap();
    let mut apps: Vec<_> = (0..4).map(crate::dock_apps::test_pin).collect();
    for (i, a) in apps.iter_mut().enumerate() {
        let mut p = Pixmap::new(32, 32).unwrap();
        fill(
            &mut p,
            &round(1., 1., 30., 30., 8.),
            &gradient(
                0.,
                0.,
                32.,
                32.,
                &[[ICE, LILAC, PINK, ICE][i], [76, 43, 122, 255]],
            ),
            Transform::identity(),
        );
        text(
            &mut p,
            &f.semibold,
            ["A", "B", "C", "D"][i],
            (16., 16.),
            18.,
            0.,
            WHITE,
        );
        a.icon = Some(p);
    }
    apps[0].active = true;
    apps[2].notifications = 13;
    let mut m = Motion::new();
    m.activity(&apps, false, false);
    let mut out = Pixmap::new(378, 144).unwrap();
    let mut previous = None;
    for i in 0..3 {
        m.advance(None, apps.len(), false);
        if i > 0 {
            m.levels[3] = 1.;
        }
        if i == 2 {
            m.compression[3] = 1.;
        }
        let frame = paint_dock(&f, &apps, &mut m, false, true);
        let without = paint_dock(&f, &apps, &mut m, false, false);
        assert!(frame.data() != without.data());
        assert!(previous
            .as_ref()
            .is_none_or(|p: &Pixmap| p.data() != frame.data()));
        let temp = thermal(
            &f,
            if i == 0 {
                [None, None]
            } else {
                [Some(57), Some(64)]
            },
        );
        out.draw_pixmap(
            0,
            i * 48,
            frame.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        out.draw_pixmap(
            292,
            i * 48,
            temp.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        previous = Some(frame);
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        out.save_png(std::path::PathBuf::from(dir).join("dock-effects.png"))
            .unwrap();
    }
}
#[test]
fn tray_temperature_follows_available_sources() {
    let fonts = Fonts::load().unwrap();
    let empty = thermal(&fonts, [None; 2]);
    assert!(empty.data().iter().all(|n| *n == 0));
    let gpu = thermal(&fonts, [None, Some(62)]);
    let cpu = thermal(&fonts, [Some(62), None]);
    assert!(gpu != cpu && cpu != empty && gpu != empty);
    assert!(gpu != thermal(&fonts, [Some(54), Some(62)]));
}
#[test]
fn pressure_is_local_and_released() {
    let mut m = Motion::new();
    m.press(Some(2));
    m.last -= std::time::Duration::from_millis(12);
    assert!(m.advance(Some(2), 2, true));
    assert!(m.pressure(2) > 0. && m.pressure(3) == 0.);
    m.zoom = false;
    assert_eq!(m.zoom_level(2), 0.);
    m.press(None);
    m.advance(None, 2, false);
    assert_eq!(m.pressure(2), 0.);
}
