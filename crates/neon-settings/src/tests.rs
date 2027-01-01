use super::*;
use neon_core::desktop::RETIRED_CARDS;
#[cfg(test)]
mod geometry {
    use super::*;
    #[test]
    fn broken_dimensions_recover_individually_without_losing_positions_or_settings() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(area);
        s.accent = 7;
        s.widget_scale[1] = 65;
        s.move_card(1, Rect::new(315, 605, 0, 0), area);
        s.extra[0] = true;
        s.widget_scale[4] = 125;
        s.move_card(4, Rect::new(100, 110, 0, 0), area);
        let mut doc = serde_json::to_value(&s).unwrap();
        doc["panels"][0]["h"] = i32::MIN.into();
        doc["panels"][1]["w"] = 0.into();
        doc["panels"][2]["h"] = "broken".into();
        doc["extra_pos"][0].as_object_mut().unwrap().remove("h");
        doc["extra_pos"][0]["w"] = u64::MAX.into();
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend(serde_json::to_vec(&doc).unwrap());
        let recovered = Settings::decode(&bytes, area, |_| area).unwrap();
        assert_eq!(recovered.panels, s.panels);
        assert_eq!(recovered.extra_pos, s.extra_pos);
        assert_eq!(recovered.accent, 7);
    }
    #[test]
    fn custom_scale_roundtrip_does_not_shift_cards_near_screen_edges() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(a);
        s.widget_scale[1] = 65;
        s.move_card(1, Rect::new(1600, 956, 0, 0), a);
        let restored = Settings::decode(&serde_json::to_vec(&s).unwrap(), a, |_| a).unwrap();
        assert_eq!(restored.panels, s.panels);
    }

    #[test]
    fn disconnect_recovers_primary_and_extra_cards_without_covering_the_clock() {
        let a = Rect::new(0, 0, 1920, 1032);
        let b = Rect::new(1920, 0, 1280, 720);
        let mut s = Settings::new(a);
        let clock = s.panels[0];
        s.panels[1] = Rect::new(2100, 0, 412, 154);
        s.extra[0] = true;
        s.extra_pos[0] = Some(Rect::new(2100, 151, 412, 154));
        s.locked[1] = true;
        let saved = serde_json::to_vec(&s).unwrap();
        let connected = Settings::decode(&saved, a, |_| b).unwrap();
        assert_eq!(connected.panels, s.panels);
        assert_eq!(connected.extra_pos, s.extra_pos);
        let restored = Settings::decode(&saved, a, |_| a).unwrap();
        assert_eq!(restored.panels[0], clock);
        let extra = restored.extra_pos[0].unwrap();
        for r in [restored.panels[1], extra] {
            assert_eq!(r, r.fit(a));
            assert_ne!(r, clock);
            assert_ne!(r, restored.panels[2]);
        }
        assert_ne!(extra, restored.panels[1]);
        assert!(restored.locked[1]);
    }

    #[test]
    fn dock_weather_requires_a_disabled_widget() {
        let mut s = Settings::new(Rect::new(0, 0, 2560, 1392));
        for stack in [0, 1] {
            s.stacks[2] = stack;
            for (panel, hidden, expected) in [
                (true, false, false),
                (true, true, true),
                (false, true, false),
                (false, false, false),
            ] {
                s.show_weather = panel;
                s.hidden[2] = hidden;
                assert_eq!(s.weather_on_dock(), expected);
            }
        }
    }

    #[test]
    fn resizing() {
        let a = Rect::new(0, 0, 2560, 1392);
        let mut s = Settings::new(a);
        for p in SCALES {
            s.resize(p, a, false, |_| a);
            for (i, r) in s.panels[..3].iter().enumerate() {
                assert_eq!(r.right(), a.right());
                assert_eq!(r.w, s.panels[0].w);
                assert_eq!(r.y, i as i32 * (r.h - (3 * p + 50) / 100));
            }
        }
    }
    #[test]
    fn short_display_uses_two_columns_and_returns_to_one() {
        let a = Rect::new(0, 0, 1366, 660);
        let mut s = Settings::new(a);
        s.resize(150, a, false, |_| a);
        assert!(s.panels[2].right() <= s.panels[0].x);
        assert_eq!(s.panels[0].y, s.panels[2].y);
        s.resize(100, a, false, |_| a);
        assert!(s.panels[..3].iter().all(|p| p.right() == a.right()));
        assert!(s.panels[2].bottom() <= a.bottom());
    }
    #[test]
    fn separate() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(a);
        s.panels[1].x = 77;
        s.resize(115, a, false, |_| a);
        assert_eq!(s.panels[1].x, 77);
    }
}
#[cfg(test)]
mod desktop_tests {
    use super::*;
    #[test]
    fn version_one_one_keeps_all_twelve_legacy_cards() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut old = serde_json::to_value(Settings::new(a)).unwrap();
        for key in [
            "widget_font",
            "widget_glow",
            "widget_alpha",
            "stacks",
            "focus_border",
            "file_shelf",
            "music_pulse",
            "sync_refresh",
            "game_hud",
            "bass_cards",
            "dock_effects",
            "sound_volume",
        ] {
            old.as_object_mut().unwrap().remove(key);
        }
        old["extra"] = serde_json::to_value([true; 12]).unwrap();
        old["extra_pos"] = serde_json::to_value([Some(Rect::new(75, 93, 412, 154)); 12]).unwrap();
        let s = Settings::decode(&serde_json::to_vec(&old).unwrap(), a, |_| a).unwrap();
        for (i, &enabled) in s.extra[..12].iter().enumerate() {
            assert_eq!(enabled, CARD_IDS.contains(&(i + 4)));
        }
        assert_eq!(s.extra[12..], [false; 3]);
        assert_eq!(s.extra_pos[11].unwrap().x, 75);
        assert!(s.extra_pos[12].is_none());
        assert_eq!(s.widget_alpha, [100; 19]);
        assert!(
            s.focus_border && s.dock_effects && s.file_shelf && s.music_pulse && s.sync_refresh
        );
        assert!(!s.game_hud && !s.bass_cards);
        assert_eq!(s.sound_volume, 30);
    }
    #[test]
    fn previous_extra_cards_and_switches_migrate() {
        let a = Rect::new(0, 0, 1920, 1080);
        let mut value = serde_json::to_value(Settings::new(a)).unwrap();
        value["extra"] = serde_json::json!([true, false, true]);
        value["extra_pos"] = serde_json::json!([null, null, Rect::new(80, 40, 412, 154)]);
        for key in ["game_mode", "volume_osd", "switcher", "neon_cursors"] {
            value.as_object_mut().unwrap().remove(key);
        }
        let s = Settings::decode(&serde_json::to_vec(&value).unwrap(), a, |_| a).unwrap();
        assert_eq!(&s.extra[..3], &[true, false, true]);
        assert!(!s.extra[3..].contains(&true));
        assert_eq!(s.extra_pos[2].unwrap().x, 80);
        assert!(s.game_mode && s.volume_osd && !s.switcher && !s.neon_cursors);
    }
    #[test]
    fn version_one_migration_preserves_extra_and_clamps_geometry() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut old = serde_json::to_value(Settings::new(area)).unwrap();
        for key in [
            "caps_osd",
            "language_osd",
            "desktop_toggle",
            "desktop_glow",
            "desktop_icons",
            "shortcuts",
            "clipboard_history",
            "dock_width",
            "dock_height",
            "dock_margin",
            "scene",
            "auto_scenes",
            "scene_apps",
        ] {
            old.as_object_mut().unwrap().remove(key);
        }
        old["extra"] = serde_json::json!([false, true, false, true, false, true]);
        old["extra_pos"] =
            serde_json::json!([null, null, null, null, null, Rect::new(203, 112, 412, 154)]);
        let cfg = Settings::decode(&serde_json::to_vec(&old).unwrap(), area, |_| area).unwrap();
        assert_eq!(cfg.extra_pos[5].unwrap().x, 203);
        assert!(cfg.extra[5] && !cfg.extra[6..].contains(&true));
        assert!(cfg.language_osd && cfg.caps_osd);
        assert!(
            !cfg.desktop_glow
                && !cfg.desktop_toggle
                && !cfg.desktop_icons
                && !cfg.clipboard_history
                && !cfg.shortcuts
                && !cfg.auto_scenes
        );
        assert_eq!(
            (cfg.dock_width, cfg.dock_height, cfg.dock_margin),
            (44, 48, 6)
        );
        old["dock_width"] = 100.into();
        old["dock_height"] = 1.into();
        old["dock_margin"] = (-3).into();
        let cfg = Settings::decode(&serde_json::to_vec(&old).unwrap(), area, |_| area).unwrap();
        assert_eq!(
            (cfg.dock_width, cfg.dock_height, cfg.dock_margin),
            (58, 40, 0)
        );
    }
    #[test]
    fn snapping_is_opt_in_and_monitor_relative() {
        let a = Rect::new(-1600, 20, 1600, 900);
        let mut s = Settings::new(a);
        let r = Rect::new(-1591, 29, 400, 150);
        assert_eq!(s.snap_widget(0, r, a), r);
        s.grid = true;
        s.grid_step = 12;
        assert_eq!(s.snap_widget(0, r, a), Rect::new(-1588, 32, 400, 150));
        s.grid = false;
        s.snap = true;
        let near = Rect::new(-1594, 26, 400, 150);
        assert_eq!(s.snap_widget(0, near, a), Rect::new(-1600, 20, 400, 150));
        let neighbor = s.panels[1];
        let moved = Rect::new(neighbor.x - 400 + 4, neighbor.y - 2, 400, 150);
        assert_eq!(s.snap_widget(0, moved, a).right(), neighbor.x);
    }
    #[test]
    fn secondary_coordinates_survive_scaling() {
        let a = Rect::new(0, 0, 1920, 1080);
        let b = Rect::new(-1600, 0, 1600, 900);
        let mut s = Settings::new(a);
        s.panels[1] = Rect::new(-412, 32, 412, 154);
        s.resize(120, a, false, |r| if r.x < 0 { b } else { a });
        assert_eq!(s.panels[1].right(), 0);
        assert_eq!(s.panels[1].y, 32);
        assert_eq!(s.panels[2].right(), 1920);
        s.resize(100, a, true, |_| a);
        assert!(s.panels[..3].iter().all(|r| r.right() == 1920));
    }
    #[test]
    fn migration_preserves_legacy_positions_and_bounds_values() {
        let a = Rect::new(0, 0, 1920, 1080);
        let s = Settings::new(a);
        let mut json = serde_json::to_value(&s).unwrap();
        let obj = json.as_object_mut().unwrap();
        for field in [
            "hidden",
            "spectrum_height",
            "show_weather",
            "weather_city",
            "animations",
        ] {
            obj.remove(field);
        }
        obj.insert("spectrum_style".into(), 200.into());
        obj.insert("spectrum_decay".into(), 0.into());
        let saved = Settings::decode(&serde_json::to_vec(&json).unwrap(), a, |_| a).unwrap();
        assert_eq!(saved.panels, s.panels);
        assert_eq!(saved.spectrum_style, 0);
        assert_eq!(saved.spectrum_decay, 60);
        assert_eq!(saved.spectrum_height, 100);
        assert!(saved.show_weather && saved.animations);
        assert!(saved.weather_city.is_empty());
        json["weather_city"] = "Нижний Новгород".into();
        let restored = Settings::decode(&serde_json::to_vec(&json).unwrap(), a, |_| a).unwrap();
        assert_eq!(restored.weather_city, "Нижний Новгород");
    }
}

