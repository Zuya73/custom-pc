//! Explicitly opened launchers. No background clipboard listener or disk history.
use crate::{
    config::{Rect, Settings},
    draw::{self, Fonts, ICE, LILAC, PALE, PINK, WHITE},
    layer::{self, Layer},
};
use std::{
    collections::{BTreeMap, HashSet},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{channel, Receiver},
};
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use windows::{ApplicationModel::DataTransfer::*, Win32::System::WinRT::*};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};
enum Kind {
    Clip(String),
    Link(PathBuf),
    Group,
}
struct Entry {
    title: String,
    group: String,
    kind: Kind,
    icon: Option<Pixmap>,
}
fn folders() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for id in [CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY] {
        let mut buf = [0u16; 260];
        if unsafe { SHGetFolderPathW(null_mut(), id as i32, null_mut(), 0, buf.as_mut_ptr()) } == 0
        {
            if let Some(len) = buf.iter().position(|v| *v == 0) {
                if len > 0 {
                    paths.push(std::ffi::OsString::from_wide(&buf[..len]).into());
                }
            }
        }
    }
    paths
}
fn gather(dir: &Path, group: Option<&str>, out: &mut BTreeMap<String, Vec<Entry>>) {
    let Ok(files) = dir.read_dir() else { return };
    for f in files.flatten().take(350) {
        let Ok(m) = f.metadata() else { continue };
        if m.file_attributes() & 0x406 != 0 {
            continue;
        }
        let p = f.path();
        if m.is_dir() {
            if group.is_none() {
                gather(&p, Some(&f.file_name().to_string_lossy()), out);
            }
            continue;
        }
        let ext = p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "lnk" | "url") {
            continue;
        }
        let title = p
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let category = group
            .unwrap_or(if ext == "url" {
                "Ссылки и игры"
            } else {
                "Приложения"
            })
            .to_string();
        let row = Entry {
            title,
            group: category.clone(),
            icon: crate::dock_apps::file_icon(&p),
            kind: Kind::Link(p),
        };
        out.entry(category).or_default().push(row);
    }
}
fn shortcuts() -> Vec<Entry> {
    let mut groups = BTreeMap::new();
    for dir in folders() {
        gather(&dir, None, &mut groups);
    }
    let mut out = Vec::new();
    for (name, mut rows) in groups {
        rows.sort_by_cached_key(|e| e.title.to_lowercase());
        out.push(Entry {
            title: format!("{}   ·   {}", name, rows.len()),
            group: name,
            kind: Kind::Group,
            icon: None,
        });
        out.extend(rows);
    }
    out
}
fn history(copy: Option<&str>) -> Result<Vec<Entry>, &'static str> {
    let unavailable = "История Windows недоступна";
    let disabled = "Включите журнал буфера обмена в Windows (Win + V)";
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).map_err(|_| unavailable)?;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    let _guard = Guard;
    if !Clipboard::IsHistoryEnabled().unwrap_or(false) {
        return Err(disabled);
    }
    let result = Clipboard::GetHistoryItemsAsync()
        .and_then(|op| op.get())
        .map_err(|_| unavailable)?;
    if result.Status().ok() != Some(ClipboardHistoryItemsResultStatus::Success) {
        return Err(unavailable);
    }
    let mut rows = Vec::new();
    let format = StandardDataFormats::Text().map_err(|_| unavailable)?;
    for item in result
        .Items()
        .map_err(|_| unavailable)?
        .into_iter()
        .take(25)
    {
        let Ok(id) = item.Id() else { continue };
        let id = id.to_string();
        if let Some(selected) = copy {
            if id == selected {
                return if Clipboard::SetHistoryItemAsContent(&item).ok()
                    == Some(SetHistoryItemAsContentStatus::Success)
                {
                    Ok(rows)
                } else {
                    Err("Не удалось скопировать")
                };
            }
            continue;
        }
        let Ok(content) = item.Content() else {
            continue;
        };
        if !content.Contains(&format).unwrap_or(false) {
            continue;
        }
        let Ok(s) = content.GetTextAsync().and_then(|op| op.get()) else {
            continue;
        };
        let title = String::from_utf16_lossy(&s.as_wide()[..s.len().min(2048)])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !title.is_empty() {
            rows.push(Entry {
                title,
                group: String::new(),
                kind: Kind::Clip(id),
                icon: None,
            });
        }
    }
    if copy.is_some() {
        Err("Запись удалена из истории")
    } else {
        Ok(rows)
    }
}
type ResultRx = Receiver<Result<Vec<Entry>, &'static str>>;
#[derive(Default)]
pub struct Shelf {
    layer: Option<Layer>,
    rect: Rect,
    active: bool,
    clip: bool,
    rows: Vec<Entry>,
    shown: Vec<usize>,
    pinned: HashSet<String>,
    folded: HashSet<String>,
    query: String,
    index: usize,
    fetch: Option<ResultRx>,
    copy: Option<ResultRx>,
    status: &'static str,
    keys: [bool; 2],
    dirty: bool,
}

