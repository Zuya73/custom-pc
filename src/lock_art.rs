//! Procedural lock-screen artwork generated locally in the selected palette.
//! No capture of the desktop and no changes to Wallpaper Engine.
use crate::draw::Ink;
use tiny_skia::{PathBuilder, Pixmap, Transform};
const W: i32 = 2560;
const H: i32 = 1440;
const WATER: i32 = 1040;
struct Rng(u32);
impl Rng {
    fn n(&mut self, limit: i32) -> i32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x % limit as u32) as i32
    }
}
fn mix(a: Ink, b: Ink, k: f32) -> Ink {
    let t = k.clamp(0., 1.);
    let f = |i: usize| (a[i] as f32 * (1. - t) + b[i] as f32 * t).round() as u8;
    [f(0), f(1), f(2), 255]
}
fn rect(b: &mut Pixmap, x: i32, y: i32, w: i32, h: i32, c: Ink) {
    if let Some(r) = tiny_skia::Rect::from_xywh(x as f32, y as f32, w as f32, h as f32) {
        let mut p = tiny_skia::Paint::default();
        p.set_color_rgba8(c[0], c[1], c[2], c[3]);
        b.fill_rect(r, &p, Transform::identity(), None);
    }
}
fn scene([ice, lilac, pink]: [Ink; 3]) -> Pixmap {
    let mut b = Pixmap::new(W as u32, H as u32).unwrap();
    let mut rng = Rng(654315);
    let night = [7, 6, 23, 255];
    let evening = mix(night, lilac, 0.42);
    for y in 0..WATER {
        let t = y as f32 / WATER as f32;
        let sky = mix(night, evening, t * t);
        let moon = mix(mix(ice, [255; 4], 0.7), pink, (y - 245) as f32 / 330.);
        for x in 0..W {
            let dist = ((x - 1810).pow(2) + (y - 535).pow(2)) as f32;
            let hazy = mix(sky, pink, 0.71 / (1. + dist / 98600.));
            let mut c = if dist < 291. * 291. && (y < 475 || (y - 475) % 24 > (y - 475) / 23) {
                moon
            } else {
                hazy
            };
            let grain = rng.n(5) - 2;
            for v in &mut c[..3] {
                *v = (*v as i32 + grain).clamp(0, 255) as u8;
            }
            let i = ((y * W + x) * 4) as usize;
            b.data_mut()[i..i + 4].copy_from_slice(&c);
        }
    }
    for _ in 0..1250 {
        let x = rng.n(W);
        let y = rng.n(720);
        if (x - 1810).pow(2) + (y - 535).pow(2) < 90000 {
            continue;
        }
        let mut c = ice;
        c[3] = (60 + rng.n(166)) as u8;
        let r = 1 + rng.n(2);
        rect(&mut b, x, y, r, r, c);
    }
    for depth in 0..4 {
        let mut x = -65;
        while x < W {
            let w = 22 + depth * 18 + rng.n(49 + depth * 12);
            let base = match depth {
                0 => 760,
                1 => 825,
                2 => 925,
                _ => WATER,
            };
            let mut top = base - 55 - rng.n(115 + depth * 48);
            if depth == 2 && !(700..=2070).contains(&x) {
                top -= rng.n(285);
            }
            if depth == 1 && x % 5 == 0 {
                top -= rng.n(220);
            }
            let body = mix(
                night,
                lilac,
                0.31 - depth as f32 * 0.095 + rng.n(5) as f32 * 0.008,
            );
            let side = mix(body, night, 0.46);
            let neon = [ice, lilac, pink][rng.n(3) as usize];
            rect(&mut b, x, top, w, WATER - top, body);
            rect(&mut b, x, top, w / 3, WATER - top, side);
            if rng.n(3) == 0 {
                let ledge = rng.n(32) + 3;
                rect(&mut b, x + w / 4, top - ledge, w / 2, ledge, body);
                let aerial = ledge + 18 + rng.n(58);
                rect(&mut b, x + w / 2, top - aerial, 2, aerial, body);
                rect(&mut b, x + w / 2 - 1, top - aerial, 4, 3, pink);
            }
            if depth >= 1 {
                let step = 6 + depth * 2;
                for i in 1..(w - 4) / step {
                    for j in 1..(base - top) / step {
                        if rng.n(10) < 4 {
                            let light = mix(
                                body,
                                if rng.n(10) < 2 {
                                    [255, 226, 222, 255]
                                } else {
                                    neon
                                },
                                0.18 + rng.n(8) as f32 * 0.095,
                            );
                            rect(
                                &mut b,
                                x + step * i,
                                top + j * step,
                                step - 4,
                                2 + depth / 2,
                                light,
                            );
                        }
                    }
                }
                if rng.n(3) == 0 {
                    rect(&mut b, x + w / 3, top, w * 2 / 3, 2, neon);
                    rect(&mut b, x + w / 3, top, 3, (base - top) * 2 / 3, neon);
                }
            }
            x += w + rng.n(10);
        }
    }
    // Needle tower on the left third. Alternating bands and side rails.
    for (y, width, high) in [
        (226, 6, 124),
        (337, 38, 86),
        (373, 94, 34),
        (421, 54, 93),
        (490, 124, 39),
        (530, 78, 244),
        (774, 102, 218),
    ] {
        let x = 692 - width / 2;
        rect(&mut b, x, y, width, high, night);
        rect(&mut b, x, y, 2, high, ice);
        rect(&mut b, x + width - 2, y, 2, high, pink);
        if width >= 38 {
            for j in (y + 8..y + high).step_by(10) {
                rect(
                    &mut b,
                    x + 4,
                    j,
                    width - 8,
                    3,
                    mix(lilac, pink, j as f32 / 880.),
                );
            }
        }
    }
    rect(&mut b, 689, 221, 6, 6, pink);
    // A suspension line and illuminated bridge across the bay.
    for p in [1120, 1390] {
        rect(&mut b, p - 4, 790, 8, 238, night);
        rect(&mut b, p - 5, 790, 10, 3, pink);
        for i in -10..=10 {
            let mut path = PathBuilder::new();
            path.move_to(p as f32, 796.);
            path.line_to((p + 13 * i) as f32, 940.);
            crate::draw::line(
                &mut b,
                &path.finish().unwrap(),
                &crate::draw::solid([26, 18, 44, 240]),
                2.,
                Transform::identity(),
            );
        }
    }
    rect(&mut b, 0, 939, W, 12, night);
    for i in 0..W / 9 {
        rect(&mut b, i * 9, 940, 5, 2, ice);
    }
    for i in 0..31 {
        rect(&mut b, i * 86, 951, 11, 89, night);
    }
    for y in WATER..H {
        let d = y - WATER;
        let k = d as f32 / (H - WATER) as f32;
        let offset = rng.n(6 + d / 9) - d / 18;
        let row = (WATER - 1 - d - rng.n(7)).max(0);
        let glow = rng.n(20) as f32 * 0.022 + 0.38;
        let mut dx = 0;
        for x in 0..W {
            if rng.n(24) == 0 {
                dx = rng.n(8 + d / 7) - d / 14;
            }
            let sx = (x + offset + dx).clamp(0, W - 1);
            let k0 = ((row * W + sx) * 4) as usize;
            let sample: Ink = b.data()[k0..k0 + 4].try_into().unwrap();
            let reflected = mix(night, sample, glow * (1. - k * 0.82));
            let i = ((y * W + x) * 4) as usize;
            b.data_mut()[i..i + 4].copy_from_slice(&reflected);
        }
    }
    b
}
pub fn choose(colors: [Ink; 3]) -> Result<String, String> {
    use windows_sys::core::w;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let path = crate::config::folder().join("Neon-Skyline.png");
    let b = scene(colors);
    b.save_png(&path)
        .map_err(|_| "Не удалось сохранить обои".to_string())?;
    // Offer the file for inspection before any change, including Spotlight.
    let prompt=crate::layer::wide(&format!("Установить панораму Neon на экран блокировки?\nЭто заменит выбранное изображение или слайд-шоу. Обои рабочего стола сохранятся.\n\nФайл для просмотра · {}",path.display()));
    if unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            prompt.as_ptr(),
            w!("Neon Tokyo"),
            MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2 | MB_TOPMOST,
        )
    } != IDYES
    {
        return Ok("Панорама сохранена, экран не изменён".to_owned());
    }
    use windows::{Storage::StorageFile, System::UserProfile::LockScreen, Win32::System::WinRT::*};
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|_| "Сервис экрана блокировки недоступен")?;
    let result = StorageFile::GetFileFromPathAsync(&windows::core::HSTRING::from(path.as_os_str()))
        .and_then(|op| op.get())
        .and_then(|f| LockScreen::SetImageFileAsync(&f))
        .and_then(|op| op.get());
    unsafe {
        RoUninitialize();
    }
    if result.is_err() {
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                w!("open"),
                w!("ms-settings:lockscreen"),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
        return Err("Выбери Neon-Skyline.png в настройках Windows".into());
    }
    Ok("Обновлён экран блокировки".into())
}
#[test]
#[ignore = "render a local lock screen preview without changing Windows"]
fn skyline() {
    let b = scene([crate::draw::ICE, crate::draw::LILAC, crate::draw::PINK]);
    assert_eq!((b.width(), b.height()), (2560, 1440));
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        b.save_png(std::path::PathBuf::from(&dir).join("skyline.png"))
            .unwrap();
        let mut preview = Pixmap::new(960, 540).unwrap();
        preview.draw_pixmap(
            0,
            0,
            b.as_ref(),
            &tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bicubic,
                ..Default::default()
            },
            Transform::from_scale(0.375, 0.375),
            None,
        );
        preview
            .save_png(std::path::PathBuf::from(dir).join("skyline-preview.png"))
            .unwrap();
    }
}
