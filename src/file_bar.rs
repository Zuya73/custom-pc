//! Drop a path at the middle of the left edge and drag a copy out later.
//! Only the paths are retained for this session. Never move or delete originals.
use crate::{
    config::Rect,
    draw::{self, Fonts},
    layer::{self, Layer},
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, Shell::DragAcceptFiles, WindowsAndMessaging::*},
};
const ROW: i32 = 42;
const MAX: usize = 6;

fn drag_copy(path: PathBuf) {
    // The modal OLE drag must not stall the dock, player or keyboard handling.
    std::thread::spawn(move || unsafe {
        use windows::{
            core::HSTRING,
            Win32::{
                System::{Com::IDataObject, Ole::*},
                UI::Shell::*,
            },
        };
        if OleInitialize(None).is_err() {
            return;
        }
        let start = || -> windows::core::Result<()> {
            let path = HSTRING::from(path.as_os_str());
            let shell: IShellItem = SHCreateItemFromParsingName(&path, None)?;
            let data: IDataObject = shell.BindToHandler(None, &BHID_DataObject)?;
            SHDoDragDrop(None, &data, None, DROPEFFECT_COPY)?;
            Ok(())
        };
        let _ = start();
        OleUninitialize();
    });
}
fn push(list: &mut Vec<PathBuf>, files: Vec<PathBuf>) {
    for p in files.into_iter().rev().filter(|p| p.is_absolute()) {
        list.retain(|v| *v != p);
        list.insert(0, p);
        list.truncate(MAX);
    }
}
#[derive(Default)]
pub struct FileBar {
    layer: Option<Layer>,
    items: Vec<PathBuf>,
    box_: Rect,
    pressed: Option<(usize, POINT)>,
    remove: Option<Option<usize>>,
    edge: Option<Instant>,
    dismiss: Option<Instant>,
    dirty: bool,
    hot: Option<usize>,
    pinned: bool,
}
impl FileBar {
    pub fn owns(&self, h: HWND) -> bool {
        self.layer.as_ref().is_some_and(|l| l.hwnd == h)
    }
    pub fn toggle(&mut self) {
        if self.layer.is_some() {
            self.close();
        } else {
            self.pinned = true;
        }
    }
    fn close(&mut self) {
        self.layer = None;
        self.pinned = false;
        self.edge = None;
        self.dismiss = None;
        self.pressed = None;
        self.remove = None;
    }
    fn index(&self, p: POINT) -> Option<usize> {
        let dy = p.y - self.box_.y - 50;
        let i = dy.div_euclid(ROW);
        (i >= 0
            && (i as usize) < self.items.len()
            && p.x >= self.box_.x + 9
            && p.x < self.box_.right() - 9)
            .then_some(i as usize)
    }
    pub fn accept(&mut self, files: Vec<PathBuf>) {
        push(&mut self.items, files);
        self.dirty = true;
        self.pinned = true;
    }
    pub fn down(&mut self, p: POINT) {
        self.remove = (p.x >= self.box_.right() - 39).then(|| self.index(p));
        if self.remove.is_none() {
            self.pressed = self.index(p).map(|i| (i, p));
        }
    }
    pub fn click(&mut self, p: POINT, right: bool) {
        self.pressed = None;
        let hit = self.remove.take();
        if right || (p.x >= self.box_.right() - 39 && hit == Some(self.index(p))) {
            if let Some(i) = self.index(p) {
                self.items.remove(i);
                self.dirty = true;
            } else if p.y - self.box_.y < 50 {
                self.close();
            }
        }
    }
    pub fn tick(&mut self, f: &Fonts, enabled: bool, paused: bool) {
        if !enabled || paused {
            if self.layer.is_some() || self.pinned {
                self.close();
            }
            self.edge = None;
            if !enabled {
                self.items.clear();
            }
            return;
        }
        let now = Instant::now();
        let down = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 };
        if !down {
            self.pressed = None;
        }
        if !down && !self.pinned && self.layer.is_none() {
            self.edge = None;
            return;
        }
        let p = layer::cursor();
        let area = layer::work_for(Rect::new(p.x, p.y, 1, 1));
        if self.layer.is_none() {
            if !self.pinned {
                if p.x - area.x > 11 || (p.y - area.y - area.h / 2).abs() > 125 {
                    self.edge = None;
                    return;
                }
                if self.edge.get_or_insert(now).elapsed() < Duration::from_millis(170) {
                    return;
                }
            }
            let l = Layer::new("Neon · Полка файлов", true);
            unsafe {
                DragAcceptFiles(l.hwnd, 1);
            }
            self.box_ = Rect::new(area.x, area.y + (area.h - 114) / 2, 320, 114);
            self.layer = Some(l);
            self.dirty = true;
        }
        if let Some((i, start)) = self.pressed {
            if (p.x - start.x).abs().max((p.y - start.y).abs()) >= 5 {
                self.pressed = None;
                if let Some(path) = self.items.get(i) {
                    drag_copy(path.clone());
                }
            }
        }
        let hot = self.index(p);
        if !self.pinned && !down {
            if self.dismiss.get_or_insert(now).elapsed() > Duration::from_millis(900) {
                self.close();
                return;
            }
        } else {
            self.dismiss = None;
        }
        if self.hot != hot {
            self.hot = hot;
            self.dirty = true;
        }
        if self.dirty {
            let height = 82 + ROW * self.items.len().max(1) as i32;
            let bounds = layer::work_for(self.box_);
            self.box_ =
                Rect::new(bounds.x, bounds.y + (bounds.h - height) / 2, 320, height).fit(bounds);
            let img = self.paint(f);
            let l = self.layer.as_mut().unwrap();
            if l.upload(self.box_, &img, 255) {
                l.place(self.box_, HWND_TOPMOST);
            }
            self.dirty = false;
        }
    }
    fn paint(&self, f: &Fonts) -> Pixmap {
        let w = self.box_.w as f32;
        let h = self.box_.h as f32;
        let mut b = Pixmap::new(w as u32, h as u32).unwrap();
        let t = Transform::identity();
        let bg = draw::round(0., 2., w - 2., h - 4., 17.);
        draw::fill(
            &mut b,
            &bg,
            &draw::gradient(0., 0., w, h, &[[40, 23, 59, 255], [16, 12, 30, 255]]),
            t,
        );
        draw::line(&mut b, &bg, &draw::edge(w, h), 1.5, t);
        draw::text(
            &mut b,
            &f.semibold,
            "Полка файлов",
            (87., 25.),
            17.,
            0.,
            draw::WHITE,
        );
        draw::text(&mut b, &f.semibold, "×", (294., 24.), 22., 0., draw::PALE);
        if self.items.is_empty() {
            draw::text(
                &mut b,
                &f.semibold,
                "Перетащи файл сюда",
                (160., 66.),
                15.,
                0.,
                draw::LILAC,
            );
        }
        for (i, p) in self.items.iter().enumerate() {
            let y = 50 + ROW * i as i32;
            let body = draw::round(12., y as f32, w - 24., 38., 10.);
            let ink = if self.hot == Some(i) {
                [104, 72, 147, 212]
            } else {
                [74, 55, 98, 148]
            };
            draw::fill(&mut b, &body, &draw::solid(ink), t);
            for k in 0..3 {
                draw::circle(&mut b, 26., (y + 14 + 5 * k) as f32, 1.3, draw::LILAC, t);
            }
            let title = p.file_name().unwrap_or_default().to_string_lossy();
            crate::launcher::label(&mut b, f, &title, (42, y + 19, 228), 14., draw::WHITE);
            draw::text(
                &mut b,
                &f.semibold,
                "×",
                (291., (y + 19) as f32),
                17.,
                0.,
                draw::PALE,
            );
        }
        draw::text(
            &mut b,
            &f.semibold,
            "До 6 файлов   ·   Перетащите для копирования",
            (160., h - 19.),
            12.,
            0.,
            draw::LILAC,
        );
        b
    }
}
#[test]
fn paths_only_temporary_and_unique() {
    let mut files = vec![];
    let path = |i| PathBuf::from(format!(r"C:\example\item-{i}.txt"));
    push(&mut files, (0..12).map(path).collect());
    assert_eq!(files.len(), 6);
    assert_eq!(files[0], path(0));
    push(&mut files, vec![path(3), "relative".into()]);
    assert_eq!(files[0], path(3));
    assert_eq!(files.len(), 6);
}
#[test]
#[ignore = "render synthetic file list without a drag operation"]
fn file_bar_preview() {
    let f = Fonts::load().unwrap();
    let mut bar = FileBar {
        box_: Rect::new(0, 0, 320, 166),
        ..Default::default()
    };
    bar.accept(vec![
        r"C:\demo\Панорама ночного города.png".into(),
        r"C:\demo\Project.zip".into(),
    ]);
    let b = bar.paint(&f);
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        b.save_png(PathBuf::from(dir).join("file-bar.png")).unwrap();
    }
    bar.down(POINT { x: 60, y: 60 });
    bar.click(POINT { x: 292, y: 60 }, false);
    assert_eq!(bar.items.len(), 2);
    bar.down(POINT { x: 292, y: 60 });
    bar.click(POINT { x: 292, y: 60 }, false);
    assert_eq!(bar.items.len(), 1);
}

#[test]
#[ignore = "bind a temporary file as a shell drag source without starting a drag"]
fn shell_source() {
    use windows::{
        core::HSTRING,
        Win32::{
            System::{Com::IDataObject, Ole::*},
            UI::Shell::*,
        },
    };
    let p = std::env::temp_dir().join(format!("Neon-Копия-{}.txt", std::process::id()));
    std::fs::File::create_new(&p).unwrap();
    unsafe {
        OleInitialize(None).unwrap();
        {
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None).unwrap();
            use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).unwrap();
            let fmt = FORMATETC {
                cfFormat: 15, // CF_HDROP
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
                ptd: std::ptr::null_mut(),
            };
            data.QueryGetData(&fmt).ok().unwrap();
        }
        OleUninitialize();
    }
    std::fs::remove_file(p).unwrap();
}
