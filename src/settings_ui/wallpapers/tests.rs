use super::*;
use std::ptr::null_mut;
use std::time::Duration;

// Exercise the same result and input paths as the window without starting the
// desktop renderer, reading the user's library, or changing their wallpaper.
fn browser(count: usize) -> Browser {
    let (tx, rx) = mpsc::channel();
    let mut b = Browser {
        started: true,
        pending: Some(rx),
        ..Default::default()
    };
    let scenes = (0..count)
        .map(|index| {
            let mut scene = wallpaper::sample().named(format!("Фото {}", index + 1));
            scene.active = index == 0;
            scene
        })
        .collect();
    assert!(tx.send(Ok(Reply::Library(scenes))).is_ok());
    assert!(b.poll());
    assert!(b.pending.is_none());
    b
}

fn center(t: Target) -> (i32, i32) {
    let [x, y, w, h] = rect(t);
    (x + w / 2, y + h / 2)
}

fn gallery(s: &Settings) -> View {
    let mut v = View::new(s);
    v.select(TAB);
    v.wallpapers = browser(COUNT);
    for (i, p) in v.wallpapers.projects.iter_mut().enumerate() {
        let mut photo = Pixmap::new(512, 288).unwrap();
        for (j, rgba) in photo
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            rgba.copy_from_slice(&[j as u8, (j / 512) as u8, (i * 52) as u8, 255]);
        }
        Arc::get_mut(&mut p.scene).unwrap().preview = Some(photo);
    }
    v.wallpapers.choose(0);
    v
}

#[test]
fn static_photo_has_no_periodic_repaints() {
    let s = Settings::new(Rect::new(0, 0, 1920, 1080));
    let mut b = gallery(&s).wallpapers;
    for i in 1..=3 {
        b.slide(i, 0);
    }
    assert!(!wallpaper::animated(&b.projects[0].draft));
    assert!(b.animate(true));
    assert!(b.next_frame.is_none());
    b.frame_at = Some(Instant::now() - Duration::from_secs(1));
    assert!(!b.animate(true));
    assert!(b.slide(1, 960));
    assert!(b.animate(true));
    assert!(!b.animate(false));
}

#[test]
fn preview_wakeups_stop_on_focus_loss() {
    let s = Settings::new(Rect::new(0, 0, 1920, 1080));
    let mut b = gallery(&s).wallpapers;
    assert!(b.animate(true));
    if crate::motion::animations_enabled()
        && wallpaper::animated(&b.projects[0].draft)
        && !wallpaper::paused()
    {
        assert_eq!(b.next_frame, b.frame_at.map(|t| t + PREVIEW_FRAME));
    }
    assert!(!b.animate(false));
    assert!(b.next_frame.is_none());
}
#[test]
fn paused_preview_redraws_only_for_a_new_draft() {
    let s = Settings::new(Rect::new(0, 0, 1920, 1080));
    let mut b = gallery(&s).wallpapers;
    assert!(b.animate(false));
    assert!(!b.animate(false));
    assert!(b.next_frame.is_none());
    let before = b.frame.clone().unwrap();
    let key = b.thumbnail_key();
    let (x, y) = center(Target::Prop(4));
    assert!(b.down(x, y));
    assert!(b.dragging());
    assert!(b.motion(x - 100, y, true, true));
    assert!(b.animate(false));
    assert_eq!(b.rendered, b.projects[0].draft);
    assert!(before.data() != b.frame.as_ref().unwrap().data());
    assert!(!b.motion(x - 100, y, true, true));
    assert!(!b.animate(false));
    assert_eq!(b.thumbnail_key(), key);
    assert!(b.finish_drag(x - 100));
    assert!(!b.dragging());
    assert!(!b.animate(false));
    click(&mut b, Target::Scene(1));
    assert_ne!(b.thumbnail_key(), key);
    assert!(b.animate(false));
}

