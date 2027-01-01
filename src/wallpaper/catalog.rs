//! Local still images only. Decoding and imports run on a worker thread.
use super::Scene;
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
};
use tiny_skia::Pixmap;
use windows::Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    Graphics::Imaging::*,
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    },
    System::Com::*,
};

const MAX_FILE: u64 = 48 * 1024 * 1024;
const MAX_SCENES: usize = 60;
const PREVIEW_SIZE: u32 = 512;

fn folder() -> PathBuf {
    crate::config::folder().join("Wallpapers")
}

// Paths from the native picker still need validation (UNC, devices, ADS or
// junctions are not ordinary local photographs).
fn local(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        && path.components().skip(2).all(|c| {
            let Component::Normal(part) = c else {
                return false;
            };
            part.to_str().is_some_and(|s| {
                let base = s
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .trim_end()
                    .to_ascii_uppercase();
                !matches!(
                    base.as_str(),
                    "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
                ) && !(matches!(base.get(..3), Some("LPT" | "COM"))
                    && base.len() == 4
                    && base.as_bytes()[3].is_ascii_digit())
                    && !s.ends_with(['.', ' '])
                    && !s.contains([':', '"', '*', '?', '<', '>', '|'])
                    && !s.chars().any(char::is_control)
            })
        })
}

fn directory(path: &Path, create: bool) -> bool {
    if !local(path) {
        return false;
    }
    for dir in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if create && !dir.exists() && fs::create_dir(dir).is_err() && !dir.exists() {
            return false;
        }
        if !fs::symlink_metadata(dir)
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
        {
            return false;
        }
    }
    true
}

fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(ext.as_str(), "jpeg" | "jpg" | "png" | "webp").then_some(ext)
}

fn signature(ext: &str, b: &[u8]) -> bool {
    match ext {
        "jpeg" | "jpg" => b.starts_with(b"\xff\xd8\xff"),
        "png" => b.starts_with(b"\x89PNG\r\n\x1a\n"),
        "webp" => b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"),
        _ => false,
    }
}

// Read and validate once. WIC and the gallery import use the same bytes,
// even if a different file is subsequently placed at the chosen path.
fn image_bytes(path: &Path) -> Option<Vec<u8>> {
    let ext = extension(path)?;
    if !local(path) || !directory(path.parent()?, false) {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        || !(12..=MAX_FILE).contains(&meta.len())
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == meta.len() && signature(&ext, &bytes)).then_some(bytes)
}

struct Com(bool);
impl Com {
    fn enter() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // A caller may already be in an STA. In that case it owns COM's lifetime.
        if hr == RPC_E_CHANGED_MODE {
            Some(Self(false))
        } else {
            hr.ok().ok().map(|_| Self(true))
        }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn scaled(w: u32, h: u32, max: u32) -> Option<(u32, u32)> {
    if w == 0 || h == 0 || max == 0 || w > 16384 || h > 16384 || w * h > 100_000_000 {
        return None;
    }
    let scale = (max.min(8192) as f64 / w.max(h) as f64).min(1.);
    Some((
        (w as f64 * scale).round().max(1.) as u32,
        (h as f64 * scale).round().max(1.) as u32,
    ))
}

fn render(bytes: &[u8], max: u32) -> Option<Pixmap> {
    let _com = Com::enter()?;
    // The WIC stream references bytes directly. All COM objects are local and
    // dropped while the backing data and the owning apartment are still alive.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let source = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height).ok()?;
        let (w, h) = scaled(width, height, max)?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&source, w, h, WICBitmapInterpolationModeFant)
            .ok()?;
        let cv = factory.CreateFormatConverter().ok()?;
        cv.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut out = Pixmap::new(w, h)?;
        cv.CopyPixels(std::ptr::null(), w * 4, out.data_mut())
            .ok()?;
        Some(out)
    }
}

pub(super) fn decode(path: &Path, max: u32) -> Option<Pixmap> {
    render(&image_bytes(path)?, max)
}

// Prioritize the saved profile and an explicitly picked photo before both
// bounded filters. Either path may predate the 60 newest photos.
fn priority(path: &Path, saved: Option<&Path>, imported: Option<&Path>) -> u8 {
    if Some(path) == saved {
        2
    } else {
        u8::from(Some(path) == imported)
    }
}

pub(super) fn library(saved: Option<&Path>, imported: Option<&Path>) -> Result<Vec<Scene>, String> {
    let root = folder();
    if local(&root) && !root.exists() {
        return Ok(Vec::new());
    }
    if !directory(&root, false) {
        return Err("Папка обоев недоступна".into());
    }
    // Keep only recent candidates in memory. Allow some extra candidates so
    // malformed files do not immediately displace usable photos from the grid.
    let mut files = BinaryHeap::new();
    for entry in fs::read_dir(root)
        .map_err(|_| "Не удалось открыть папку обоев")?
        .flatten()
    {
        let path = entry.path();
        if extension(&path).is_none() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file()
            && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
            && (12..=MAX_FILE).contains(&meta.len())
        {
            files.push(Reverse((
                priority(&path, saved, imported),
                meta.last_write_time(),
                path,
            )));
            if files.len() > MAX_SCENES * 2 {
                files.pop();
            }
        }
    }
    let mut scenes = Vec::new();
    for Reverse((_, _, path)) in files.into_sorted_vec() {
        let Some(preview) = decode(&path, PREVIEW_SIZE) else {
            continue;
        };
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        scenes.push(Scene {
            title: name.to_owned(),
            preview: Some(preview),
            path,
            active: false,
            controls: vec![],
        });
        if scenes.len() == MAX_SCENES {
            break;
        }
    }
    Ok(scenes)
}