const PAGE: usize = 7;
impl Shelf {
    pub fn bindings(&mut self, owner: HWND, c: &Settings) {
        for (i, (enable, vk)) in [(c.clipboard_history, VK_V), (c.shortcuts, VK_B)]
            .into_iter()
            .enumerate()
        {
            if self.keys[i] != enable {
                let id = 44 + i as i32;
                unsafe {
                    if enable {
                        self.keys[i] = RegisterHotKey(
                            owner,
                            id,
                            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                            vk as u32,
                        ) != 0;
                    } else {
                        UnregisterHotKey(owner, id);
                        self.keys[i] = false;
                    }
                }
            }
        }
        if !c.clipboard_history {
            self.pinned.clear();
        }
        if self.active
            && !(if self.clip {
                c.clipboard_history
            } else {
                c.shortcuts
            })
        {
            self.close();
        }
    }
    pub fn owns(&self, h: HWND) -> bool {
        self.active && self.layer.as_ref().is_some_and(|l| l.hwnd == h)
    }
    pub fn close(&mut self) {
        self.active = false;
        self.fetch = None;
        self.rows.clear();
        self.shown.clear();
        self.query.clear();
        // Destroy the backing bitmap as soon as the user dismisses private previews.
        self.layer = None;
    }
    pub fn show(&mut self, clip: bool, f: &Fonts) {
        let was = self.active && self.clip == clip;
        self.close();
        if was {
            return;
        }
        self.active = true;
        self.clip = clip;
        self.index = 0;
        self.status = "Загрузка…";
        let p = layer::cursor();
        let a = layer::work_for(Rect::new(p.x, p.y, 1, 1));
        self.rect = Rect::new(a.x + (a.w - 572) / 2, a.y + (a.h - 504) / 2, 572, 504).fit(a);
        let l = Layer::new("Neon · Быстрый доступ", true);
        unsafe {
            SetWindowLongPtrW(l.hwnd, GWLP_USERDATA, 1);
            let style = GetWindowLongPtrW(l.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(l.hwnd, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE as isize));
        }
        let h = l.hwnd;
        self.layer = Some(l);
        self.paint(f);
        unsafe {
            SetForegroundWindow(h);
            SetFocus(h);
        }
        let (tx, rx) = channel();
        self.fetch = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(if clip { history(None) } else { Ok(shortcuts()) });
        });
    }
    fn filter(&mut self) {
        let q = self.query.to_lowercase();
        self.shown = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                if q.is_empty() {
                    matches!(r.kind, Kind::Group) || !self.folded.contains(&r.group)
                } else {
                    !matches!(r.kind, Kind::Group)
                        && (r.title.to_lowercase().contains(&q)
                            || r.group.to_lowercase().contains(&q))
                }
            })
            .map(|(i, _)| i)
            .collect();
        if self.clip {
            self.shown.sort_by_key(
                |i| !matches!(&self.rows[*i].kind,Kind::Clip(s) if self.pinned.contains(s)),
            );
        }
        self.index = self.index.min(self.shown.len().saturating_sub(1));
        self.dirty = true;
    }
    fn pinned(&self, row: &Entry) -> bool {
        matches!(&row.kind,Kind::Clip(s) if self.pinned.contains(s))
    }
    pub fn tick(&mut self, f: &Fonts) -> Option<&'static str> {
        let done = self.copy.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(out) = done {
            self.copy = None;
            return Some(out.map_or_else(|e| e, |_| "Текст скопирован"));
        }
        if !self.active {
            return None;
        }
        if !self.owns(unsafe { GetForegroundWindow() }) {
            self.close();
            return None;
        }
        if let Some(out) = self.fetch.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.fetch = None;
            match out {
                Ok(rows) => {
                    self.rows = rows;
                    self.status = "Здесь пока пусто";
                    if self.clip {
                        self.pinned.retain(|id| {
                            self.rows
                                .iter()
                                .any(|e| matches!(&e.kind,Kind::Clip(k) if k==id))
                        });
                    }
                }
                Err(e) => self.status = e,
            }
            self.filter();
        }
        if self.dirty {
            self.paint(f);
        }
        None
    }
    fn act(&mut self, pin: bool) {
        let Some(&i) = self.shown.get(self.index) else {
            return;
        };
        let r = &self.rows[i];
        match &r.kind {
            Kind::Group => {
                if !self.folded.remove(&r.group) {
                    self.folded.insert(r.group.clone());
                }
                self.filter();
            }
            Kind::Clip(id) if pin => {
                if !self.pinned.remove(id) {
                    self.pinned.insert(id.clone());
                }
                self.filter();
                self.index = self.shown.iter().position(|n| *n == i).unwrap_or(0);
            }
            Kind::Clip(id) => {
                let id = id.clone();
                self.close();
                let (tx, rx) = channel();
                self.copy = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(history(Some(&id)));
                });
            }
            Kind::Link(p) => {
                let path = p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
                self.close();
                unsafe {
                    ShellExecuteW(
                        null_mut(),
                        w!("open"),
                        path.as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                }
            }
        }
    }
    pub fn click(&mut self, p: POINT) {
        let (x, y) = (p.x - self.rect.x, p.y - self.rect.y);
        if y < 54 && x > 521 {
            self.close();
            return;
        }
        if (108..451).contains(&y) {
            let i = self.index / PAGE * PAGE + (y - 108) as usize / 49;
            if i < self.shown.len() {
                self.index = i;
                self.act(self.clip && x >= 493);
            }
        }
    }
    pub fn key(&mut self, k: u32) {
        self.dirty = true;
        match k as u16 {
            VK_ESCAPE => self.close(),
            VK_RETURN => self.act(false),
            VK_F2 => self.act(true),
            VK_UP => self.index = self.index.saturating_sub(1),
            VK_DOWN => self.index += 1,
            VK_PRIOR => self.index = self.index.saturating_sub(PAGE),
            VK_NEXT => self.index += PAGE,
            VK_BACK => {
                self.query.pop();
                self.index = 0;
                self.filter();
            }
            _ => {}
        }
        self.index = self.index.min(self.shown.len().saturating_sub(1));
    }
    pub fn character(&mut self, ch: char) {
        if !ch.is_control() && self.query.chars().count() < 48 {
            self.query.push(ch);
            self.index = 0;
            self.filter();
        }
    }
    fn paint(&mut self, f: &Fonts) {
        self.dirty = false;
        let mut b = Pixmap::new(572, 504).unwrap();
        let t = Transform::identity();
        let bg = draw::round(2., 2., 568., 500., 22.);
        draw::fill(
            &mut b,
            &bg,
            &draw::gradient(0., 0., 565., 500., &[[45, 27, 64, 255], [17, 13, 31, 255]]),
            t,
        );
        draw::line(&mut b, &bg, &draw::edge(572., 504.), 1.4, t);
        crate::launcher::label(
            &mut b,
            f,
            if self.clip {
                "История буфера"
            } else {
                "Группы ярлыков"
            },
            (26, 30, 380),
            20.,
            WHITE,
        );
        let label = |b: &mut Pixmap, s: &str, x: f32, y: f32, size: f32, c| {
            draw::text(b, &f.semibold, s, (x, y), size, 0., c)
        };
        label(&mut b, "×", 536., 30., 22., PALE);
        draw::fill(
            &mut b,
            &draw::round(21., 58., 530., 40., 12.),
            &draw::solid([10, 8, 22, 217]),
            t,
        );
        crate::launcher::label(
            &mut b,
            f,
            if self.query.is_empty() {
                "Поиск…"
            } else {
                &self.query
            },
            (36, 78, 486),
            15.,
            PALE,
        );
        if self.shown.is_empty() {
            label(
                &mut b,
                if self.query.is_empty() {
                    self.status
                } else {
                    "Ничего не найдено"
                },
                286.,
                260.,
                15.,
                LILAC,
            );
        }
        for (j, &i) in self
            .shown
            .iter()
            .skip(self.index / PAGE * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let r = &self.rows[i];
            let y = 132 + j as i32 * 49;
            let hot = self.index % PAGE == j;
            if hot {
                draw::fill(
                    &mut b,
                    &draw::round(20., y as f32 - 22., 532., 44., 12.),
                    &draw::solid([104, 73, 146, 153]),
                    t,
                );
            }
            if let Some(icon) = &r.icon {
                b.draw_pixmap(
                    0,
                    0,
                    icon.as_ref(),
                    &PixmapPaint::default(),
                    Transform::from_scale(26. / icon.width() as f32, 26. / icon.height() as f32)
                        .post_translate(33., y as f32 - 13.),
                    None,
                );
            } else {
                let mark = if matches!(r.kind, Kind::Group) {
                    if self.folded.contains(&r.group) {
                        "+"
                    } else {
                        "−"
                    }
                } else {
                    "T"
                };
                label(&mut b, mark, 46., y as f32, 16., LILAC);
            }
            crate::launcher::label(
                &mut b,
                f,
                &r.title,
                (73, y, 411),
                15.,
                if hot { WHITE } else { PALE },
            );
            if self.clip {
                let p = self.pinned(r);
                label(
                    &mut b,
                    if p { "★" } else { "☆" },
                    520.,
                    y as f32,
                    19.,
                    if p { PINK } else { ICE },
                );
            }
        }
        crate::launcher::label(
            &mut b,
            f,
            if self.clip {
                "Enter   Копировать       F2   Закрепить"
            } else {
                "Enter   Открыть       Esc   Закрыть"
            },
            (28, 473, 425),
            13.,
            LILAC,
        );
        label(
            &mut b,
            &format!(
                "{} / {}",
                (self.index + 1).min(self.shown.len()),
                self.shown.len()
            ),
            505.,
            473.,
            13.,
            PALE,
        );
        if let Some(l) = &mut self.layer {
            if l.upload(self.rect, &b, 255) {
                l.place(self.rect, HWND_TOPMOST);
            }
        }
    }
}
#[test]
fn pin_filter_fold() {
    let mut s = Shelf {
        clip: true,
        ..Default::default()
    };
    for name in ["один", "два"] {
        s.rows.push(Entry {
            kind: Kind::Clip(name.into()),
            title: name.into(),
            group: String::new(),
            icon: None,
        });
    }
    s.filter();
    s.index = 1;
    s.act(true);
    assert_eq!(s.shown, [1, 0]);
    s.character('О');
    assert_eq!(s.shown, [0]);
    s.close();
    assert!(s.rows.is_empty() && s.query.is_empty());
    s.clip = false;
    s.rows.push(Entry {
        kind: Kind::Group,
        title: "G".into(),
        group: "G".into(),
        icon: None,
    });
    s.rows.push(Entry {
        kind: Kind::Link("test.lnk".into()),
        title: "X".into(),
        group: "G".into(),
        icon: None,
    });
    s.filter();
    s.act(false);
    assert_eq!(s.shown, [0]);
}

#[test]
#[ignore = "render synthetic history without accessing the system clipboard"]
fn synthetic_panel() {
    let _ = layer::register(Some(DefWindowProcW));
    let f = Fonts::load().unwrap();
    let mut s = Shelf {
        clip: true,
        active: true,
        rect: Rect::new(-20000, -20000, 572, 504),
        layer: Some(Layer::new("Neon · Test", true)),
        ..Default::default()
    };
    for i in 0..18 {
        s.rows.push(Entry {
            title: format!("Тестовый фрагмент {i}"),
            group: String::new(),
            kind: Kind::Clip(i.to_string()),
            icon: None,
        });
    }
    s.filter();
    s.key(VK_NEXT as u32);
    s.key(VK_DOWN as u32);
    assert_eq!(s.index, 8);
    s.key(VK_F2 as u32);
    assert_eq!(s.index, 0);
    s.paint(&f);
    assert!(s.owns(s.layer.as_ref().unwrap().hwnd));
    s.character('8');
    assert_eq!(s.shown, [8]);
    s.key(VK_ESCAPE as u32);
    assert!(!s.active && s.rows.is_empty() && s.layer.is_none());
}
