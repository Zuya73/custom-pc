//! Local Start menu. Never interpret a search string as an executable or a URI.
mod calc;
mod collections;
mod commands;
mod favorites;
mod index;
mod input;
mod power;
mod render;
mod search;
#[cfg(test)]
mod showcase;
#[cfg(test)]
mod tests;

use crate::{
    dock_apps::{self, App},
    draw::{
        circle, edge, fill, gradient, line, round, solid, text, Fonts, Ink, ICE, LILAC, PALE, PINK,
        WHITE,
    },
};
pub(crate) use favorites::pick_dir;
use index::{index, quick};
use lookup::rank;
pub(crate) use neon_core::launcher::lookup;
use power::timer_minutes;
pub(crate) use power::{cancel_timer, check_timer};
pub(crate) use render::label;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use tiny_skia::{PathBuilder, Pixmap, PixmapPaint, Transform};

pub const W: i32 = 704;
pub const H: i32 = 688;
const MAX_FAVORITES: usize = 8;
const T: Transform = Transform {
    sx: 1.,
    sy: 1.,
    kx: 0.,
    ky: 0.,
    tx: 0.,
    ty: 0.,
};
struct Entry {
    name: String,
    folded: String,
    path: PathBuf,
}
enum Update {
    Index(Vec<Entry>),
    Icon(PathBuf, Pixmap),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Answer,
    FolderDialog(bool),
    Favorite(usize),
    RemoveFavorite(usize),
    AddFolder,
    Folders,
    Search,
    Close,
    Clear,
    Group(usize),
    Pin(usize),
    Item(usize),
    Pins(i32),
    Page(i32),
    Quick(usize),
    Center,
    Power,
    PowerAction(usize),
    Delay(u64),
    ConfirmPower(bool),
    Dismiss,
}
#[derive(Default)]
enum View {
    #[default]
    All,
    Folders,
    Folder(String),
}
pub struct Launcher {
    owner: windows_sys::Win32::Foundation::HWND,
    tool: calc::Tool,
    answer: Option<calc::Answer>,
    favorites: bool,
    pub dirs: Vec<PathBuf>,
    favorite_index: usize,
    picker: Option<Receiver<Option<PathBuf>>>,
    backdrop: Option<(bool, Pixmap)>,
    view: View,
    folders: Vec<(String, usize)>,
    pub acrylic: bool,
    entries: Vec<Entry>,
    icons: HashMap<PathBuf, Pixmap>,
    updates: Receiver<Update>,
    scanned: Instant,
    results: Vec<usize>,
    query: String,
    selected: usize,
    pins: usize,
    group: usize,
    pub dock_group: usize,
    dragging: bool,
    magnification: [f32; 8],
    pub columns: usize,
    pub icon_style: u8,
    custom: collections::Collections,
    creating: Option<(PathBuf, String)>,
    frame: Instant,
    hovered_slot: Option<usize>,
    hits: Vec<(Hit, [i32; 4])>,
    dirty: bool,
    loading: bool,
    focus: bool,
    failed: bool,
    recent: Vec<PathBuf>,
    recent_jobs: Vec<Receiver<PathBuf>>,
    history: bool,
    pub pending_panel: Option<usize>,
    power: Option<usize>,
    confirm: Option<usize>,
    approve: bool,
    pressed: Option<Hit>,
    delay: u64,
    timer_label: Option<u64>,
}
fn within([x, y, w, h]: [i32; 4], (a, b): (i32, i32)) -> bool {
    a >= x && a < x + w && b >= y && b < y + h
}
impl Launcher {
    pub fn new() -> Self {
        Self::with_index(index())
    }
    fn with_index(updates: Receiver<Update>) -> Self {
        Self {
            backdrop: None,
            owner: null_mut(),
            tool: calc::Tool::default(),
            answer: None,
            favorites: false,
            dirs: Vec::new(),
            favorite_index: 0,
            picker: None,
            view: View::All,
            folders: Vec::new(),
            acrylic: false,
            entries: Vec::new(),
            icons: HashMap::new(),
            updates,
            scanned: Instant::now(),
            results: Vec::new(),
            query: String::new(),
            selected: 0,
            pins: 0,
            group: 0,
            dock_group: 0,
            dragging: false,
            magnification: [0.; 8],
            columns: 6,
            icon_style: 0,
            custom: Default::default(),
            creating: None,
            frame: Instant::now(),
            hovered_slot: None,
            hits: Vec::new(),
            dirty: true,
            loading: true,
            focus: false,
            failed: false,
            recent: Vec::new(),
            recent_jobs: Vec::new(),
            history: false,
            pending_panel: None,
            power: None,
            confirm: None,
            approve: false,
            pressed: None,
            delay: 0,
            timer_label: None,
        }
    }
    pub fn bind(&mut self, owner: windows_sys::Win32::Foundation::HWND) {
        self.owner = owner;
    }
    pub fn show(&mut self, search: bool) {
        // Only reorder on open. A late shell response must not move an item
        // under the pointer while the user is already choosing an app.
        self.collect_recent();
        self.favorites = false;
        if self.scanned.elapsed() > Duration::from_secs(120) {
            self.updates = index();
            self.scanned = Instant::now();
            self.loading = true;
        }
        self.hits.clear();
        self.power = None;
        self.confirm = None;
        self.release();
        self.query.clear();
        self.view = View::All;
        self.pins = 0;
        self.group = 0;
        self.magnification = [0.; 8];
        self.hovered_slot = None;
        self.creating = None;
        self.dragging = false;
        self.focus = search;
        self.filter();
    }
    pub fn tick(&mut self) -> bool {
        let timer = timer_minutes();
        if self.timer_label != timer {
            self.timer_label = timer;
            self.dirty = true;
        }
        if self.tool.tick() {
            self.answer = self.tool.eval(&self.query);
            self.dirty = true;
        }
        while let Ok(update) = self.updates.try_recv() {
            match update {
                Update::Index(entries) => {
                    self.entries = entries;
                    self.icons.clear();
                    self.loading = false;
                    self.filter();
                }
                Update::Icon(path, icon) => {
                    if !self.dirty
                        && !self.commands()
                        && !(self.query.is_empty() && matches!(self.view, View::Folders))
                    {
                        let n = self.per_page();
                        self.dirty = self
                            .results
                            .iter()
                            .skip(self.selected / n * n)
                            .take(n)
                            .any(|&i| self.entries[i].path == path);
                    }
                    self.icons.insert(path, icon);
                }
            }
        }
        std::mem::take(&mut self.dirty)
    }
    pub fn invalidate(&mut self) {
        self.backdrop = None;
    }
    pub fn hover_changed(&self, old: Option<(i32, i32)>, new: Option<(i32, i32)>) -> bool {
        let target = |pt: Option<(i32, i32)>| pt.and_then(|(x, y)| self.hit(x, y));
        target(old) != target(new)
    }
    pub fn animate(&mut self, mouse: Option<(i32, i32)>, enabled: bool) -> bool {
        let now = Instant::now();
        let elapsed = now.duration_since(self.frame).as_secs_f32();
        self.frame = now;
        let slot = mouse.and_then(|(x, y)| {
            // Use the rendered tile order. Inverting integer-rounded bounds
            // would select the previous tile at the left edge of 5/7 columns.
            let pin = self.pin(x, y)?;
            self.hits
                .iter()
                .filter(|(hit, _)| matches!(hit, Hit::Pin(_)))
                .position(|(hit, _)| *hit == Hit::Pin(pin))
        });
        // Time spent idle before entering a pin is not animation time.
        let cap = if slot != self.hovered_slot {
            1. / 120.
        } else {
            0.04
        };
        self.hovered_slot = slot;
        let k = 1. - (-24. * crate::motion::scaled(elapsed.min(cap))).exp();
        let mut changed = false;
        for (i, v) in self.magnification.iter_mut().enumerate() {
            let goal = if enabled && slot == Some(i) {
                if self.dragging {
                    -0.45
                } else {
                    1.
                }
            } else {
                0.
            };
            if *v != goal {
                *v = if !enabled || (*v - goal).abs() < 0.008 {
                    goal
                } else {
                    *v + (goal - *v) * k
                };
                changed = true;
            }
        }
        changed
    }
    pub fn select_group(&mut self, idx: usize) {
        self.group = idx;
        self.pins = 0;
        self.hits.clear();
        self.dirty = true;
    }
}
