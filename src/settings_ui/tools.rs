//! Search jumps to the actual control and selects it. No duplicated actions.
use super::{model::tab_name, *};

// Preserve existing favorite IDs for system audio controls.
fn action_key(a: Action) -> String {
    match a {
        Action::Equalizer => "Music".into(),
        Action::AudioPulse => "MusicPulse".into(),
        _ => format!("{a:?}"),
    }
}
fn favorite(s: &Settings, a: Action) -> bool {
    let key = action_key(a);
    s.favorites.contains(&key)
}
#[derive(Default)]
pub(super) struct Search {
    pub(super) open: bool,
    starred: bool,
    query: String,
    index: usize,
}
#[derive(Clone, Copy)]
struct ResultRow {
    tab: usize,
    index: usize,
    name: &'static str,
    action: Action,
    detail: Option<(usize, usize)>,
    category: &'static str,
    card: Option<usize>,
}
impl ResultRow {
    fn key(&self) -> String {
        if let Some(i) = self.card {
            format!("{:?}@{i}", self.action)
        } else {
            action_key(self.action)
        }
    }
    fn starred(&self, cfg: &Settings) -> bool {
        cfg.favorites.contains(&self.key()) || (self.card.is_some() && favorite(cfg, self.action))
    }
}
const LINES: usize = 8;
impl Search {
    pub(super) fn start(&mut self, starred: bool) {
        *self = Self {
            open: true,
            starred,
            ..Self::default()
        };
    }
    pub(super) fn push(&mut self, c: char) {
        if c.is_control() || self.query.chars().count() >= 35 {
            return;
        }
        self.query.push(c);
        self.index = 0;
    }
    fn results(&self, s: &Settings, session: &Session) -> Vec<ResultRow> {
        let q = self.query.trim().to_lowercase();
        let other = crate::launcher::lookup::alternate(&q);
        let q = q.replace('ё', "е");
        let other = other.map(|s| s.replace('ё', "е"));
        let mut fallback = Vec::new();
        let matches = |s: &str, q: &str| q.split_whitespace().all(|word| s.contains(word));
        let mut out = Vec::new();
        for tab in ORDER {
            for (index, (name, a, c)) in rows_for(tab, s, session.slot, session.card)
                .into_iter()
                .enumerate()
            {
                if self.starred && !favorite(s, a) {
                    continue;
                }
                let more = match c {
                    Control::Button(title) => title.to_string(),
                    Control::Step(value) => value,
                    _ => String::new(),
                };
                let full = format!("{} {name} {more} {a:?}", tab_name(tab))
                    .to_lowercase()
                    .replace('ё', "е");
                let direct = matches(&full, &q);
                if direct || other.as_ref().is_some_and(|o| matches(&full, o)) {
                    let target = if direct { &mut out } else { &mut fallback };
                    target.push(ResultRow {
                        tab,
                        index,
                        name,
                        action: a,
                        detail: None,
                        category: tab_name(tab),
                        card: None,
                    });
                }
            }
        }
        // Per-card controls also live in the inspector. Navigate directly
        // to the appropriate page without toggling a hidden card.
        let mut probe = View::new(s);
        for tab in [2, 10, 13, 19] {
            let list = rows_for(tab, s, session.slot, session.card);
            probe.select(tab);
            for (index, (card_name, action, _)) in list.iter().enumerate() {
                if !matches!(action, Action::Card(_) | Action::Extra(_)) {
                    continue;
                }
                probe.inspect(&list, index);
                for page in [1, 2] {
                    probe.page = page;
                    for (n, (name, a, _)) in probe.details(s, &list).into_iter().enumerate() {
                        if !matches!(
                            a,
                            Action::New(70..=72)
                                | Action::Lock(_)
                                | Action::ClockFormat
                                | Action::DateFormat
                                | Action::DayNames
                        ) {
                            continue;
                        }
                        let row = ResultRow {
                            tab,
                            index,
                            name,
                            action: a,
                            detail: Some((page, n)),
                            category: card_name,
                            card: matches!(a, Action::New(70..=72)).then_some(probe.session.card),
                        };
                        if self.starred && !row.starred(s) {
                            continue;
                        }
                        let full = format!("{name} {card_name} {}", tab_name(tab))
                            .to_lowercase()
                            .replace('ё', "е");
                        if matches(&full, &q) {
                            out.push(row);
                        } else if other.as_ref().is_some_and(|o| matches(&full, o)) {
                            fallback.push(row);
                        }
                    }
                }
            }
        }
        // Prefer visible labels over incidental matches in tab names and values.
        if !q.is_empty() {
            out.sort_by_cached_key(|r| {
                crate::launcher::lookup::rank(&r.name.to_lowercase().replace('ё', "е"), &q)
                    .unwrap_or(4)
            });
        }
        if out.is_empty() {
            fallback
        } else {
            out
        }
    }
}
impl Session {
    pub(super) fn star(&mut self, s: &mut Settings, a: Action) {
        self.toggle_key(s, action_key(a));
    }
    fn toggle_key(&mut self, s: &mut Settings, key: String) {
        if s.favorites.len() >= 64 && !s.favorites.contains(&key) {
            self.message = "В избранном уже 64 настройки";
            return;
        }
        let previous = s.clone();
        if let Some(i) = s.favorites.iter().position(|v| *v == key) {
            s.favorites.remove(i);
            self.message = "Удалено из избранного";
        } else {
            s.favorites.push(key);
            self.message = "Добавлено в избранное";
        }
        self.remember(previous, s);
    }
}