#[test]
#[ignore = "renders with local Windows fonts"]
fn cached_settings_match_fresh_frames() {
    let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
    let f = Fonts::load().unwrap();
    let mut v = gallery(&s);
    let check = |v: &mut View, s: &Settings| {
        let draw = |v: &View| v.draw(s, &f, &rows_for(v.tab, s, 1, 0));
        let cached = draw(v);
        v.backdrop = Default::default();
        let cold = draw(v);
        assert!(cached.data() == cold.data(), "stale frame on tab {}", v.tab);
    };
    check(&mut v, &s);
    v.wallpapers.hover = Some(Target::Scene(1));
    check(&mut v, &s);
    v.wallpapers.choose(1);
    v.wallpapers.animate(false);
    check(&mut v, &s);
    v.wallpapers.slide(2, 810);
    v.wallpapers.animate(false);
    check(&mut v, &s);
    let (tx, rx) = mpsc::channel();
    v.wallpapers.pending = Some(rx);
    assert!(tx.send(Ok(Reply::Applied)).is_ok());
    assert!(v.wallpapers.poll());
    check(&mut v, &s);
    v.select(3);
    check(&mut v, &s);
    v.hover = Some(Hit::Tab(1));
    check(&mut v, &s);
    s.radius = 3;
    s.accent = 9;
    crate::palette::preview(&s, || check(&mut v, &s));
    check(&mut v, &s);
}

#[test]
#[ignore = "Release CPU benchmark, synthetic photos, no desktop changes"]
fn bench_settings_frames() {
    let area = Rect::new(0, 0, 1920, 1080);
    let cfg = Settings::new(area);
    let f = Fonts::load().unwrap();
    let measure = |name: &str, mut draw: Box<dyn FnMut(i32) -> Pixmap + '_>| {
        let mut times = Vec::new();
        for i in 0..110 {
            let start = Instant::now();
            let img = std::hint::black_box(draw(i));
            let us = start.elapsed().as_micros();
            if i >= 10 {
                times.push(us);
            }
            if i == 109 {
                let sum: u64 = img.data().iter().map(|&x| u64::from(x)).sum();
                println!("{name}: checksum {sum}");
            }
        }
        times.sort_unstable();
        println!("{name}: p50={} us p95={} us", times[49], times[94]);
    };
    let mut v = gallery(&cfg);
    for drag in [false, true] {
        measure(
            if drag { "gallery slider" } else { "gallery" },
            Box::new(|i| {
                let b = &mut v.wallpapers;
                if drag {
                    b.slide(1, 785 + (i * 7) % 360);
                }
                b.frame = b
                    .preview
                    .as_mut()
                    .unwrap()
                    .frame(&b.projects[0].draft, 0.05);
                v.draw(&cfg, &f, &rows_for(TAB, &cfg, 1, 0))
            }),
        );
    }
    v.select(3);
    let mut slider = tools::Slider::begin(&cfg, Action::Height, 0, false).unwrap();
    measure(
        "spectrum slider",
        Box::new(|i| {
            slider.motion(&cfg, 243 + (i * 18) % 252, area);
            let s = &slider.draft;
            crate::palette::preview(s, || v.draw(s, &f, &rows_for(3, s, 1, 0)))
        }),
    );
}

fn click(b: &mut Browser, t: Target) {
    let (x, y) = center(t);
    assert_eq!(b.target(x, y), Some(t));
    b.click(x, y, null_mut());
}

#[test]
fn gallery_sidebar_route_resets_temporary_input() {
    let cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
    let mut v = View::new(&cfg);
    assert_eq!(TAB, 42);
    let pos = ORDER.iter().position(|&id| id == TAB).unwrap();
    v.select(TAB);
    assert_eq!(v.tab, TAB);
    assert_eq!(v.nav, pos / PER_PAGE);
    assert_eq!(
        v.pick(
            &cfg,
            &rows_for(TAB, &cfg, 1, 0),
            30,
            92 + NAV * (pos % PER_PAGE) as i32
        ),
        Some(Hit::Tab(TAB))
    );
    v.wallpapers = browser(1);
    let (x, y) = center(Target::Prop(0));
    assert!(v.wallpapers.motion(x, y, false, true));
    assert!(v.wallpapers.down(x, y));
    assert_eq!(v.wallpapers.drag, Some(0));
    v.select(0);
    assert!(v.wallpapers.drag.is_none());
    assert!(v.wallpapers.focus.is_none());
    assert!(v.wallpapers.hover.is_none());
}

