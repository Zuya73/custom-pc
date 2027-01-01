use super::*;
#[test]
fn old_profiles_default_to_separate_screens_and_span_is_opt_in() {
    let mut json = serde_json::to_value(Style::default()).unwrap();
    json.as_object_mut().unwrap().remove("span");
    let style: Style = serde_json::from_value(json).unwrap();
    assert!(!style.span);
    let mut controls = style
        .controls()
        .into_iter()
        .map(|c| c.value)
        .collect::<Vec<_>>();
    *controls.last_mut().unwrap() = Value::Switch(true);
    let span = Style::read(&controls).unwrap();
    assert_eq!(
        span,
        Style {
            span: true,
            ..style
        }
    );
    assert_eq!(
        serde_json::from_slice::<Style>(&serde_json::to_vec(&span).unwrap()).unwrap(),
        span
    );
}
#[test]
fn preset_and_safe_names() {
    let scene = sample();
    let mut v: Vec<_> = scene.controls.into_iter().map(|c| c.value).collect();
    assert_eq!(Style::read(&v), Some(Style::default()));
    v[0] = Value::Number {
        current: f64::NAN,
        min: 0.,
        max: 100.,
        step: 0.1,
    };
    assert!(Style::read(&v).is_none());
    for name in ["..", r"..\other.jpg", r"C:\a.jpg", "x:y.jpg", ""] {
        assert!(Profile {
            file: name.into(),
            ..Default::default()
        }
        .path()
        .is_none());
    }
}

#[test]
#[ignore = "local gallery and desktop renderer"]
fn local_render() {
    let first = library().unwrap().remove(0);
    let source = catalog::decode(&first.path, 5120).unwrap();
    let style = Style::default();
    let mut effects = effects::Effects::new(&source, 2560, 1440).unwrap();
    let start = std::time::Instant::now();
    for i in 0..120 {
        std::hint::black_box(effects.frame(&style, i as f32 / 30.));
    }
    eprintln!("120 frames at 2560x1440: {:?}", start.elapsed());
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        effects
            .frame(&style, 4.)
            .save_png(PathBuf::from(dir).join("desktop.png"))
            .unwrap();
    }
}

#[test]
#[ignore = "isolated wallpaper integration, requires a Windows desktop and a disposable gallery"]
fn desktop_roundtrip() {
    if std::env::var("NEON_WALLPAPER_TEST").as_deref() != Ok("isolated") {
        return;
    }
    let root = crate::config::folder();
    assert!(root.parent().unwrap().ends_with("neon-wallpaper-test"));
    let session = start().unwrap();
    let scene = library().unwrap().remove(0);
    let mut values: Vec<_> = scene.controls.iter().map(|c| c.value.clone()).collect();
    apply(&scene, &values).unwrap();
    assert!(running() && !paused());
    assert_eq!(current().as_ref(), Some(&scene.path));
    std::thread::sleep(std::time::Duration::from_secs(1));
    playback(false).unwrap();
    assert!(paused() && Profile::load().paused);
    values[7] = Value::Switch(true);
    apply(&scene, &values).unwrap();
    assert!(paused() && Profile::load().paused && Profile::load().style.span);
    playback(true).unwrap();
    assert!(!paused());
    values[5] = Value::Color([14, 57, 79]);
    apply(&scene, &values).unwrap();
    assert_eq!(Profile::load().style.color, [14, 57, 79]);
    disable().unwrap();
    assert!(!running() && !Profile::load().enabled);
    let values: Vec<_> = Style::default()
        .controls()
        .into_iter()
        .map(|c| c.value)
        .collect();
    apply(&scene, &values).unwrap();
    assert!(running());
    drop(session);
    assert!(!running() && Profile::load().enabled);
}
