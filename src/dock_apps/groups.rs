//! Membership is local to Neon. Never move or modify Explorer shortcuts.
use super::*;
use std::cell::RefCell;
pub const NAMES: [&str; 5] = ["Все", "Работа", "Игры", "Общение", "Медиа"];
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Map(Vec<(PathBuf, usize)>);
thread_local! {static MAP:RefCell<Option<Map>>=const{RefCell::new(None)};}
impl Map {
    fn read() -> Self {
        std::fs::read(crate::config::folder().join("pin-groups.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn find(&self, key: &Path) -> usize {
        self.0
            .iter()
            .find(|(p, _)| p == key)
            .map(|p| p.1)
            .filter(|&i| i < NAMES.len())
            .unwrap_or_default()
    }
    fn change(&mut self, key: &Path, group: usize) {
        if group >= NAMES.len() {
            return;
        }
        self.0.retain(|(p, _)| p != key);
        if group != 0 {
            self.0.push((key.to_owned(), group));
        }
    }
}
pub fn group(app: &App) -> usize {
    let Some(key) = app.key() else { return 0 };
    MAP.with_borrow_mut(|m| m.get_or_insert_with(Map::read).find(key))
}
pub fn assign(app: &App, idx: usize) -> bool {
    let Some(key) = app.key() else { return false };
    if idx >= NAMES.len() {
        return false;
    }
    MAP.with_borrow_mut(|m| {
        let mut next = Map::read();
        next.change(key, idx);
        let dir = crate::config::folder();
        let tmp = dir.join("pin-groups.tmp");
        let save = || -> std::io::Result<()> {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(&tmp, serde_json::to_vec(&next)?)?;
            std::fs::rename(&tmp, dir.join("pin-groups.json"))
        };
        if save().is_err() {
            return false;
        }
        *m = Some(next);
        true
    })
}
pub unsafe fn submenu(menu: HMENU, app: &App) {
    if app.key().is_none() {
        return;
    }
    let sub = CreatePopupMenu();
    if sub.is_null() {
        return;
    }
    let current = group(app);
    for (i, s) in NAMES.iter().enumerate() {
        let flags = MF_STRING | if i == current { MF_CHECKED } else { 0 };
        AppendMenuW(
            sub,
            flags,
            10 + i,
            wide(if i == 0 { "Без группы" } else { s }).as_ptr(),
        );
    }
    if AppendMenuW(
        menu,
        MF_POPUP,
        sub as usize,
        wide("Группа в «Пуске»").as_ptr(),
    ) == 0
    {
        DestroyMenu(sub);
    }
}
#[test]
fn assignments_are_exclusive_and_round_trip() {
    let mut groups = Map::default();
    let key = Path::new("example.lnk");
    groups.change(key, 1);
    groups.change(key, 3);
    assert_eq!(groups.0.len(), 1);
    let mut saved: Map = serde_json::from_slice(&serde_json::to_vec(&groups).unwrap()).unwrap();
    assert_eq!(saved.find(key), 3);
    saved.change(key, 42);
    assert_eq!(saved.find(key), 3);
    saved.change(key, 0);
    assert_eq!(saved.find(key), 0);
    assert!(saved.0.is_empty());
}
