use super::*;
#[test]
#[ignore = "requires local Windows fonts"]
fn preview_power() {
    let f = Fonts::load().unwrap();
    let mut menu = Launcher::new();
    menu.show(false);
    menu.entries.push(Entry {
        name: "Neon Tokyo".into(),
        folded: "neon tokyo".into(),
        path: "neon.lnk".into(),
    });
    menu.recent.push("neon.lnk".into());
    menu.filter();
    let apps: Vec<_> = (0..8).map(dock_apps::test_pin).collect();
    menu.after_drop(0, 7, &apps);
    assert_eq!(menu.pins, 1);
    menu.after_drop(0, 2, &apps);
    let recent = menu.draw(&f, &apps, None);
    assert_eq!(menu.group_at(194, 229), Some(1));
    assert_eq!(menu.pin(82, 162), Some(0));
    assert!(!menu.click(650, 646, &[]));
    let popup = menu.draw(&f, &apps, None);
    for i in 0..3 {
        assert!(menu.hit(490, 483 + 48 * i) == Some(Hit::PowerAction(i as usize)));
    }
    assert!(menu.entry(75, 168).is_none());
    assert!(!menu.key(27));
    assert!(menu.power.is_none());
    menu.confirm_power(29);
    let confirm = menu.draw(&f, &apps, None);
    assert_eq!(menu.pin(82, 162), None);
    assert_eq!(menu.group_at(194, 229), None);
    assert!(!menu.key(0x0d));
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        confirm
            .save_png(PathBuf::from(&dir).join("confirm.png"))
            .unwrap();
        recent
            .save_png(PathBuf::from(&dir).join("recent.png"))
            .unwrap();
        popup
            .save_png(PathBuf::from(&dir).join("power.png"))
            .unwrap();
    }
}
#[test]
fn folder_navigation_and_global_search() {
    let mut menu = Launcher::new();
    menu.entries = [
        ("one", r"C:\Programs\Tools\one.lnk"),
        ("two", r"C:\Programs\Tools\two.lnk"),
        ("three", "ms-settings:"),
    ]
    .into_iter()
    .map(|(s, p)| Entry {
        name: s.into(),
        folded: s.into(),
        path: p.into(),
    })
    .collect();
    menu.switch_folders();
    assert_eq!(menu.folders.len(), 2);
    let i = menu
        .folders
        .iter()
        .position(|(name, n)| name == "Tools" && *n == 2)
        .unwrap();
    assert!(!menu.launch(i));
    assert_eq!(menu.results, vec![0, 1]);
    menu.character('h');
    assert_eq!(menu.results, vec![2]);
    assert!(!menu.key(8));
    assert_eq!(menu.results, vec![0, 1]);
    assert!(!menu.key(27));
    assert!(matches!(menu.view, View::Folders));
    assert!(!menu.key(8));
    assert!(matches!(menu.view, View::All));
}
#[test]
fn hover_only_changes_on_crossing_targets() {
    let mut menu = Launcher::new();
    menu.hits = vec![
        (Hit::Search, [0, 0, 100, 100]),
        (Hit::Clear, [50, 0, 50, 100]),
    ];
    assert!(!menu.hover_changed(Some((4, 4)), Some((45, 80))));
    assert!(menu.hover_changed(Some((4, 4)), Some((55, 80))));
    assert!(menu.hover_changed(Some((55, 80)), None));
}
#[test]
fn power_cancel_is_default_and_requires_matching_press() {
    let mut menu = Launcher::new();
    for action in 28..=30 {
        menu.confirm_power(action);
        assert!(!menu.key(13));
        assert!(menu.confirm.is_none());
        menu.confirm_power(action);
        assert!(!menu.key(27));
        assert!(menu.confirm.is_none());
        menu.confirm_power(action);
        menu.hits
            .push((Hit::ConfirmPower(true), [358, 382, 218, 58]));
        assert!(!menu.click(400, 409, &[]));
        menu.press(400, 409);
        menu.release();
        assert!(!menu.click(400, 409, &[]));
        menu.press(400, 409);
        assert!(menu.click(400, 409, &[]));
        assert!(menu.confirm.is_none());
    }
}
#[test]
fn group_selection_follows_the_moved_icon() {
    let mut menu = Launcher::new();
    let apps: Vec<_> = (0..14).map(dock_apps::test_pin).collect();
    for n in 0..14 {
        menu.after_drop(0, n, &apps);
        assert_eq!(menu.pins, n / 6);
        assert!(menu.hits.is_empty());
        assert!(!menu.click(82, 160, &apps));
    }
}
#[test]
fn columns_keep_every_pin_reachable_and_dialog_blocks_underlying_items() {
    let mut menu = Launcher::new();
    let fonts = Fonts::load().unwrap();
    let apps: Vec<_> = (0..17).map(dock_apps::test_pin).collect();
    for cols in 4..=8 {
        menu.columns = cols;
        menu.after_drop(0, cols + 1, &apps);
        let _ = menu.draw(&fonts, &apps, None);
        assert_eq!(menu.pins, 1);
        for i in 0..cols {
            let x = 30 + (i * 648 / cols + 324 / cols) as i32;
            assert_eq!(menu.pin(x, 156), Some(i + cols));
        }
    }
    menu.creating = Some(("sample.lnk".into(), "Игры".into()));
    let b = menu.draw(&fonts, &apps, None);
    assert!(menu.pin(82, 157).is_none());
    assert!(menu.group_at(194, 229).is_none());
    assert!(!menu.key(27));
    assert!(menu.creating.is_none());
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        b.save_png(PathBuf::from(dir).join("folder14.png")).unwrap();
    }
}
#[test]
fn timer_requires_confirmation_and_cancels() {
    cancel_timer();
    let mut menu = Launcher::new();
    menu.confirm_power(30);
    menu.delay = 15;
    assert!(!menu.key(13));
    assert!(timer_minutes().is_none());
    menu.confirm_power(30);
    menu.delay = 15;
    assert!(menu.resolve_power(true));
    assert_eq!(timer_minutes(), Some(15));
    cancel_timer();
    assert!(!check_timer(Instant::now() + Duration::from_secs(1000)));
    let t = Instant::now();
    power::set_deadline(t);
    assert!(!check_timer(t + Duration::from_secs(20)));
    power::set_deadline(t);
    assert!(check_timer(t));
    assert!(!check_timer(t))
}
#[test]
fn layout_search_keeps_literal_and_command_boundaries() {
    let mut menu = Launcher::new();
    menu.entries = ["Telegram", "еуду", "Яндекс Погода"]
        .into_iter()
        .map(|name| Entry {
            name: name.into(),
            folded: name.to_lowercase(),
            path: format!("{name}.lnk").into(),
        })
        .collect();
    menu.query = "ЕУДУ".into();
    menu.filter();
    assert_eq!(menu.results, [1, 0]);
    assert_eq!(menu.query, "ЕУДУ");
    menu.query = "Zyltrc Gjujlf".into();
    menu.filter();
    assert_eq!(menu.results, [2]);
    menu.query = "/buhs".into();
    menu.filter();
    assert!(menu.results.is_empty());
    assert!(!menu.key(13));
}
