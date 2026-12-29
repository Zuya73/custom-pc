use super::*;
#[test]
fn custom_style_is_independent_and_commands_are_queued() {
    let a = Rect::new(0, 0, 1920, 1080);
    let mut s = Settings::new(a);
    let mut v = Session::new(&s);
    assert!(!v.change(&mut s, Action::PickCard, -1, a));
    assert_eq!(v.card, 17);
    for (action, dir) in [
        (Action::Weight, 1),
        (Action::Group, -1),
        (Action::Alpha, -1),
        (Action::Glow, 1),
    ] {
        assert!(v.change(&mut s, action, dir, a));
    }
    assert_eq!(
        (
            s.widget_font[17],
            s.stacks[17],
            s.widget_alpha[17],
            s.widget_glow[17]
        ),
        (1, 4, 95, 5)
    );
    assert_eq!(
        (
            s.widget_font[0],
            s.stacks[0],
            s.widget_alpha[0],
            s.widget_glow[0]
        ),
        (0, 0, 100, 0)
    );
    assert!(v.change(&mut s, Action::ResetCard, 1, a));
    assert_eq!(
        (
            s.widget_font[17],
            s.stacks[17],
            s.widget_alpha[17],
            s.widget_glow[17]
        ),
        (0, 4, 100, 0)
    );
    for cmd in [
        Command::SaveWindows,
        Command::RestoreWindows,
        Command::LockArt,
        Command::FolderThemes,
    ] {
        assert!(!v.change(&mut s, Action::Invoke(cmd), 1, a));
        assert_eq!(v.command.take(), Some(cmd));
    }
}
#[test]
fn cursor_scope_roundtrip() {
    let a = Rect::new(0, 0, 1920, 1080);
    let mut s = Settings::new(a);
    let mut v = View::new(&s);
    for (dir, local, system) in [
        (1, true, false),
        (1, true, true),
        (1, false, false),
        (-1, true, true),
        (-1, true, false),
    ] {
        assert!(v.session.change(&mut s, Action::Cursors, dir, a));
        assert_eq!((s.neon_cursors, s.system_cursors), (local, system));
    }
}
#[test]
fn frame_rate_picker_wraps_high_refresh() {
    let a = Rect::new(0, 0, 2560, 1440);
    let mut cfg = Settings::new(a);
    let mut view = View::new(&cfg);
    cfg.fps = 90;
    for rate in [120, 144, 165, 30] {
        assert!(view.session.change(&mut cfg, Action::Rate, 1, a));
        assert_eq!(cfg.fps, rate);
    }
}
#[test]
fn sidebar_routes_every_page() {
    for (i, &id) in ORDER.iter().enumerate() {
        assert_eq!(ORDER.iter().filter(|&&other| other == id).count(), 1);
        let mut v = View::new(&Settings::new(Rect::new(0, 0, 1920, 1080)));
        v.select(id);
        let cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
        assert_eq!(
            v.pick(
                &cfg,
                &rows(id, &cfg, 1),
                30,
                92 + NAV * (i % PER_PAGE) as i32
            ),
            Some(Hit::Tab(id))
        );
    }
}
#[test]
fn update_settings_migrate_and_respect_opt_out() {
    let a = Rect::new(0, 0, 1920, 1080);
    let mut old = serde_json::to_value(Settings::new(a)).unwrap();
    old.as_object_mut().unwrap().remove("release_notifications");
    let mut s: Settings = serde_json::from_value(old).unwrap();
    assert!(s.release_notifications && !s.auto_update);
    let mut v = Session::new(&s);
    assert!(v.change(&mut s, Action::Preload, 1, a));
    assert!(s.auto_update && s.release_notifications);
    assert!(v.change(&mut s, Action::Updates, 1, a));
    let s: Settings = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
    assert!(!s.auto_update && !s.release_notifications);
}
#[test]
fn controls_match_all_modes() {
    let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
    for mode in [PanelMode::Classic, PanelMode::Custom, PanelMode::Stock] {
        s.panel_mode = mode;
        for tab in ORDER {
            let list = rows(tab, &s, 1);
            assert!(!list.is_empty() && list.len() <= 7);
            for (n, item) in list.iter().enumerate() {
                let y = 90 + 53 * n as i32 + 24;
                assert!(hit(700, y, &list) == Some(Hit::Row(n, 1)));
                if matches!(item.2, Control::Step(_)) {
                    assert!(hit(562, y, &list) == Some(Hit::Row(n, -1)));
                }
                assert!(hit(562, y + 26, &list).is_none());
            }
        }
    }
}
#[test]
fn accent_picker_visits_every_theme() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    let mut session = Session::new(&cfg);
    for (i, title) in THEMES.iter().enumerate() {
        assert_eq!(cfg.accent as usize, i);
        for tab in [0, 4] {
            let list = rows(tab, &cfg, 1);
            assert!(matches!(&list[0].2, Control::Step(s) if s.as_str() == *title));
        }
        assert!(session.change(&mut cfg, Action::Accent, 1, area));
    }
    assert_eq!(cfg.accent, 0);
}
#[test]
fn reset_needs_confirmation_and_is_reversible() {
    let a = Rect::new(0, 0, 1920, 1080);
    let mut s = Settings::new(a);
    s.hidden[2] = true;
    let mut session = Session::new(&s);
    assert!(session.change(&mut s, Action::Accent, -1, a));
    assert_eq!(s.accent as usize, THEMES.len() - 1);
    assert!(!session.change(&mut s, Action::Reset, 1, a));
    assert_eq!(s.accent as usize, THEMES.len() - 1);
    assert!(session.change(&mut s, Action::Reset, 1, a));
    assert_eq!(s.accent, 0);
    assert!(!s.hidden[2]);
    assert!(session.change(&mut s, Action::Undo, 1, a));
    assert!(s.hidden[2]);
}
#[test]
#[ignore = "requires local Windows fonts"]
fn preview_center() {
    let a = Rect::new(0, 0, 1920, 1080);
    let s = Settings::new(a);
    let f = Fonts::load().unwrap();
    let mut v = View::new(&s);
    for tab in ORDER {
        v.select(tab);
        if tab == 34 {
            v.session.card = 16; // process list preview with synthetic data
        }
        if tab == 6 {
            v.usage.update();
        }
        let mut image = v.draw(&s, &f, &rows_for(v.tab, &s, v.session.slot, v.session.card));
        if tab == 6 {
            let mut frames = layout_editor::Frames::default();
            for i in 0..120 {
                frames.sample(8. + (i % 17) as f32);
            }
            frames.draw(&mut image, &f, s.fps);
        }
        assert_eq!(image.width(), W as u32);
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            image
                .save_png(std::path::PathBuf::from(dir).join(format!("center-{tab}.png")))
                .unwrap();
        }
    }
}

#[test]
fn settings_remain_accessible_after_monitor_change() {
    let first = bounds(Rect::new(0, 0, 2560, 1392));
    let small = Rect::new(0, 0, 800, 550);
    let r = refit(first, small);
    assert_eq!(r, r.fit(small));
    assert!(r.w <= small.w && r.h <= small.h);
    assert_eq!(
        local(
            r,
            POINT {
                x: r.x + r.w / 2,
                y: r.y + r.h / 2
            }
        )
        .0,
        W / 2
    );
    assert_eq!(refit(r, Rect::new(0, 0, 2560, 1392)).w, W);
}
