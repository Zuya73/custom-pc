//! A folder theme is self-contained. No registry entries, global cache resets,
//! shell extensions, or editing of someone else's desktop.ini.
use crate::draw::Ink;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use tiny_skia::{
    Color, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode, Transform,
};
use windows_sys::Win32::{
    Storage::FileSystem::*,
    UI::{
        Shell::{SHChangeNotify, SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_PATHW},
        WindowsAndMessaging::*,
    },
};
const ICON: &str = "NeonTokyo.folder.ico";
const INI: &str = "desktop.ini";
const MARKER: &str = "; Neon Tokyo folder 1 ";
const FOREIGN: &str = "Папка уже оформлена или файлы изменены. Ничего не заменено.";

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
fn paint_icon(size: u32, colors: [Ink; 3]) -> Option<Pixmap> {
    let mut image = Pixmap::new(size, size)?;
    let t = Transform::from_scale(size as f32 / 64., size as f32 / 64.);
    let [a, b, c] = colors.map(|[r, g, b, _]| Color::from_rgba8(r, g, b, 255));
    let gradient = |stops: [Color; 3]| {
        let shader = LinearGradient::new(
            Point::from_xy(5., 11.),
            Point::from_xy(56., 58.),
            stops
                .into_iter()
                .enumerate()
                .map(|(i, color)| GradientStop::new(i as f32 * 0.5, color))
                .collect(),
            SpreadMode::Pad,
            Transform::identity(),
        )?;
        Some(Paint {
            shader,
            ..Default::default()
        })
    };
    let mut back = PathBuilder::new();
    back.move_to(4., 49.);
    back.line_to(4., 15.);
    back.quad_to(4., 9., 10., 9.);
    back.line_to(24., 9.);
    back.cubic_to(29., 9., 29., 16., 35., 16.);
    back.line_to(54., 16.);
    back.quad_to(60., 16., 60., 22.);
    back.line_to(60., 49.);
    back.quad_to(60., 55., 54., 55.);
    back.line_to(10., 55.);
    back.quad_to(4., 55., 4., 49.);
    back.close();
    crate::draw::fill(&mut image, &back.finish()?, &gradient([a, b, c])?, t);
    let mut front = PathBuilder::new();
    front.move_to(4., 30.);
    front.quad_to(4., 25., 10., 25.);
    front.line_to(54., 25.);
    front.quad_to(60., 25., 60., 30.);
    front.line_to(60., 49.);
    front.quad_to(60., 55., 54., 55.);
    front.line_to(10., 55.);
    front.quad_to(4., 55., 4., 49.);
    front.close();
    let front = front.finish()?;
    let mut dark = Paint::default();
    dark.set_color_rgba8(16, 12, 31, 224);
    crate::draw::fill(&mut image, &front, &dark, t);
    crate::draw::line(&mut image, &front, &gradient([a, b, c])?, 2., t);
    let mut bolt = PathBuilder::new();
    bolt.move_to(18., 46.);
    bolt.line_to(25., 34.);
    bolt.line_to(31., 34.);
    bolt.line_to(35., 42.);
    bolt.line_to(40., 34.);
    bolt.line_to(46., 34.);
    bolt.line_to(39., 46.);
    bolt.line_to(33., 46.);
    bolt.line_to(29., 38.);
    bolt.line_to(24., 46.);
    bolt.close();
    crate::draw::fill(&mut image, &bolt.finish()?, &gradient([a, b, c])?, t);
    Some(image)
}
fn icon(colors: [Ink; 3]) -> Option<Vec<u8>> {
    const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let mut out = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut payload = Vec::new();
    for size in SIZES {
        let png = paint_icon(size, colors)?.encode_png().ok()?;
        out.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&((6 + 16 * SIZES.len() + payload.len()) as u32).to_le_bytes());
        payload.extend(png);
    }
    out.extend(payload);
    Some(out)
}
fn descriptor(colors: [Ink; 3], readonly: bool) -> Vec<u8> {
    let rgb: String = colors
        .iter()
        .flat_map(|c| &c[..3])
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("\u{feff}{MARKER}{}{rgb}\r\n[.ShellClassInfo]\r\nIconFile={ICON}\r\nIconIndex=0\r\nIconResource={ICON},0\r\n",u8::from(readonly))
        .encode_utf16().flat_map(u16::to_le_bytes).collect()
}
fn parse(bytes: &[u8]) -> Option<([Ink; 3], bool)> {
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect::<Vec<_>>();
    let text = String::from_utf16(&units).ok()?;
    let meta = text
        .lines()
        .next()?
        .strip_prefix('\u{feff}')?
        .strip_prefix(MARKER)?;
    if meta.len() != 19 || !meta.is_ascii() {
        return None;
    }
    let readonly = meta.starts_with('1');
    let mut colors = [[255; 4]; 3];
    for i in 0..9 {
        colors[i / 3][i % 3] = u8::from_str_radix(&meta[1 + i * 2..3 + i * 2], 16).ok()?;
    }
    (descriptor(colors, readonly) == bytes).then_some((colors, readonly))
}
fn safe(dir: &Path) -> bool {
    let Some(root) = dir.ancestors().find(|p| p.parent().is_none()) else {
        return false;
    };
    if root == dir || !dir.is_absolute() || unsafe { GetDriveTypeW(wide(root).as_ptr()) } != 3 {
        return false;
    }
    if dir.ancestors().any(|p| {
        fs::symlink_metadata(p).map_or(true, |m| {
            m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        })
    }) {
        return false;
    }
    let Ok(real) = dir.canonicalize() else {
        return false;
    };
    let real = PathBuf::from(real.to_string_lossy().to_lowercase());
    for name in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "USERPROFILE",
        "PUBLIC",
    ] {
        if let Some(p) = std::env::var_os(name).and_then(|v| Path::new(&v).canonicalize().ok()) {
            let protected = PathBuf::from(p.to_string_lossy().to_lowercase());
            if real == protected
                || (!matches!(name, "USERPROFILE" | "PUBLIC") && real.starts_with(&protected))
            {
                return false;
            }
        }
    }
    !real.components().any(|c| {
        matches!(
            c.as_os_str().to_str(),
            Some(
                "system volume information"
                    | "$recycle.bin"
                    | "recovery"
                    | "boot"
                    | "windows"
                    | "program files"
                    | "program files (x86)"
                    | "programdata"
            )
        )
    }) && fs::metadata(dir)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_SYSTEM == 0)
}