#[test]
fn hover_is_stable_and_clears_on_focus_loss() {
    let mut b = browser(2);
    for target in [Target::Scene(1), Target::Prop(1), Target::Apply] {
        let (x, y) = center(target);
        assert!(b.motion(x, y, false, true));
        assert_eq!(b.hover, Some(target));
        assert!(!b.motion(x, y, false, true));
        assert!(b.motion(x, y, false, false));
        assert_eq!(b.hover, None);
    }
    assert_eq!(b.target(-1, -1), None);
    assert!(!b.changed());
}

#[test]
fn slider_clamps_quantizes_and_stops_after_release() {
    let mut b = browser(1);
    let [left, top, width, height] = rect(Target::Prop(0));
    let y = top + height / 2;
    let Value::Number { min, max, step, .. } = b.projects[0].draft[0] else {
        panic!("the first control must adjust speed")
    };
    let value = |b: &Browser| match b.projects[0].draft[0] {
        Value::Number { current, .. } => current,
        _ => unreachable!(),
    };
    assert!(b.down(left + 1, y));
    assert_eq!(value(&b), min);
    assert!(b.motion(left + width + 200, y, true, true));
    assert_eq!(value(&b), max);
    assert!(b.finish_drag(left + width / 2));
    assert!(b.drag.is_none());
    let middle = value(&b);
    assert!((middle - (min + max) / 2.).abs() <= step / 2.);
    assert_eq!(((middle - min) / step).fract(), 0.);
    assert!(!b.finish_drag(left));
    b.motion(left, y, true, true);
    assert_eq!(value(&b), middle);
    assert!(b.key(VK_RIGHT, null_mut()));
    assert_eq!(value(&b), middle + step);
    assert!(b.projects[0].edited());
    click(&mut b, Target::Undo);
    assert!(!b.changed());
    assert!(!b.projects[0].edited());
}

#[test]
fn partial_gallery_pages_and_keyboard_wrap() {
    let mut b = browser(COUNT + 1);
    click(&mut b, Target::Grid(1));
    assert_eq!(b.grid, 1);
    let (x, y) = center(Target::Scene(COUNT + 1));
    assert_eq!(b.target(x, y), None);
    click(&mut b, Target::Scene(COUNT));
    assert_eq!(b.selected, COUNT);
    assert!(b.changed());
    assert!(b.key(VK_RIGHT, null_mut()));
    assert_eq!((b.grid, b.selected), (0, 0));
    assert!(b.key(VK_LEFT, null_mut()));
    assert_eq!((b.grid, b.selected), (1, COUNT));
    assert!(b.key(VK_DOWN, null_mut()));
    assert_eq!(b.focus, Some(0));
    assert!(b.key(VK_F6, null_mut()));
    assert_eq!(b.focus, None);
    click(&mut b, Target::Undo);
    assert_eq!((b.grid, b.selected), (0, 0));
    assert!(!b.changed());
}

#[test]
fn reload_and_import_preserve_drafts_by_file_and_refresh_preview() {
    let mut b = browser(2);
    click(&mut b, Target::Scene(1));
    let span = b.projects[1].draft.len() - 1;
    click(&mut b, Target::Prop(span));
    let old_key = b.thumbnail_key();
    let scene = |i| {
        let mut s = wallpaper::sample().named(format!("Фото {i}"));
        s.active = i == 1;
        s.title = "Одинаковое название".into();
        s
    };
    for reply in [
        Reply::Library(vec![scene(1), scene(3), scene(2)]),
        Reply::Imported(vec![scene(1), scene(4), scene(2), scene(3)], 1),
    ] {
        let imported = matches!(reply, Reply::Imported(..));
        let (tx, rx) = mpsc::channel();
        b.pending = Some(rx);
        assert!(tx.send(Ok(reply)).is_ok());
        assert!(b.poll());
        assert_ne!(b.thumbnail_key(), old_key);
        assert_eq!(b.selected, if imported { 1 } else { 2 });
        assert!(!b.projects[1].edited());
        assert_eq!(b.projects[2].draft[span], Value::Switch(true));
        assert!(b.projects[2].edited());
    }
}