impl View {
    pub(super) fn open_result(&mut self, s: &Settings) {
        let Some(row) = self
            .search
            .results(s, &self.session)
            .get(self.search.index)
            .copied()
        else {
            return;
        };
        self.search.open = false;
        self.select(row.tab);
        let list = rows_for(row.tab, s, self.session.slot, self.session.card);
        self.inspect(&list, row.index);
        self.focus = Some(if let Some((page, i)) = row.detail {
            self.page = page;
            list.len() + i
        } else {
            row.index
        });
    }
    pub(super) fn search_key(&mut self, s: &Settings, key: u16) {
        let len = if matches!(key, VK_DOWN | VK_NEXT) {
            self.search.results(s, &self.session).len()
        } else {
            0
        };
        let k = &mut self.search;
        match key {
            VK_ESCAPE => k.open = false,
            VK_BACK => {
                k.query.pop();
                k.index = 0;
            }
            VK_UP => k.index = k.index.saturating_sub(1),
            VK_DOWN => k.index = (k.index + 1).min(len.saturating_sub(1)),
            VK_PRIOR => k.index = k.index.saturating_sub(LINES),
            VK_NEXT => k.index = (k.index + LINES).min(len.saturating_sub(1)),
            VK_RETURN => self.open_result(s),
            _ => {}
        }
    }
    pub(super) fn search_click(&mut self, s: &mut Settings, x: i32, y: i32) -> bool {
        if !(296..894).contains(&x) || !(45..558).contains(&y) || (x > 845 && y < 109) {
            self.search.open = false;
        } else if (120..504).contains(&y) {
            let i = self.search.index / LINES * LINES + ((y - 120) / 48) as usize;
            if let Some(row) = self.search.results(s, &self.session).get(i).copied() {
                if x > 833 {
                    // Older versions saved a single global star for all cards.
                    if row.card.is_some() && favorite(s, row.action) {
                        self.session.star(s, row.action);
                    } else {
                        self.session.toggle_key(s, row.key());
                    }
                    self.search.index = self.search.index.min(
                        self.search
                            .results(s, &self.session)
                            .len()
                            .saturating_sub(1),
                    );
                    return true;
                }
                self.search.index = i;
                self.open_result(s);
            }
        } else if y >= 505 {
            if x < 525 {
                self.search_key(s, VK_PRIOR);
            }
            if x > 665 {
                self.search_key(s, VK_NEXT);
            }
        }
        false
    }
    pub(super) fn paint_search(&self, b: &mut Pixmap, f: &Fonts, s: &Settings) {
        let list = self.search.results(s, &self.session);
        let start = self.search.index / LINES * LINES;
        tile(b, 2, 2, W - 4, H - 4, [5, 3, 14, 195]);
        tile(b, 296, 45, 598, 513, [24, 15, 39, 255]);
        line(
            b,
            &round(296., 45., 598., 513., 15.),
            &edge(W as f32, H as f32),
            1.3,
            Transform::identity(),
        );
        tile(b, 311, 60, 530, 43, [53, 37, 78, 255]);
        let head = if self.search.query.is_empty() {
            if self.search.starred {
                "Поиск в избранном"
            } else {
                "Поиск по всем настройкам"
            }
        } else {
            &self.search.query
        };
        crate::launcher::label(
            b,
            f,
            head,
            (326, 81, 495),
            16.,
            if self.search.query.is_empty() {
                MUTED
            } else {
                WHITE
            },
        );
        label(b, f, "×", 859, 80, 22., PALE);
        if list.is_empty() {
            let msg = if self.search.starred && self.search.query.is_empty() {
                "Нажмите звезду рядом с настройкой"
            } else {
                "Ничего не найдено"
            };
            text(b, &f.semibold, msg, (595., 294.), 17., 0., PALE);
        }
        for (i, r) in list.iter().enumerate().skip(start).take(LINES) {
            let y = 120 + ((i - start) * 48) as i32;
            tile(
                b,
                311,
                y,
                568,
                44,
                if self.search.index == i {
                    [80, 55, 113, 230]
                } else {
                    [45, 31, 66, 235]
                },
            );
            crate::launcher::label(b, f, r.name, (327, y + 22, 328), 14., WHITE);
            crate::launcher::label(b, f, r.category, (667, y + 22, 160), 13., MUTED);
            star(b, 854, y + 22, r.starred(s));
        }
        label(
            b,
            f,
            "‹  Назад",
            325,
            529,
            14.,
            if start == 0 { MUTED } else { LILAC },
        );
        text(
            b,
            &f.semibold,
            &format!(
                "{} / {}     ·     найдено {}",
                start / LINES + 1,
                list.len().div_ceil(LINES).max(1),
                list.len()
            ),
            (595., 529.),
            13.,
            0.,
            PALE,
        );
        label(
            b,
            f,
            "Далее  ›",
            805,
            529,
            14.,
            if start + LINES >= list.len() {
                MUTED
            } else {
                LILAC
            },
        );
    }
}
pub(super) fn star(b: &mut Pixmap, x: i32, y: i32, on: bool) {
    let mut path = tiny_skia::PathBuilder::new();
    for i in 0..10 {
        let a = i as f32 * std::f32::consts::PI / 5.;
        let r = if i % 2 == 0 { 8. } else { 3.9 };
        let (x, y) = (x as f32 + r * a.sin(), y as f32 - r * a.cos());
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.close();
    let p = path.finish().unwrap();
    if on {
        fill(b, &p, &solid(PINK), Transform::identity());
    } else {
        line(b, &p, &solid(MUTED), 1., Transform::identity());
    }
}
pub(super) fn star_row(b: &mut Pixmap, s: &Settings, a: Action, y: i32, active: bool) {
    let saved = favorite(s, a);
    if active || saved {
        star(b, 528, y + 24, saved);
    }
}

pub(super) fn range(a: Action, s: &Settings, card: usize) -> Option<(i32, i32, i32, i32)> {
    use Action::*;
    Some(match a {
        Alpha => (40, 100, 5, s.widget_alpha[card] as i32),
        Glow => (0, 100, 5, s.widget_glow[card] as i32),
        Radius => (0, 32, 1, s.radius as i32),
        Background => (40, 100, 5, s.card_opacity as i32),
        SoundVolume => (0, 100, 5, s.sound_volume as i32),
        DockWidth => (38, 58, 2, s.dock_width),
        DockHeight => (40, 48, 1, s.dock_height),
        DockMargin => (0, 28, 1, s.dock_margin),
        Limit(i) => (35, 110, 1, s.temp_limits[i]),
        StepSize => (4, 48, 2, s.grid_step),
        Height => (30, 100, 5, s.spectrum_height as i32),
        Opacity => (20, 100, 5, s.spectrum_opacity as i32),
        Sensitivity => (50, 200, 10, s.sensitivity as i32),
        Decay => (60, 300, 10, s.spectrum_decay as i32),
        Scale => (
            0,
            SCALES.len() as i32 - 1,
            1,
            SCALES.iter().position(|v| *v == s.scale).unwrap_or(6) as i32,
        ),
        New(id) => return new_settings::range(id, s, card),
        _ => return None,
    })
}
pub(super) fn track(
    b: &mut Pixmap,
    x: i32,
    y: i32,
    w: i32,
    (lo, hi, _, now): (i32, i32, i32, i32),
) {
    let ratio = ((now - lo) as f32 / (hi - lo).max(1) as f32).clamp(0., 1.);
    let n = ratio * w as f32;
    let (x, y) = (x as f32, y as f32);
    fill(
        b,
        &round(x, y, w as f32, 4., 2.),
        &solid([105, 84, 133, 170]),
        Transform::identity(),
    );
    if n > 0.5 {
        fill(
            b,
            &round(x, y, n, 4., 2.),
            &gradient(x, y, w as f32, 4., &[ICE, LILAC, PINK]),
            Transform::identity(),
        );
    }
    circle(b, x + n, y + 2., 5., WHITE, Transform::identity());
}
pub(super) struct Slider {
    action: Action,
    card: usize,
    track: (i32, i32),
    range: (i32, i32, i32, i32),
    delta: Option<i32>,
    pub(super) draft: Settings,
}
impl Slider {
    pub(super) fn begin(s: &Settings, a: Action, card: usize, side: bool) -> Option<Self> {
        Some(Self {
            action: a,
            card,
            range: range(a, s, card)?,
            track: if side { (773, 209) } else { (243, 252) },
            delta: None,
            draft: s.clone(),
        })
    }
    pub(super) fn motion(&mut self, s: &Settings, x: i32, work: Rect) -> bool {
        let (lo, hi, step, prev) = self.range;
        let (start, width) = self.track;
        let fraction = ((x - start) as f32 / width as f32).clamp(0., 1.);
        let delta = ((lo as f32 + fraction * (hi - lo) as f32 - prev as f32) / step.max(1) as f32)
            .round() as i32;
        if self.delta == Some(delta) {
            return false;
        }
        self.delta = Some(delta);
        self.draft = s.clone();
        if delta != 0 {
            let mut session = Session::new(s);
            session.card = self.card;
            session.change(&mut self.draft, self.action, delta, work);
        }
        true
    }

    // Both click and lost mouse-up use this path. Replay only the dragged
    // control against live settings, never install the entire preview.
    pub(super) fn commit(self, s: &mut Settings, session: &mut Session, work: Rect) -> bool {
        let Some(delta) = self.delta.filter(|&d| d != 0) else {
            return false;
        };
        if range(self.action, s, self.card) != Some(self.range) {
            session.message = "Параметр изменился во время перетаскивания";
            return false;
        }
        let selected = std::mem::replace(&mut session.card, self.card);
        let changed = session.change(s, self.action, delta, work);
        session.card = selected;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_redo_preserve_desktop_moves_and_other_widget_changes() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(area);
        let mut session = Session::new(&s);
        let alpha = s.widget_alpha[0];
        assert!(session.change(&mut s, Action::Alpha, -1, area));
        s.panels[0].x -= 55;
        s.widget_alpha[1] = 45;
        let moved = s.panels[0];
        assert!(session.undo(&mut s));
        assert_eq!(s.panels[0], moved);
        assert_eq!(s.widget_alpha[0], alpha);
        assert_eq!(s.widget_alpha[1], 45);
        s.dock_set = 2;
        assert!(session.redo(&mut s));
        assert_eq!(s.dock_set, 2);
        assert_eq!(s.panels[0], moved);
        assert_eq!(s.widget_alpha[0], alpha - 5);
        assert_eq!(s.widget_alpha[1], 45);
    }
    #[test]
    fn superseded_fields_are_not_redone() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(area);
        s.widget_alpha[0] = 55;
        s.widget_glow[0] = 10;
        let mut session = Session::new(&s);
        assert!(session.change(&mut s, Action::ResetCard, 1, area));
        s.widget_alpha[0] = 85;
        assert!(session.undo(&mut s));
        assert_eq!(s.widget_alpha[0], 85);
        assert_eq!(s.widget_glow[0], 10);
        s.widget_alpha[0] = 55;
        assert!(session.redo(&mut s));
        assert_eq!(s.widget_alpha[0], 55);
        assert_eq!(s.widget_glow[0], 0);
    }
    #[test]
    fn slider_applies_only_its_control_and_rejects_conflicting_changes() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(area);
        let mut session = Session::new(&s);
        let mut slider = Slider::begin(&s, Action::Alpha, 2, false).unwrap();
        slider.motion(&s, 243, area);
        s.dock_set = 3;
        s.widget_alpha[1] = 60;
        assert!(slider.commit(&mut s, &mut session, area));
        assert_eq!(session.card, 0);
        assert_eq!(s.widget_alpha[2], 40);
        assert_eq!(s.widget_alpha[1], 60);
        assert_eq!(s.dock_set, 3);
        let mut slider = Slider::begin(&s, Action::Alpha, 2, false).unwrap();
        slider.motion(&s, 495, area);
        s.widget_alpha[2] = 70;
        assert!(!slider.commit(&mut s, &mut session, area));
        assert!(!session.undo(&mut s));
        assert_eq!(s.widget_alpha[2], 70);
    }
    #[test]
    fn card_order_and_saved_favorites_keep_their_ids() {
        let area = Rect::new(0, 0, 1920, 1080);
        let mut s = Settings::new(area);
        s.favorites = vec![
            "Card(3)".into(),
            "New(30)".into(),
            "New(191)".into(),
            "Extra(8)".into(),
            "Extra(9)".into(),
            "Extra(10)".into(),
            "Extra(11)".into(),
            "Extra(14)".into(),
        ];
        let mut v = View::new(&s);
        v.search.start(true);
        let favorites: Vec<_> = v
            .search
            .results(&s, &v.session)
            .into_iter()
            .map(|r| r.action)
            .collect();
        assert_eq!(favorites, [Action::Extra(9), Action::Extra(11)]);
        for id in CARD_IDS {
            assert_eq!(v.session.card, id);
            assert!(!CARDS[id].short.is_empty());
            v.session.change(&mut s, Action::PickCard, 1, area);
        }
        assert_eq!(v.session.card, 0);
    }

    #[test]
    fn retired_routes_cannot_reopen_from_search_or_old_ids() {
        let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
        let mut v = View::new(&s);
        for tab in [23, 37] {
            assert!(!ORDER.contains(&tab));
            v.select(tab);
            assert_eq!(v.tab, 0);
        }
        v.search.start(false);
        for q in ["плеер", "музыка", "исполнитель", "обложка", "music"]
        {
            v.search.query = q.into();
            assert!(v.search.results(&s, &v.session).is_empty(), "{q}");
        }
        s.favorites = vec!["Music".into(), "MusicPulse".into()];
        v.search.start(true);
        assert_eq!(v.search.results(&s, &v.session).len(), 2);
    }
    #[test]
    fn nested_search_favorite_and_undo() {
        let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
        let mut v = View::new(&s);
        v.search.start(false);
        v.search.query = "часы колонка".into();
        v.open_result(&s);
        assert_eq!((v.tab, v.page), (2, 2));
        v.session.star(&mut s, Action::Glow);
        v.search.start(true);
        let result = v.search.results(&s, &v.session);
        assert!(!result.is_empty() && result.iter().all(|r| r.action == Action::Glow));
        assert!(v.session.undo(&mut s));
        assert!(s.favorites.is_empty());
    }
    #[test]
    fn settings_keyboard_layout_and_card_specific_favorites() {
        let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
        let mut v = View::new(&s);
        v.search.start(false);
        v.search.query = "gjujlf".into();
        assert!(v
            .search
            .results(&s, &v.session)
            .iter()
            .any(|r| r.action == Action::Card(2)));
        v.search.query = "часы колонка".into();
        assert!(v.search_click(&mut s, 854, 134));
        v.search.start(true);
        let list = v.search.results(&s, &v.session);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].card, Some(0));
        v.open_result(&s);
        assert_eq!((v.session.card, v.page), (0, 2));
    }
    #[test]
    fn slider_draft() {
        let a = Rect::new(0, 0, 1920, 1080);
        let s = Settings::new(a);
        let mut d = Slider::begin(&s, Action::SoundVolume, 0, false).unwrap();
        assert!(d.motion(&s, 520, a));
        assert_eq!(d.draft.sound_volume, 100);
        assert_ne!(s.sound_volume, 100);
    }

    #[test]
    #[ignore]
    fn preview_tools() {
        let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") else {
            return;
        };
        let f = Fonts::load().unwrap();
        let mut s = Settings::new(Rect::new(0, 0, 1920, 1080));
        let mut v = View::new(&s);
        v.select(3);
        s.spectrum_style = 1;
        v.compare = Some(206);
        for id in 60..62 {
            v.draw(&s, &f, &rows_for(3, &s, 1, 0))
                .save_png(std::path::PathBuf::from(&dir).join(format!("center-{id}.png")))
                .unwrap();
            v.search.start(false);
            v.search.query = "колонка".into();
        }
    }
}
