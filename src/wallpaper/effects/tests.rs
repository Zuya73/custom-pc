use super::*;

fn plain() -> Style {
    Style {
        speed: 100,
        auto_pause: true,
        span: false,
        rain: 0,
        glow: 0,
        reflections: 0,
        color: [232, 112, 255],
        brightness: 100,
    }
}
fn source() -> Pixmap {
    let mut image = Pixmap::new(192, 108).unwrap();
    for (i, p) in image
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let x = i % 192;
        let y = i / 192;
        *p = if (25..80).contains(&y) && x % 33 < 7 {
            [244, 65, 194, 255]
        } else {
            [34, 19, 45, 255]
        };
    }
    image
}

#[test]
fn disabling_effects_restores_the_original() {
    let image = source();
    let mut fx = Effects::new(&image, 192, 108).unwrap();
    let mut s = plain();
    assert_eq!(fx.frame(&s, 0.).data(), image.data());
    s.brightness = 50;
    assert_eq!(&fx.frame(&s, 1.).data()[..4], &[17, 10, 23, 255]);
    assert_eq!(fx.frame(&plain(), 10.).data(), image.data());
    assert!(Effects::new(&image, 0, 100).is_none());
    assert!(Effects::new(&image, u32::MAX, u32::MAX).is_none());
}

#[test]
fn effects_are_independent_and_repeatable() {
    let image = source();
    let mut fx = Effects::new(&image, 192, 108).unwrap();
    let mut s = plain();
    for i in 0..3 {
        s.rain = if i == 0 { 100 } else { 0 };
        s.glow = if i == 1 { 100 } else { 0 };
        s.reflections = if i == 2 { 100 } else { 0 };
        let first = fx.frame(&s, 0.2).clone();
        assert_ne!(first.data(), fx.frame(&s, 0.86).data(), "effect {i}");
        assert_eq!(first.data(), fx.frame(&s, 0.2).data());
        assert!(first.pixels().iter().all(|p| p.alpha() == 255));
        if i == 2 {
            let top = 192 * 4 * (108 - 108 / 5);
            assert_eq!(first.data()[..top], image.data()[..top]);
        }
    }
}

#[test]
fn desktop_bgrx_matches_preview_pixel_for_pixel() {
    let image = source();
    let mut preview = Effects::new(&image, 191, 107).unwrap();
    for light in [100, 30, 130] {
        let s = Style {
            brightness: light,
            color: [15, 73, 247],
            ..Style::default()
        };
        let mut desktop = Effects::desktop(&image, 191, 107, light).unwrap();
        assert!(desktop.source.is_none());
        for t in [0., 0.63, 847.] {
            let rgba = preview.frame(&s, t).data().as_chunks::<4>().0;
            let bgra = desktop.frame(&s, t).data().as_chunks::<4>().0;
            for (&[r, g, b, a], native) in rgba.iter().zip(bgra) {
                assert_eq!(*native, [b, g, r, a]);
            }
        }
    }
}

#[test]
fn odd_and_single_pixel_dimensions() {
    let image = source();
    let s = Style {
        rain: 100,
        glow: 100,
        reflections: 100,
        ..plain()
    };
    for (w, h) in [(1, 1), (3, 47), (79, 21), (127, 65)] {
        let mut fx = Effects::new(&image, w, h).unwrap();
        for t in [0., 1.4, 12345.] {
            assert_eq!(fx.frame(&s, t).data().len(), (w * h * 4) as usize);
        }
    }
}

#[test]
#[ignore = "local CPU timing without presentation"]
fn benchmark_1440p() {
    let mut fx = Effects::new(&source(), 2560, 1440).unwrap();
    let s = Style {
        rain: 100,
        glow: 100,
        reflections: 100,
        ..plain()
    };
    let mut times = Vec::new();
    for n in 0..120 {
        let start = std::time::Instant::now();
        std::hint::black_box(fx.frame(&s, n as f32 / 30.));
        times.push(start.elapsed());
    }
    times.sort();
    println!("2560x1440 median {:?}, p95 {:?}", times[60], times[114]);
}
