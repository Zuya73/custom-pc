//! The gallery edits a private draft per wallpaper. Only Apply talks to the
//! renderer, except for explicit playback commands. Never decode images on tick.
use super::*;
use crate::wallpaper::{self, Scene, Value};
use std::sync::{
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

mod paint;
#[cfg(test)]
mod tests;

pub(super) const TAB: usize = 42;
const COUNT: usize = 4;
const ROWS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Scene(usize),
    Grid(i32),
    Page(i32),
    Prop(usize),
    Reload,
    Add,
    Pause,
    Disable,
    Undo,
    Apply,
}

fn rect(t: Target) -> [i32; 4] {
    use Target::*;
    match t {
        Scene(i) => [228 + (i % COUNT) as i32 * 131, 382, 121, 94],
        Grid(d) => [682 + 22 * d, 342, 36, 32],
        Page(d) => [1104 + 22 * d, 84, 36, 32],
        Prop(i) => [768, 126 + (i % ROWS) as i32 * 48, 394, 44],
        Reload => [455, 342, 112, 32],
        Add => [561, 493, 178, 40],
        Pause => [227, 493, 132, 40],
        Disable => [367, 493, 186, 40],
        Undo => [768, 528, 159, 46],
        Apply => [936, 528, 226, 46],
    }
}

struct Project {
    scene: Arc<Scene>,
    draft: Vec<Value>,
}
impl Project {
    fn new(scene: Scene) -> Self {
        let draft = scene.controls.iter().map(|c| c.value.clone()).collect();
        Self {
            scene: Arc::new(scene),
            draft,
        }
    }
    fn edited(&self) -> bool {
        self.scene
            .controls
            .iter()
            .zip(&self.draft)
            .any(|(c, v)| c.value != *v)
    }
}

enum Reply {
    Library(Vec<Scene>),
    Color(usize, Option<[u8; 3]>),
    Playback(bool),
    Disabled,
    Imported(Vec<Scene>, usize),
    Applied,
}

#[derive(Default)]
pub(super) struct Browser {
    projects: Vec<Project>,
    selected: usize,
    grid: usize,
    page: usize,
    focus: Option<usize>,
    hover: Option<Target>,
    drag: Option<usize>,
    started: bool,
    pending: Option<Receiver<Result<Reply, String>>>,
    status: String,
    preview: Option<wallpaper::Preview>,
    frame: Option<Pixmap>,
    frame_at: Option<Instant>,
    pub(super) next_frame: Option<Instant>,
    rendered: Vec<Value>,
    revision: u64,
}

fn turn(current: usize, direction: i32, pages: usize) -> usize {
    (current as i32 + direction).rem_euclid(pages.max(1) as i32) as usize
}

impl Browser {
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn thumbnail_key(&self) -> (u64, usize, usize, Option<usize>) {
        let hovered = match self.hover {
            Some(Target::Scene(i)) => Some(i),
            _ => None,
        };
        (self.revision, self.grid, self.selected, hovered)
    }