#[test]
fn separate_game_paths_survive_roundtrip() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut cfg = Settings::new(area);
    let original = cfg.game_defaults();
    let a = GameOptions {
        hud: true,
        economy: false,
    };
    let b = GameOptions {
        hud: false,
        economy: true,
    };
    assert!(cfg.set_game(r"C:\games\foo\game.exe", Some(a)));
    assert!(cfg.set_game(r"D:\games\foo\game.exe", Some(b)));
    let mut cfg = Settings::decode(&serde_json::to_vec(&cfg).unwrap(), area, |_| area).unwrap();
    assert_eq!(cfg.game_for("c:/GAMES/FOO/GAME.EXE"), Some(a));
    assert_eq!(cfg.game_for("d:/games/foo/game.exe"), Some(b));
    assert!(cfg.set_game("C:/games/foo/game.exe", None));
    assert_eq!(cfg.game_for("C:/games/foo/game.exe"), None);
    assert_eq!(cfg.game_defaults(), original);
    assert_eq!(cfg.game_profiles.len(), 1);
    for path in [
        "game.exe",
        r"C:game.exe",
        r"\game.exe",
        r"\\game.exe",
        r"1:\games\game.exe",
    ] {
        assert!(!cfg.set_game(path, Some(a)), "{path}");
    }
    assert!(cfg.set_game(r"\\host\share\game.exe", Some(a)));
    assert!(cfg.set_game(r"\\?\C:\games\game.exe", Some(a)));
}

