//! Decode the wallpaper project's local thumbnail or Windows' wallpaper cache.
//! The editor never captures the desktop, shortcuts or application windows.
use std::{
    cell::RefCell,
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use windows::Win32::{Foundation::GENERIC_READ, Graphics::Imaging::*, System::Com::*};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{ProcessStatus::K32EnumProcesses, Threading::*},
};
fn engine() -> Option<PathBuf> {
    let mut ids = [0u32; 4096];
    let mut bytes = 0;
    unsafe {
        if K32EnumProcesses(ids.as_mut_ptr(), 16384, &mut bytes) == 0 {
            return None;
        }
        let mut path = [0u16; 2048];
        for id in ids.into_iter().take(bytes as usize / 4) {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
            if process.is_null() {
                continue;
            }
            let mut size = path.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size);
            CloseHandle(process);
            if ok == 0 {
                continue;
            }
            let exe = PathBuf::from(String::from_utf16_lossy(&path[..size as usize]));
            if exe.file_name().is_some_and(|n| {
                n.eq_ignore_ascii_case("wallpaper64.exe")
                    || n.eq_ignore_ascii_case("wallpaper32.exe")
            }) {
                return exe.parent().map(Path::to_owned);
            }
        }
    }
    None
}
fn json(p: &Path) -> Option<serde_json::Value> {
    if fs::metadata(p).ok()?.len() > 8_000_000 {
        return None;
    }
    let bytes = fs::read(p).ok()?;
    serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes)).ok()
}
fn thumbnail(base: &Path) -> Option<PathBuf> {
    let config = json(&base.join("config.json"))?;
    let selected = config.as_object()?.values().find_map(|user| {
        user.pointer("/general/wallpaperconfig/selectedwallpapers")?
            .as_object()
    })?;
    let path = Path::new(
        selected
            .values()
            .find_map(|item| item.get("file")?.as_str())?,
    );
    if !matches!(path.components().next()?,std::path::Component::Prefix(p) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        || !path.is_absolute()
    {
        return None;
    }
    let dir = path.parent()?;
    let project = json(&dir.join("project.json"))?;
    let name = Path::new(project["preview"].as_str()?);
    if name.file_name()? != name.as_os_str()
        || !matches!(
            name.extension()?.to_str()?.to_ascii_lowercase().as_str(),
            "jpg" | "png" | "jpeg" | "gif" | "webp"
        )
    {
        return None;
    }
    Some(dir.join(name))
}
fn decode(file: &Path) -> Option<Pixmap> {
    if fs::metadata(file).ok()?.len() > 48_000_000 {
        return None;
    }
    let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromFilename(
                windows::core::PCWSTR(name.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let source = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 || w * h > 100_000_000 {
            return None;
        }
        let factor = (768. / w as f32).min(512. / h as f32).min(1.);
        let (w, h) = (
            (w as f32 * factor).round() as u32,
            (h as f32 * factor).round() as u32,
        );
        let mut out = Pixmap::new(w, h)?;
        let scale = factory.CreateBitmapScaler().ok()?;
        scale
            .Initialize(&source, w, h, WICBitmapInterpolationModeFant)
            .ok()?;
        let cv = factory.CreateFormatConverter().ok()?;
        cv.Initialize(
            &scale,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        cv.CopyPixels(std::ptr::null(), w * 4, out.data_mut())
            .ok()?;
        Some(out)
    }
}
fn load() -> Option<Pixmap> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
    }
    let result = crate::wallpaper::current()
        .and_then(|p| decode(&p))
        .or_else(|| {
            engine()
                .and_then(|d| thumbnail(&d))
                .and_then(|p| decode(&p))
        })
        .or_else(|| {
            decode(
                &PathBuf::from(std::env::var_os("APPDATA")?)
                    .join(r"Microsoft\Windows\Themes\TranscodedWallpaper"),
            )
        });
    unsafe {
        CoUninitialize();
    }
    result
}
#[derive(Default)]
struct Cache {
    image: Option<Pixmap>,
    rx: Option<mpsc::Receiver<Option<Pixmap>>>,
    at: Option<Instant>,
}
thread_local! {static CACHE:RefCell<Cache>=RefCell::default();}
pub fn poll(enabled: bool) -> bool {
    CACHE.with_borrow_mut(|c| {
        if !enabled {
            *c = Cache::default();
            return false;
        }
        if let Some(rx) = &c.rx {
            match rx.try_recv() {
                Ok(image) => {
                    c.rx = None;
                    c.image = image;
                    return true;
                }
                Err(mpsc::TryRecvError::Disconnected) => c.rx = None,
                _ => {}
            }
        } else if c.at.is_none_or(|a| a.elapsed() > Duration::from_secs(60)) {
            c.at = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("neon-wallpaper-preview".into())
                .spawn(move || {
                    let _ = tx.send(load());
                })
                .is_ok()
            {
                c.rx = Some(rx);
            }
        }
        false
    })
}
pub fn draw(b: &mut Pixmap, r: crate::config::Rect) {
    CACHE.with_borrow(|c| {
        let Some(img) = &c.image else { return };
        let scale = (r.w as f32 / img.width() as f32).max(r.h as f32 / img.height() as f32);
        let t = Transform::from_scale(scale, scale).post_translate(
            (r.x + r.w / 2) as f32 - img.width() as f32 * scale / 2.,
            (r.y + r.h / 2) as f32 - img.height() as f32 * scale / 2.,
        );
        let Some(mut mask) = tiny_skia::Mask::new(b.width(), b.height()) else {
            return;
        };
        mask.fill_path(
            &crate::draw::round(r.x as f32, r.y as f32, r.w as f32, r.h as f32, 6.),
            tiny_skia::FillRule::Winding,
            true,
            Transform::identity(),
        );
        b.draw_pixmap(
            0,
            0,
            img.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                opacity: 0.87,
                ..Default::default()
            },
            t,
            Some(&mask),
        );
    });
}
#[test]
#[ignore]
fn local_thumbnail() {
    if std::env::var_os("NEON_TEST_BACKDROP").is_none() {
        return;
    }
    let p = thumbnail(&engine().unwrap()).unwrap();
    assert!(p.is_file());
    let b = load().unwrap();
    assert!(b.width() <= 768 && b.height() <= 512);
    assert!(b.pixels().iter().any(|p| p.alpha() > 0));
}

pub(crate) fn wallpaper_id() -> Option<String> {
    let p = crate::wallpaper::current().or_else(|| thumbnail(&engine()?))?;
    Some(p.to_string_lossy().to_lowercase())
}