    fn changed(&self) -> bool {
        self.projects
            .get(self.selected)
            .is_some_and(|p| !p.scene.active || p.edited())
    }
    pub(super) fn unfocus(&mut self) {
        self.hover = None;
        self.drag = None;
        self.focus = None;
    }
    fn run(&mut self, message: &str, job: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.status = message.into();
        self.pending = Some(rx);
        self.drag = None;
        self.hover = None;
        let _ = std::thread::Builder::new()
            .name("neon-wallpaper".into())
            .spawn(move || {
                let _ = tx.send(job());
            });
    }
    fn scan(&mut self) {
        self.started = true;
        self.run("Загружаем библиотеку…", || {
            wallpaper::library().map(Reply::Library)
        });
    }
    pub(super) fn animate(&mut self, active: bool) -> bool {
        self.next_frame = None;
        let Some(p) = self.projects.get(self.selected) else {
            return false;
        };
        let Some(preview) = &mut self.preview else {
            return false;
        };
        let now = Instant::now();
        let dt = self.frame_at.map_or(0., |t| (now - t).as_secs_f32());
        let unchanged = self.frame_at.is_some() && self.rendered == p.draft;
        let animate = active
            && crate::motion::animations_enabled()
            && wallpaper::animated(&p.draft)
            && !(p.scene.active && wallpaper::paused() && !p.edited());
        if unchanged {
            if !animate {
                return false;
            }
            self.next_frame = self.frame_at.map(|t| t + PREVIEW_FRAME);
            if self.next_frame.is_some_and(|t| now < t) {
                return false;
            }
        }
        self.next_frame = animate.then_some(now + PREVIEW_FRAME);
        // Editing must not reset the clock, nor advance paused effects.
        self.frame = preview.frame(&p.draft, if animate { dt.min(0.1) } else { 0. });
        self.frame_at = Some(now);
        self.rendered.clone_from(&p.draft);
        true
    }
    pub(super) fn poll(&mut self) -> bool {
        if !self.started {
            self.scan();
            return true;
        }
        let Some(rx) = &self.pending else {
            return false;
        };
        let reply = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                Err("Не удалось выполнить операцию. Повторите ещё раз.".into())
            }
            Ok(r) => r,
        };
        self.pending = None;
        if matches!(
            reply,
            Ok(Reply::Library(_) | Reply::Imported(..) | Reply::Disabled | Reply::Applied)
        ) {
            self.revision = self.revision.wrapping_add(1);
        }
        self.status = match reply {
            Err(s) => s,
            Ok(Reply::Disabled) => {
                for p in &mut self.projects {
                    if let Some(scene) = Arc::get_mut(&mut p.scene) {
                        scene.active = false
                    }
                }
                "Обои Neon выключены. Видно системный фон.".into()
            }
            Ok(Reply::Imported(scenes, i)) => {
                self.replace_library(scenes, Some(i));
                "Фото добавлено. Нажмите «Применить» для показа.".into()
            }
            Ok(Reply::Library(scenes)) => {
                self.replace_library(scenes, None);
                if self.projects.is_empty() {
                    "Добавьте локальное фото до 48 МБ.".into()
                } else {
                    self.hint()
                }
            }
            Ok(Reply::Color(i, color)) => {
                if let Some(rgb) = color {
                    self.projects[self.selected].draft[i] = Value::Color(rgb);
                }
                self.hint()
            }
            Ok(Reply::Playback(play)) => if play {
                "Воспроизведение возобновлено."
            } else {
                "Обои на паузе."
            }
            .into(),
            Ok(Reply::Applied) => {
                // The worker drops its Arc before publishing the response.
                for (idx, project) in self.projects.iter_mut().enumerate() {
                    let scene =
                        Arc::get_mut(&mut project.scene).expect("only the browser owns the scene");
                    scene.active = idx == self.selected;
                    if scene.active {
                        for (control, value) in scene.controls.iter_mut().zip(&project.draft) {
                            control.value = value.clone();
                        }
                    }
                }
                if wallpaper::paused() {
                    "Изменения применены. Обои на паузе."
                } else {
                    "Живые обои включены."
                }
                .into()
            }
        };
        true
    }
    // Reload and import can reorder the gallery. Preserve edits by file, never
    // by thumbnail index or title (e.g. photo.jpg and photo.png).
    fn replace_library(&mut self, scenes: Vec<Scene>, imported: Option<usize>) {
        let previous = std::mem::take(&mut self.projects);
        let selected = imported.or_else(|| {
            let old = previous.get(self.selected)?;
            scenes.iter().position(|s| s.same_photo(&old.scene))
        });
        self.projects = scenes
            .into_iter()
            .map(|scene| {
                let mut next = Project::new(scene);
                if let Some(old) = previous.iter().find(|p| p.scene.same_photo(&next.scene)) {
                    for ((control, draft), value) in old
                        .scene
                        .controls
                        .iter()
                        .zip(&old.draft)
                        .zip(&mut next.draft)
                    {
                        if control.value != *draft {
                            *value = draft.clone();
                        }
                    }
                }
                next
            })
            .collect();
        self.choose(selected.unwrap_or(0));
    }
    fn choose(&mut self, i: usize) {
        self.unfocus();
        self.selected = i;
        self.frame = None;
        self.frame_at = None;
        self.preview = self
            .projects
            .get(i)
            .and_then(|p| p.scene.preview.as_ref())
            .and_then(wallpaper::Preview::new);
        self.grid = i / COUNT;
        self.page = 0;
        self.status = self.hint();
    }
    fn hint(&self) -> String {
        if self.changed() {
            "Для изменения рабочего стола нажмите «Применить».".into()
        } else {
            "Удерживайте «Скрыть окно», чтобы увидеть рабочий стол.".into()
        }
    }
    fn target(&self, x: i32, y: i32) -> Option<Target> {
        use Target::*;
        let inside = |t: &Target| {
            let [l, top, w, h] = rect(*t);
            (l..l + w).contains(&x) && (top..top + h).contains(&y)
        };
        if self.pending.is_some() {
            return None;
        }
        if inside(&Add) {
            return Some(Add);
        }
        if inside(&Reload) {
            return Some(Reload);
        }
        if wallpaper::running() && inside(&Disable) {
            return Some(Disable);
        }
        let p = self.projects.get(self.selected)?;
        let start = self.grid * COUNT;
        let first = self.page * ROWS;
        [Pause, Undo, Apply]
            .into_iter()
            .filter(|t| *t != Pause || wallpaper::running())
            .chain(
                [Grid(-1), Grid(1)]
                    .into_iter()
                    .filter(|_| self.projects.len() > COUNT),
            )
            .chain(
                [Page(-1), Page(1)]
                    .into_iter()
                    .filter(|_| p.draft.len() > ROWS),
            )
            .chain((start..(start + COUNT).min(self.projects.len())).map(Scene))
            .chain((first..(first + ROWS).min(p.draft.len())).map(Prop))
            .find(inside)
    }
    fn slide(&mut self, i: usize, x: i32) -> bool {
        let [l, _, w, _] = rect(Target::Prop(i));
        let pos = ((x - l - 16) as f64 / (w - 32) as f64).clamp(0., 1.);
        let Value::Number {
            current,
            min,
            max,
            step,
        } = &mut self.projects[self.selected].draft[i]
        else {
            return false;
        };
        let raw = pos * (*max - *min);
        let next = if pos >= 1. {
            *max
        } else {
            (*min + (raw / *step).round() * *step).clamp(*min, *max)
        };
        if *current == next || !next.is_finite() {
            return false;
        }
        *current = next;
        self.status = self.hint();
        true
    }
    pub(super) fn down(&mut self, x: i32, y: i32) -> bool {
        if let Some(Target::Prop(i)) = self.target(x, y) {
            self.focus = Some(i);
            if matches!(self.projects[self.selected].draft[i], Value::Number { .. }) {
                self.drag = Some(i);
                self.slide(i, x);
            }
            return true;
        }
        false
    }
    pub(super) fn motion(&mut self, x: i32, y: i32, held: bool, active: bool) -> bool {
        if !held || !active {
            self.drag = None
        }
        if let Some(i) = self.drag {
            return self.slide(i, x);
        }
        let hot = if active { self.target(x, y) } else { None };
        let changed = self.hover != hot;
        self.hover = hot;
        changed
    }
    pub(super) fn finish_drag(&mut self, x: i32) -> bool {
        if let Some(i) = self.drag.take() {
            self.slide(i, x);
            return true;
        }
        false
    }
    pub(super) fn click(&mut self, x: i32, y: i32, owner: HWND) {
        if let Some(t) = self.target(x, y) {
            self.activate(t, owner)
        }
    }
    fn activate(&mut self, t: Target, owner: HWND) {
        use Target::*;
        if self.pending.is_some() {
            return;
        }
        if t == Reload {
            self.scan();
            return;
        }
        if t == Add {
            let owner = owner as usize;
            self.run("Выберите фотографию…", move || {
                let path = theme_file::choose_photo(owner as HWND).map_err(String::from)?;
                let (photos, index) = wallpaper::import(&path)?;
                Ok(Reply::Imported(photos, index))
            });
            return;
        }
        if t == Disable {
            self.run("Возвращаем системный фон…", || {
                wallpaper::disable().map(|_| Reply::Disabled)
            });
            return;
        }
        let Some(p) = self.projects.get_mut(self.selected) else {
            return;
        };
        match t {
            Scene(i) => self.choose(i),
            Grid(d) => self.grid = turn(self.grid, d, self.projects.len().div_ceil(COUNT)),
            Page(d) => {
                self.page = turn(self.page, d, p.draft.len().div_ceil(ROWS));
                self.focus = None;
            }
            Prop(i) => {
                self.focus = Some(i);
                match &mut p.draft[i] {
                    Value::Switch(v) => *v = !*v,
                    Value::Number { .. } => return,
                    Value::Color(rgb) => {
                        let owner = owner as usize;
                        let rgb = *rgb;
                        self.run("Выберите оттенок…", move || {
                            let color = match theme_file::choose_color(owner as HWND, rgb) {
                                theme_file::Reply::Color(c) => Some(c),
                                _ => None,
                            };
                            Ok(Reply::Color(i, color))
                        });
                        return;
                    }
                }
                self.status = self.hint();
            }
            Undo => {
                for (c, v) in p.scene.controls.iter().zip(&mut p.draft) {
                    *v = c.value.clone();
                }
                let i = self
                    .projects
                    .iter()
                    .position(|p| p.scene.active)
                    .unwrap_or(self.selected);
                self.choose(i);
            }
            Apply => {
                if p.scene.active && !p.edited() {
                    return;
                }
                let scene = p.scene.clone();
                let values = p.draft.clone();
                self.run("Применяем обои…", move || {
                    let result = wallpaper::apply(&scene, &values);
                    drop(scene);
                    result.map(|_| Reply::Applied)
                });
            }
            Pause => {
                let play = wallpaper::paused();
                self.run("Отправляем команду…", move || {
                    wallpaper::playback(play).map(|_| Reply::Playback(play))
                });
            }
            Reload | Add | Disable => unreachable!(),
        }
    }
    pub(super) fn key(&mut self, key: u16, owner: HWND) -> bool {
        if !matches!(
            key,
            VK_LEFT
                | VK_RIGHT
                | VK_UP
                | VK_DOWN
                | VK_SPACE
                | VK_RETURN
                | VK_F5
                | VK_F6
                | VK_PRIOR
                | VK_NEXT
        ) {
            return false;
        }
        if self.pending.is_some() || self.drag.is_some() {
            return true;
        }
        if key == VK_F5 {
            self.scan();
            return true;
        }
        let n = self.projects.len();
        let Some(p) = self.projects.get_mut(self.selected) else {
            return true;
        };
        let len = p.draft.len();
        let d = if matches!(key, VK_LEFT | VK_UP) {
            -1
        } else {
            1
        };
        match key {
            VK_F6 => self.focus = None,
            VK_PRIOR | VK_NEXT => {
                let dir = if key == VK_NEXT { 1 } else { -1 };
                self.activate(
                    if self
                        .hover
                        .is_some_and(|t| matches!(t, Target::Page(_) | Target::Prop(_)))
                    {
                        Target::Page(dir)
                    } else {
                        Target::Grid(dir)
                    },
                    owner,
                )
            }
            VK_UP | VK_DOWN if len != 0 => {
                let i = self.focus.map(|i| turn(i, d, len)).unwrap_or(if d < 0 {
                    len - 1
                } else {
                    self.page * ROWS
                });
                self.page = i / ROWS;
                self.focus = Some(i);
            }
            VK_LEFT | VK_RIGHT => {
                if let Some(i) = self.focus {
                    if let Value::Number {
                        current,
                        min,
                        max,
                        step,
                    } = &mut p.draft[i]
                    {
                        *current = (*current + f64::from(d) * *step).clamp(*min, *max);
                        self.status = self.hint();
                    } else {
                        self.activate(Target::Prop(i), owner)
                    }
                } else {
                    self.choose(turn(self.selected, d, n))
                }
            }
            VK_RETURN | VK_SPACE => {
                self.activate(self.focus.map(Target::Prop).unwrap_or(Target::Apply), owner)
            }
            _ => {}
        }
        true
    }
}