#[test]
fn span_is_visible_on_first_page_and_can_be_reverted() {
    let mut b = browser(1);
    let last = b.projects[0].draft.len() - 1;
    assert!(last < ROWS);
    let (x, y) = center(Target::Prop(last));
    assert_eq!(b.target(x, y), Some(Target::Prop(last)));
    assert_eq!(b.projects[0].draft[last], Value::Switch(false));
    click(&mut b, Target::Prop(last));
    assert_eq!(b.projects[0].draft[last], Value::Switch(true));
    click(&mut b, Target::Undo);
    assert_eq!(b.projects[0].draft[last], Value::Switch(false));
}
#[test]
fn drafts_follow_each_photo_and_undo_restores_the_original() {
    let mut b = browser(2);
    let toggle = b.projects[0]
        .draft
        .iter()
        .position(|v| matches!(v, Value::Switch(_)))
        .unwrap();
    let original = b.projects[1].draft.clone();
    click(&mut b, Target::Scene(1));
    click(&mut b, Target::Prop(toggle));
    assert_ne!(b.projects[1].draft, original);
    assert!(!b.projects[0].edited());
    click(&mut b, Target::Scene(0));
    assert!(!b.changed());
    click(&mut b, Target::Scene(1));
    assert!(b.projects[1].edited());
    click(&mut b, Target::Undo);
    assert_eq!(b.projects[1].draft, original);
    assert_eq!(b.selected, 0);
    assert!(!b.changed());
}

#[test]
fn loading_blocks_click_drag_and_keyboard_until_the_reply() {
    let mut b = browser(2);
    let (tx, rx) = mpsc::channel();
    b.pending = Some(rx);
    assert!(!b.poll());
    for target in [Target::Prop(0), Target::Scene(1), Target::Apply] {
        let (x, y) = center(target);
        assert!(b.target(x, y).is_none());
        assert!(!b.down(x, y));
        b.click(x, y, null_mut());
    }
    for key in [VK_RIGHT, VK_UP, VK_RETURN, VK_F5] {
        assert!(b.key(key, null_mut()));
    }
    assert!(b.focus.is_none() && b.drag.is_none());
    assert_eq!(b.selected, 0);
    assert!(!b.changed());
    assert!(tx.send(Err("Нет изображения".into())).is_ok());
    assert!(b.poll());
    assert!(b.pending.is_none());
    click(&mut b, Target::Scene(1));
    assert_eq!(b.selected, 1);
}

#[test]
#[ignore = "renders the installed local gallery using Windows fonts"]
fn local_preview() {
    let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    assert!(dir.is_dir());
    let s = Settings::new(Rect::new(0, 0, 1920, 1080));
    let f = Fonts::load().unwrap();
    let mut v = View::new(&s);
    v.select(TAB);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        v.wallpapers.poll();
        if v.wallpapers.pending.is_none() {
            break;
        }
        let wait = deadline.saturating_duration_since(Instant::now());
        assert!(!wait.is_zero(), "gallery still loading after 8 s");
        std::thread::sleep(wait.min(Duration::from_millis(10)));
    }
    assert!(!v.wallpapers.projects.is_empty(), "{}", v.wallpapers.status);
    assert!(v.wallpapers.animate(false));
    let image = v.draw(&s, &f, &rows_for(TAB, &s, 1, 0));
    assert_eq!((image.width(), image.height()), (W as u32, H as u32));
    image.save_png(dir.join("wallpapers.png")).unwrap();
}
