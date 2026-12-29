//! Stable configuration values and desktop geometry in physical pixels.
use serde::{Deserialize, Serialize};
#[derive(Copy, Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn fit(self, a: Self) -> Self {
        Self {
            x: self.x.clamp(a.x, (a.right() - self.w).max(a.x)),
            y: self.y.clamp(a.y, (a.bottom() - self.h).max(a.y)),
            ..self
        }
    }
}
// IDs are persisted in settings, profiles, themes and layouts. Keep removed
// slots vacant so old files cannot silently remap one card to another.
pub const CARD_IDS: [usize; 15] = [0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 16, 17];
pub const RETIRED_CARDS: [usize; 3] = [12, 14, 18];
pub const SCALES: [i32; 15] = [
    65, 75, 80, 85, 90, 95, 100, 105, 110, 115, 120, 125, 130, 140, 150,
];
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelMode {
    #[default]
    Custom,
    Stock,
    Classic,
}
pub const THEMES: [&str; 30] = [
    "Neon",
    "Лёд",
    "Закат",
    "Сирень",
    "Обои",
    "Свой",
    "Сакура",
    "Матча",
    "Океан",
    "Янтарь",
    "Рубин",
    "Аврора",
    "Графит",
    "Лаванда",
    "Коралл",
    "Токио",
    "Медь",
    "Лагуна",
    "Cyber Samurai",
    "Toxic",
    "Obsidian",
    "Synthwave",
    "По времени",
    "Neon Tokyo Pro",
    "Cyber Ice",
    "Blackout",
    "Crimson",
    "Aurora",
    "Midnight Gold",
    "Holographic",
];

// Single catalog for the inspector, layout editor and native window titles.
// Index = persistent ID. Empty entries are reserved by the settings schema.
#[derive(Clone, Copy)]
pub struct Card {
    pub name: &'static str,
    pub short: &'static str,
    pub window: &'static str,
}
impl Card {
    const fn named(name: &'static str) -> Self {
        Self::new(name, name, name)
    }
    const fn new(name: &'static str, short: &'static str, window: &'static str) -> Self {
        Self {
            name,
            short,
            window,
        }
    }
}
pub const CARDS: [Card; 19] = [
    Card::named("Часы"),
    Card::new("Системный монитор", "Система", "Нагрузка"),
    Card::named("Погода"),
    Card::named(""),
    Card::named("Сеть"),
    Card::named("Диски"),
    Card::new("Заряд устройств", "Заряд", "Батареи"),
    Card::named("Загрузки"),
    Card::named("Игры"),
    Card::named("Заметки"),
    Card::named("Steam"),
    Card::named("Discord"),
    Card::named(""),
    Card::new("Быстрые действия", "Действия", "Быстрые действия"),
    Card::named(""),
    Card::named("Корзина"),
    Card::named("Процессы"),
    Card::new("Охлаждение и питание", "Охлаждение", "Охлаждение"),
    Card::named(""),
];

#[test]
fn card_identifiers_match_every_surface_and_preserve_holes() {
    let ids: Vec<_> = CARDS
        .iter()
        .enumerate()
        .filter_map(|(id, card)| {
            let active = !card.name.is_empty();
            assert_eq!(active, !card.short.is_empty());
            assert_eq!(active, !card.window.is_empty());
            assert_eq!(!active, id == 3 || RETIRED_CARDS.contains(&id));
            active.then_some(id)
        })
        .collect();
    assert_eq!(ids, CARD_IDS);
}
