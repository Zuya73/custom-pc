//! Delayed, click-through desktop preview. No shortcut resolution, recursive
//! enumeration, file thumbnails or persistence of the icon image.
use super::*;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use windows_sys::Win32::Graphics::Gdi::*;

fn single(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "." | "..")
        && !name.ends_with(['.', ' '])
        && !name.contains(['\\', '/', ':', '*', '?', '<', '>', '|', '"'])
        && !name.chars().any(char::is_control)
}
pub(crate) fn local(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir) {
        return false;
    }
    let mut at = PathBuf::from(format!("{}:\\", letter as char));
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(
            layer::wide(&at.to_string_lossy()).as_ptr(),
        )
    } != 3
    {
        return false;
    }
    for part in parts {
        let Component::Normal(name) = part else {
            return false;
        };
        at.push(name);
        let Ok(meta) = at.symlink_metadata() else {
            return false;
        };
        if !allowed(meta.file_attributes()) {
            return false;
        }
    }
    true
}
fn allowed(attributes: u32) -> bool {
    // Reparse points, offline entries and recall-on-open / data-access placeholders.
    attributes & (0x400 | 0x1000 | 0x40000 | 0x400000) == 0
}
fn desktop_path() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        path.map(PathBuf::from)
    }
}
fn children(name: &str) -> Option<Vec<String>> {
    if !single(name) {
        return None;
    }
    let root = desktop_path()?;
    if !local(&root) {
        return None;
    }
    // Select a real entry by its displayed name, never join an arbitrary label.
    let folder = root
        .read_dir()
        .ok()?
        .take(2048)
        .flatten()
        .find(|f| f.file_name() == name)?;
    let dir = folder.path();
    if !local(&dir) || !folder.file_type().ok()?.is_dir() {
        return None;
    }
    let mut rows = Vec::new();
    for file in dir.read_dir().ok()?.take(128).flatten() {
        let Ok(meta) = file.metadata() else { continue };
        if meta.file_attributes() & 6 != 0 || !allowed(meta.file_attributes()) {
            continue;
        }
        let mut title = file.file_name().to_string_lossy().to_string();
        if title.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        if meta.is_dir() {
            title.push_str("  /")
        }
        rows.push(title);
        if rows.len() == 6 {
            break;
        }
    }
    rows.sort();
    Some(rows)
}
fn alias(name: &str) -> Option<String> {
    use std::io::Read;
    let path = crate::config::folder().join("labels.json");
    if !local(&path) {
        return None;
    }
    let mut raw = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(65537)
        .read_to_string(&mut raw)
        .ok()?;
    label(&raw, name)
}
fn label(raw: &str, name: &str) -> Option<String> {
    if raw.len() > 65536 {
        return None;
    }
    let mut aliases: std::collections::BTreeMap<String, String> =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let value = aliases.remove(name)?;
    (!value.trim().is_empty() && !value.chars().any(char::is_control))
        .then(|| value.trim().chars().take(96).collect())
}
// Copy only the icon area from Explorer's own list view client DC. Never use
// a screen DC or fall back to resolving the destination of a shortcut.
fn zoom(h: HWND, r: Rect) -> Option<Pixmap> {
    unsafe {
        if list_view() != h || !layer::visible(h) {
            return None;
        }
        let side = (r.w * 53 / 100).min(r.h * 3 / 4).clamp(16, 96);
        if side > r.w || side + 3 > r.h {
            return None;
        }
        let x = r.x + (r.w - side) / 2;
        let y = r.y + 2;
        for (u, v) in [
            (0, 0),
            (side - 1, 0),
            (0, side - 1),
            (side - 1, side - 1),
            (side / 2, side / 2),
        ] {
            if WindowFromPoint(POINT { x: x + u, y: y + v }) != h {
                return None;
            }
        }
        let mut origin = POINT { x, y };
        if ScreenToClient(h, &mut origin) == 0 {
            return None;
        }
        let mut img = Pixmap::new(side as u32, side as u32)?;
        let mut info: BITMAPINFO = std::mem::zeroed();
        let header = &mut info.bmiHeader;
        header.biSize = std::mem::size_of_val(header) as u32;
        header.biWidth = side;
        header.biHeight = -side;
        header.biBitCount = 32;
        header.biPlanes = 1;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        let src = GetDC(h);
        let mut ok = false;
        if !src.is_null() && !dc.is_null() {
            let old = SelectObject(dc, bmp);
            if !old.is_null()
                && BitBlt(dc, 0, 0, side, side, src, origin.x, origin.y, SRCCOPY) != 0
                && GdiFlush() != 0
            {
                std::ptr::copy_nonoverlapping(
                    bits.cast::<u8>(),
                    img.data_mut().as_mut_ptr(),
                    (side * side * 4) as usize,
                );
                ok = true
            }
            SelectObject(dc, old);
        }
        if !src.is_null() {
            ReleaseDC(h, src);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        DeleteObject(bmp);
        if !ok {
            return None;
        }
        for px in img.data_mut().as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            px[3] = 255;
        }
        Some(img)
    }
}
#[derive(Default)]
struct Content {
    title: String,
    icon: Option<Pixmap>,
    rows: Option<Vec<String>>,
}
fn picture(data: &Content, f: &draw::Fonts) -> Pixmap {
    let rows = data.rows.as_deref().unwrap_or(&[]);
    let header = if data.icon.is_some() { 82 } else { 48 };
    let height = header
        + if data.rows.is_some() {
            rows.len().clamp(1, 5) * 24 + 19
        } else {
            0
        };
    let mut b = Pixmap::new(286, height as u32).unwrap();
    let t = Transform::identity();
    let p = draw::round(3., 3., 280., height as f32 - 6., 15.);
    draw::fill(
        &mut b,
        &p,
        &draw::gradient(
            0.,
            0.,
            120.,
            height as f32,
            &[[40, 22, 57, 250], [16, 11, 30, 253]],
        ),
        t,
    );
    draw::line(&mut b, &p, &draw::edge(286., 0.), 1.4, t);
    let mut left = 19.;
    if let Some(icon) = &data.icon {
        let k = 56. / icon.width() as f32;
        let paint = tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        };
        b.draw_pixmap(
            0,
            0,
            icon.as_ref(),
            &paint,
            Transform::from_scale(k, k).post_translate(15., 13.),
            None,
        );
        left = 84.
    }
    let mut title = |value: &str, x: f32, y: f32, size: f32, ink| {
        let mut width = 0.;
        let mut txt = String::new();
        for ch in value.chars().filter(|v| !v.is_control()) {
            let w = draw::advance(&f.semibold, ch, size);
            if width + w > 252. - x {
                txt.push('…');
                width += draw::advance(&f.semibold, '…', size);
                break;
            }
            width += w;
            txt.push(ch)
        }
        draw::text(
            &mut b,
            &f.semibold,
            &txt,
            (x + width / 2., y),
            size,
            0.,
            ink,
        )
    };
    title(&data.title, left, header as f32 * 0.5, 16., draw::WHITE);
    if data.rows.is_some() {
        if rows.is_empty() {
            title(
                "Нет видимых элементов",
                19.,
                header as f32 + 11.,
                14.,
                draw::LILAC,
            )
        }
        for (i, name) in rows.iter().take(5).enumerate() {
            let line = if i == 4 && rows.len() > 5 {
                "…"
            } else {
                name
            };
            title(
                line,
                22.,
                header as f32 + 11. + i as f32 * 24.,
                14.,
                draw::PALE,
            )
        }
    }
    b
}
#[derive(Default)]
pub(super) struct Peek {
    pane: Option<Layer>,
    target: Option<(Item, bool, bool)>,
    due: Option<Instant>,
    pending: Option<Receiver<(u64, Option<Content>)>>,
    generation: u64,
}
impl Peek {
    pub(super) fn hide(&mut self) {
        if let Some(l) = &mut self.pane {
            l.hide()
        }
        if self.target.take().is_some() {
            self.generation = self.generation.wrapping_add(1)
        }
        self.due = None;
    }
    pub(super) fn fade(&mut self) -> bool {
        self.pane.as_mut().is_some_and(Layer::fade)
    }
    pub(super) fn tick(&mut self, icon: Option<&Item>, list: HWND, c: &Settings, f: &draw::Fonts) {
        let Some(item) = icon.filter(|i| {
            !i.title.is_empty() && (16..512).contains(&i.rect.w) && (16..512).contains(&i.rect.h)
        }) else {
            self.hide();
            return;
        };
        let now = Instant::now();
        if self
            .target
            .as_ref()
            .is_none_or(|(old, z, p)| old != item || *z != c.icon_zoom || *p != c.folder_peek)
        {
            self.hide();
            self.target = Some((item.clone(), c.icon_zoom, c.folder_peek));
            self.due = Some(now + Duration::from_millis(if c.icon_zoom { 340 } else { 550 }));
        }
        if let Some(rx) = &self.pending {
            let result = rx.try_recv();
            if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
                return;
            }
            self.pending = None;
            if let Ok((id, Some(data))) = result {
                if id == self.generation {
                    let img = picture(&data, f);
                    let r = item.rect;
                    let area = layer::work_for(r);
                    let w = img.width() as i32;
                    let x = if r.right() + w + 10 <= area.right() {
                        r.right() + 10
                    } else {
                        r.x - w - 10
                    };
                    let region = Rect::new(x, r.y, w, img.height() as i32).fit(area);
                    let pane = self
                        .pane
                        .get_or_insert_with(|| Layer::new("Neon · Просмотр", false));
                    if pane.upload(region, &img, if c.animations { 24 } else { 255 }) {
                        pane.place(region, HWND_BOTTOM);
                        if c.animations {
                            pane.start_fade()
                        }
                    }
                }
            }
        }
        if self.due.is_some_and(|at| at <= now) {
            self.due = None;
            let (tx, rx) = std::sync::mpsc::channel();
            self.pending = Some(rx);
            let id = self.generation;
            let (item, enlarge, preview) = self.target.clone().unwrap();
            let h = list as usize;
            std::thread::spawn(move || {
                let icon = if enlarge {
                    zoom(h as HWND, item.rect)
                } else {
                    None
                };
                let rows = if preview { children(&item.title) } else { None };
                let data = (enlarge || rows.is_some()).then(|| Content {
                    title: alias(&item.title).unwrap_or(item.title),
                    icon,
                    rows,
                });
                let _ = tx.send((id, data));
            });
        }
    }
}
#[test]
fn rejects_remote_links_and_traversal() {
    for v in [
        "..",
        "..\\x",
        "//host/share",
        "a:b",
        "C:\\Windows",
        "a/b",
        "x.",
    ] {
        assert!(!single(v))
    }
    assert!(!local(Path::new(r"\\example.org\share")));
    assert!(!allowed(0x410));
    assert!(!allowed(0x400000));
    assert_eq!(
        label(r#"{"Game":"Моя игра"}"#, "Game").as_deref(),
        Some("Моя игра")
    );
    assert_eq!(label(r#"{"Game":"\n"}"#, "Game"), None);
}
#[test]
#[ignore = "render simulated preview without accessing Explorer"]
fn preview_card() {
    let f = draw::Fonts::load().unwrap();
    let data = Content {
        title: "Ночная трасса".into(),
        icon: Some(draw::logo()),
        rows: Some(
            ["Доработки", "Neon Tokyo", "Заметки.txt", "Обои RX-7.png"]
                .map(String::from)
                .into(),
        ),
    };
    let pic = picture(&data, &f);
    assert_eq!(pic.width(), 286);
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        pic.save_png(PathBuf::from(dir).join("desktop15.png"))
            .unwrap()
    }
}
