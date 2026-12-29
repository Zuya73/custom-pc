//! User-scoped appearance overrides. Never replace .lnk files or shell resources.
use super::*;
use std::cell::RefCell;
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::UI::Controls::Dialogs::*;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Entry {
    second: bool,
    favorite: bool,
    icon: Option<Vec<u8>>,
}
type Map = std::collections::BTreeMap<PathBuf, Entry>;
type Pick = Receiver<(PathBuf, Option<Pixmap>)>;
thread_local! {
 static STORE:RefCell<Option<Map>>=const{RefCell::new(None)};
 static PICKER:RefCell<Option<Pick>>=const{RefCell::new(None)};
}
fn store_path() -> PathBuf {
    crate::config::folder().join("dock-appearance.json")
}
fn load() -> Map {
    let file = store_path();
    if std::fs::metadata(&file).is_ok_and(|m| m.len() <= 8 * 1024 * 1024) {
        std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    } else {
        Map::new()
    }
}
fn lookup<T: Default>(a: &App, op: impl FnOnce(&Entry) -> T) -> T {
    let Some(path) = a.key() else {
        return T::default();
    };
    STORE.with_borrow_mut(|s| {
        s.get_or_insert_with(load)
            .get(path)
            .map(op)
            .unwrap_or_default()
    })
}
pub fn second(a: &App) -> bool {
    lookup(a, |e| e.second)
}
pub fn favorite(a: &App) -> bool {
    lookup(a, |e| e.favorite)
}
pub(super) fn decorate(apps: &mut [App]) {
    for app in apps {
        if let Some(icon) = lookup(app, |e| decode(e.icon.as_deref()?)) {
            app.icon = Some(icon);
        }
    }
}
fn decode(bytes: &[u8]) -> Option<Pixmap> {
    if bytes.len() != 4096
        || bytes
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[..3].iter().any(|c| *c > p[3]))
    {
        return None;
    }
    let mut b = Pixmap::new(32, 32)?;
    b.data_mut().copy_from_slice(bytes);
    Some(b)
}
fn update(path: PathBuf, op: impl FnOnce(&mut Entry)) -> bool {
    STORE.with_borrow_mut(|s| {
        let mut map = s.get_or_insert_with(load).clone();
        op(map.entry(path).or_default());
        map.retain(|_, e| e.favorite || e.second || e.icon.is_some());
        let dest = store_path();
        let temp = dest.with_extension("tmp");
        let Ok(data) = serde_json::to_vec(&map) else {
            return false;
        };
        if data.len() > 8 * 1024 * 1024
            || std::fs::create_dir_all(crate::config::folder())
                .and_then(|_| std::fs::write(&temp, data))
                .and_then(|_| std::fs::rename(temp, dest))
                .is_err()
        {
            return false;
        }
        *s = Some(map);
        true
    })
}
pub fn place(a: &App, fav: bool) -> Option<PathBuf> {
    let p = a.key()?.clone();
    let already = if fav { favorite(a) } else { second(a) };
    if already
        || update(p.clone(), |e| {
            if fav {
                e.favorite = true
            } else {
                e.second = true
            }
        })
    {
        Some(p)
    } else {
        None
    }
}
pub fn toggle_second(a: &App) -> bool {
    a.key()
        .is_some_and(|p| update(p.clone(), |e| e.second = !e.second))
}
pub unsafe fn append(menu: HMENU, a: &App) {
    if a.pinned() {
        let action = if second(a) {
            "В основной ряд"
        } else {
            "Во второй ряд"
        };
        AppendMenuW(menu, MF_STRING, 20, wide(action).as_ptr());
    }
    let action = if favorite(a) {
        "Убрать из избранного"
    } else {
        "В избранное"
    };
    AppendMenuW(menu, MF_STRING, 21, wide(action).as_ptr());
    AppendMenuW(
        menu,
        MF_STRING,
        22,
        wide("Выбрать значок PNG или ICO…").as_ptr(),
    );
    if lookup(a, |e| e.icon.is_some()) {
        AppendMenuW(
            menu,
            MF_STRING,
            23,
            wide("Вернуть значок приложения").as_ptr(),
        );
    }
}
pub fn action(a: &App, cmd: i32) {
    let Some(key) = a.key().cloned() else { return };
    match cmd {
        20 => {
            toggle_second(a);
        }
        21 => {
            update(key, |e| e.favorite = !e.favorite);
        }
        22 => PICKER.with_borrow_mut(|s| {
            if s.is_some() {
                return;
            }
            let (tx, rx) = mpsc::channel();
            *s = Some(rx);
            std::thread::spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
                    if let Some(path) = choose() {
                        let _ = tx.send((key, parse(&path)));
                    }
                    CoUninitialize();
                }
            });
        }),
        23 => {
            update(key, |e| e.icon = None);
        }
        _ => {}
    }
}
pub fn poll() -> Option<bool> {
    PICKER.with_borrow_mut(|s| {
        let result = s.as_ref()?.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return None;
        }
        *s = None;
        let (key, icon) = result.ok()?;
        Some(icon.is_some_and(|i| update(key, |e| e.icon = Some(i.data().to_vec()))))
    })
}
unsafe fn choose() -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let mut dlg = OPENFILENAMEW {
        lStructSize: mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: windows_sys::core::w!("PNG, ICO\0*.png;*.ico\0"),
        lpstrTitle: windows_sys::core::w!("Значок приложения · Neon"),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        nFilterIndex: 1,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY,
        ..mem::zeroed()
    };
    if GetOpenFileNameW(&mut dlg) == 0 {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsString::from_wide(
        &buf[..buf.iter().position(|v| *v == 0)?],
    )))
}
fn parse(path: &Path) -> Option<Pixmap> {
    if !path.is_absolute() || std::fs::metadata(path).ok()?.len() > 8 * 1024 * 1024 {
        return None;
    }
    let ext = path.extension()?;
    if ext.eq_ignore_ascii_case("ico") {
        unsafe {
            let h = LoadImageW(
                null_mut(),
                wide_path(path).as_ptr(),
                IMAGE_ICON,
                32,
                32,
                LR_LOADFROMFILE,
            ) as HICON;
            if h.is_null() {
                return None;
            }
            let icon = super::icons::render_icon(h);
            DestroyIcon(h);
            return icon;
        }
    }
    if !ext.eq_ignore_ascii_case("png") {
        return None;
    }
    png(&std::fs::read(path).ok()?)
}
fn png(bytes: &[u8]) -> Option<Pixmap> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    for s in [&bytes[16..20], &bytes[20..24]] {
        if !(1..=2048).contains(&u32::from_be_bytes(s.try_into().ok()?)) {
            return None;
        }
    }
    let p = Pixmap::decode_png(bytes).ok()?;
    let k = 32. / p.width().max(p.height()) as f32;
    let mut out = Pixmap::new(32, 32)?;
    out.draw_pixmap(
        0,
        0,
        p.as_ref(),
        &tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        },
        tiny_skia::Transform::from_scale(k, k).post_translate(
            (32. - p.width() as f32 * k) / 2.,
            (32. - p.height() as f32 * k) / 2.,
        ),
        None,
    );
    Some(out)
}
#[test]
fn icon_data_is_validated_and_letterboxed() {
    assert!(decode(&[0; 31]).is_none());
    let mut b = [0u8; 4096];
    b[0] = 255;
    assert!(decode(&b).is_none());
    let mut p = Pixmap::new(64, 32).unwrap();
    p.fill(tiny_skia::Color::WHITE);
    let mut bytes = p.encode_png().unwrap();
    let icon = png(&bytes).unwrap();
    assert_eq!(icon.pixel(0, 0).unwrap().alpha(), 0);
    assert_eq!(icon.pixel(16, 16).unwrap().alpha(), 255);
    bytes[16] = 255;
    assert!(png(&bytes).is_none());
}