pub(super) fn import(path: &Path) -> Result<PathBuf, String> {
    import_into(path, &folder())
}

fn import_into(path: &Path, root: &Path) -> Result<PathBuf, String> {
    let bytes = image_bytes(path).ok_or("Выберите локальный JPG, PNG или WebP до 48 МБ")?;
    render(&bytes, PREVIEW_SIZE)
        .ok_or("Не удалось прочитать изображение. Проверьте формат и размер")?;
    if !directory(root, true) {
        return Err("Не удалось открыть папку обоев".into());
    }
    if path.parent() == Some(root) {
        return Ok(path.to_owned());
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Некорректное имя файла")?;
    let ext = extension(path).ok_or("Формат обоев не поддерживается")?;
    for n in 1..=999 {
        let dest = root.join(if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({n}).{ext}")
        });
        let mut output = match OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(&dest)
        {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("Не удалось создать файл в папке обоев".into()),
        };
        if output
            .write_all(&bytes)
            .and_then(|_| output.sync_all())
            .is_err()
        {
            drop(output);
            let _ = fs::remove_file(dest);
            return Err("Не удалось сохранить обои. Проверьте место на диске".into());
        }
        return Ok(dest);
    }
    Err("Слишком много обоев с таким именем".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn older_saved_and_explicitly_picked_photos_survive_gallery_limits() {
        let saved = Path::new("saved.png");
        let picked = Path::new("picked.png");
        let mut files = BinaryHeap::new();
        for i in 0..MAX_SCENES * 3 {
            let path = match i {
                0 => saved.to_owned(),
                1 => picked.to_owned(),
                _ => PathBuf::from(format!("{i}.png")),
            };
            files.push(Reverse((
                priority(&path, Some(saved), Some(picked)),
                i,
                path,
            )));
            if files.len() > MAX_SCENES * 2 {
                files.pop();
            }
        }
        let photos: Vec<_> = files
            .into_sorted_vec()
            .into_iter()
            .take(MAX_SCENES)
            .map(|Reverse((_, _, path))| path)
            .collect();
        assert_eq!(photos[0], saved);
        assert_eq!(photos[1], picked);
        assert_eq!(
            photos[2],
            PathBuf::from(format!("{}.png", MAX_SCENES * 3 - 1))
        );
    }
    #[test]
    fn rejects_nonlocal_and_disguised_files() {
        for p in [
            r"..\file.png",
            r"\\host\photo.png",
            r"C:\a\..\b.jpg",
            r"C:\img.jpg:alt.png",
            r"C:\NUL.jpg",
            r"C:\foo\COM1.png",
        ] {
            assert!(!local(Path::new(p)));
        }
        assert!(local(Path::new(r"C:\Images\Ночной город.png")));
        assert!(extension(Path::new("x.jpg.exe")).is_none());
        assert!(signature("webp", b"RIFF1234WEBP"));
        assert!(!signature("webp", b"RIFF1234WAVE"));
        assert!(!signature("jpg", b"not an image"));
    }
    #[test]
    fn fit_limits_without_distortion() {
        assert_eq!(scaled(2560, 1440, 512), Some((512, 288)));
        assert_eq!(scaled(1440, 2560, 512), Some((288, 512)));
        assert_eq!(scaled(64, 32, 512), Some((64, 32)));
        assert_eq!(scaled(1, 16384, 512), Some((1, 512)));
        assert_eq!(scaled(0, 20, 512), None);
        assert_eq!(scaled(12800, 12800, 512), None);
        assert_eq!(scaled(u32::MAX, 20, 512), None);
    }
    #[test]
    fn existing_image_is_never_replaced() {
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp = std::env::temp_dir().join(format!("neon-gallery-{}-{id}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let gallery = temp.join("gallery");
        fs::create_dir(&gallery).unwrap();
        let src = temp.join("night.png");
        let original = gallery.join("night.png");
        let copy = gallery.join("night (2).png");
        fs::write(&original, b"original").unwrap();
        fs::write(&src, b"not a PNG").unwrap();
        assert!(import_into(&src, &gallery).is_err());
        assert!(!copy.exists());
        let png = Pixmap::new(8, 4).unwrap().encode_png().unwrap();
        fs::write(&src, &png).unwrap();
        import_into(&src, &gallery).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), png);
        assert_eq!(fs::read(&original).unwrap(), b"original");
        for file in [copy, original, src] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(gallery).unwrap();
        fs::remove_dir(temp).unwrap();
    }

    #[test]
    #[ignore = "read-only decode of the local Wallpapers gallery"]
    fn local_decode() {
        let scenes = library(None, None).unwrap();
        assert!(!scenes.is_empty() && scenes.len() <= MAX_SCENES);
        for scene in &scenes {
            let preview = scene.preview.as_ref().unwrap();
            assert!(preview.width().max(preview.height()) <= PREVIEW_SIZE);
        }
        let large = decode(&scenes[0].path, 2560).unwrap();
        assert!(large.width().max(large.height()) <= 2560);
        println!(
            "{} backgrounds, first {} x {}",
            scenes.len(),
            large.width(),
            large.height()
        );
    }
}