#[test]
fn protected_area_and_scaled_hits() {
    let a = Rect::new(-1920, 0, 1920, 1080);
    let mut s = Settings::new(a);
    let mut v = Rect::new(-1550, 100, 412, 154);
    s.protected = Some(Rect::new(-1200, 0, 800, 540));
    v = s.snap_widget(3, v, a);
    assert_eq!(v.right(), -1200);
    assert_eq!(s.card_point(3, v, (v.x + 140, v.y + 84)), (140, 84));
    s.widget_zoom[3] = 80;
    assert_eq!(
        s.card_point(3, v, (v.x + 206 + 40, v.y + 77 + 32)),
        (256, 117)
    );
}

#[test]
fn previously_enabled_fourth_slot_is_retired_without_resetting_the_desktop() {
    let area = Rect::new(0, 0, 1920, 1080);
    let mut previous = Settings::new(area);
    previous.hidden = [false, true, false, false];
    previous.panels[0].x = 232;
    previous.locked[3] = true;
    previous.stacks[3] = 2;
    previous.widget_scale[3] = 110;
    previous.favorites = [
        "Card(3)", "Lock(3)", "Extra(3)", "New(102)", "Card(2)", "Zoom@3",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut old = serde_json::to_value(&previous).unwrap();
    old["expand_player"] = true.into();
    old["auto_artist"] = true.into();
    let current = Settings::decode(&serde_json::to_vec(&old).unwrap(), area, |_| area).unwrap();
    assert_eq!(current.hidden, [false, true, false, true]);
    assert_eq!(current.panels[0], previous.panels[0]);
    assert!(!current.can_drag(3, false) && !current.locked[3]);
    assert_eq!((current.stacks[3], current.widget_scale[3]), (0, 0));
    assert_eq!(current.favorites, ["Extra(3)", "New(102)", "Card(2)"]);
    let exported = serde_json::to_value(&current).unwrap();
    assert!(exported.get("expand_player").is_none() && exported.get("auto_artist").is_none());
}
#[test]
fn old_widget_slots_do_not_shift_or_reappear_after_loading() {
    let area = Rect::new(0, 0, 2560, 1392);
    let mut previous = Settings::new(area);
    previous.extra.fill(true);
    previous.favorites = [
        "Extra(8)",
        "Extra(9)",
        "Extra(10)",
        "Extra(14)",
        "Extra(13)",
    ]
    .map(str::to_owned)
    .to_vec();
    for i in 4..19 {
        previous.extra_pos[i - 4] = Some(Rect::new(50 * i as i32, 200, 412, 154));
        previous.widget_alpha[i] = 60 + i as u8;
    }
    for i in RETIRED_CARDS {
        previous.column[i] = true;
        previous.stacks[i] = 2;
        previous.widget_zoom[i] = 80;
    }
    let current =
        Settings::decode(&serde_json::to_vec(&previous).unwrap(), area, |_| area).unwrap();
    assert_eq!(current.favorites, ["Extra(9)", "Extra(13)"]);
    assert_eq!(current.extra.iter().filter(|&&b| b).count(), 12);
    for i in CARD_IDS.into_iter().skip(3) {
        assert!(current.extra[i - 4]);
        assert_eq!(current.extra_pos[i - 4], previous.extra_pos[i - 4]);
        assert_eq!(current.widget_alpha[i], previous.widget_alpha[i]);
    }
    for i in RETIRED_CARDS {
        assert!(!current.can_drag(i, false));
        assert!(!current.extra[i - 4] && !current.column[i]);
        assert!(current.extra_pos[i - 4].is_none());
        assert_eq!(current.stacks[i], 0);
        assert_eq!(current.widget_alpha[i], 100);
        assert_eq!(current.widget_zoom[i], 100);
    }
    let again = Settings::decode(&serde_json::to_vec(&current).unwrap(), area, |_| area).unwrap();
    assert!(again == current);
}