fn attrs(path: &Path, add: u32, clear: u32) -> io::Result<()> {
    let old = fs::metadata(path)?.file_attributes();
    let next = ((old | add) & !clear) & !FILE_ATTRIBUTE_NORMAL;
    if unsafe { SetFileAttributesW(wide(path).as_ptr(), next) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn create(path: &Path, bytes: &[u8], flags: u32) -> io::Result<()> {
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| attrs(path, flags, 0)) {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Apply,
    Remove(bool),
}
fn inspect(dir: &Path) -> Result<Mode, String> {
    if !safe(dir) {
        return Err("Выберите локальную пользовательскую папку без ссылок.".into());
    }
    let ini = dir.join(INI);
    let ico = dir.join(ICON);
    let absent =
        |p: &Path| fs::symlink_metadata(p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    if absent(&ini) && absent(&ico) {
        return Ok(Mode::Apply);
    }
    for (p, max) in [(&ini, 2048), (&ico, 1024 * 1024)] {
        if !fs::symlink_metadata(p).is_ok_and(|m| {
            m.is_file()
                && m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_READONLY)
                    == 0
                && m.len() <= max
        }) {
            return Err(FOREIGN.into());
        }
    }
    let (colors, readonly) = fs::read(ini).ok().and_then(|b| parse(&b)).ok_or(FOREIGN)?;
    let expected = icon(colors).ok_or(FOREIGN)?;
    if !fs::read(ico).is_ok_and(|data| data == expected) {
        return Err(FOREIGN.into());
    }
    Ok(Mode::Remove(readonly))
}
fn change(dir: &Path, mode: Mode, colors: [Ink; 3]) -> Result<String, String> {
    if inspect(dir)? != mode {
        return Err(FOREIGN.into());
    }
    let ini = dir.join(INI);
    let ico = dir.join(ICON);
    let fail = |e: io::Error| format!("Не удалось изменить значок папки: {e}");
    match mode {
        Mode::Apply => {
            let readonly = fs::metadata(dir).map_err(fail)?.permissions().readonly();
            let bytes = icon(colors).ok_or("Не удалось создать значок")?;
            create(&ico, &bytes, FILE_ATTRIBUTE_HIDDEN).map_err(fail)?;
            if let Err(e) = create(
                &ini,
                &descriptor(colors, readonly),
                FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
            ) {
                let _ = fs::remove_file(&ico);
                return Err(fail(e));
            }
            if let Err(e) = attrs(dir, FILE_ATTRIBUTE_READONLY, 0) {
                let _ = fs::remove_file(ini);
                let _ = fs::remove_file(ico);
                return Err(fail(e));
            }
            Ok("Значок Neon применён".into())
        }
        Mode::Remove(readonly) => {
            let saved = fs::read(&ini).map_err(fail)?;
            fs::remove_file(&ini).map_err(fail)?;
            if let Err(e) = fs::remove_file(ico) {
                let _ = create(&ini, &saved, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM);
                return Err(fail(e));
            }
            if !readonly {
                attrs(dir, 0, FILE_ATTRIBUTE_READONLY).map_err(fail)?;
            }
            Ok("Значок Neon снят".into())
        }
    }
}

pub fn choose(colors: [Ink; 3]) -> Result<String, String> {
    let Some(dir) = crate::launcher::pick_dir() else {
        return Ok("Выбор папки отменён".into());
    };
    let mode = inspect(&dir)?;
    let action=match mode{
        Mode::Apply=>"Создать в этой папке скрытые desktop.ini и NeonTokyo.folder.ico и установить значок Neon?",
        Mode::Remove(_)=>"Снять значок Neon и удалить созданные Neon файлы desktop.ini и NeonTokyo.folder.ico?"
    };
    let message = crate::layer::wide(&format!("{action}\n\n{}", dir.display()));
    if unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            windows_sys::core::w!("Neon Tokyo"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    } != IDYES
    {
        return Ok("Изменения отменены".into());
    }
    let status = change(&dir, mode, colors)?;
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM as i32,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            wide(&dir).as_ptr().cast(),
            std::ptr::null(),
        );
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_unicode_folder_roundtrip_and_foreign_ini() {
        let dir = std::env::temp_dir().join(format!(
            "Neon-значок-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let colors = [crate::draw::ICE, crate::draw::LILAC, crate::draw::PINK];
        let ini = dir.join(INI);
        let ico = dir.join(ICON);
        fs::write(&ini, b"foreign").unwrap();
        assert!(change(&dir, Mode::Apply, colors).is_err());
        assert_eq!(fs::read(&ini).unwrap(), b"foreign");
        fs::remove_file(&ini).unwrap();
        change(&dir, Mode::Apply, colors).unwrap();
        assert_eq!(inspect(&dir).unwrap(), Mode::Remove(false));
        let original = fs::read(&ico).unwrap();
        assert_eq!(original[..6], [0, 0, 1, 0, 7, 0]);
        OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&ico)
            .unwrap()
            .write_all(b"modified")
            .unwrap();
        assert!(change(&dir, Mode::Remove(false), colors).is_err());
        OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&ico)
            .unwrap()
            .write_all(&original)
            .unwrap();
        change(&dir, Mode::Remove(false), colors).unwrap();
        assert!(!ini.exists() && !ico.exists());
        assert!(!dir.metadata().unwrap().permissions().readonly());
        fs::remove_dir(&dir).unwrap();
    }
}
