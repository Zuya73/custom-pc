//! Virtual folders reference entries in the current Start index. A stored path
//! can never add a new executable or change a Windows shortcut.
use super::*;
pub(super) const PREFIX: &str = "Мои · ";
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Collections(Vec<(PathBuf, String)>);
impl Collections {
    pub(super) fn read() -> Self {
        let hall = crate::config::folder().join("start-folders.json");
        let mut c: Self = fs::read(hall)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        c.0.retain(|(path, name)| path.is_absolute() && valid(name));
        c
    }
    pub(super) fn find(&self, path: &Path) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == path).map(|p| p.1.as_str())
    }
    pub(super) fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.0.iter().map(|(_, n)| n.clone()).collect();
        names.sort();
        names.dedup();
        names.truncate(20);
        names
    }
    fn assign(&mut self, path: &Path, name: Option<&str>) -> bool {
        if !path.is_absolute() || name.is_some_and(|s| !valid(s)) {
            return false;
        }
        if let Some(s) = name {
            let names = self.names();
            if names.len() >= 20 && !names.iter().any(|n| n == s) {
                return false;
            }
        }
        self.0.retain(|(p, _)| p != path);
        if let Some(s) = name {
            self.0.push((path.to_owned(), s.to_owned()))
        }
        true
    }
    pub(super) fn save(&mut self, path: &Path, name: Option<&str>) -> bool {
        let mut copy = Self::read();
        if !copy.assign(path, name) {
            return false;
        }
        let dir = crate::config::folder();
        let tmp = dir.join("start-folders.tmp");
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(&dir)?;
            fs::write(&tmp, serde_json::to_vec(&copy)?)?;
            fs::rename(&tmp, dir.join("start-folders.json"))
        };
        if write().is_err() {
            return false;
        }
        *self = copy;
        true
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 26
        && !s
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '&'))
}
impl Launcher {
    pub fn manage(
        &mut self,
        path: PathBuf,
        h: windows_sys::Win32::Foundation::HWND,
        p: windows_sys::Win32::Foundation::POINT,
        apps: &mut dock_apps::Apps,
    ) {
        self.custom = Collections::read();
        let names = self.custom.names();
        let selected = self.custom.find(&path);
        let cmd = apps.pin_entry(&path, h, p, &names, selected);
        match cmd {
            2 => {
                self.creating = Some((path, String::new()));
                self.failed = false;
                self.hits.clear()
            }
            3 => {
                self.update_folder(path, None);
            }
            10..=29 => {
                if let Some(name) = names.get((cmd - 10) as usize) {
                    self.update_folder(path, Some(name));
                }
            }
            _ => {}
        }
        self.dirty = true;
    }
    fn update_folder(&mut self, path: PathBuf, name: Option<&str>) {
        if !self.custom.save(&path, name) {
            self.failed = true;
            return;
        }
        self.creating = None;
        self.query.clear();
        self.view = name
            .map(|s| View::Folder(format!("{PREFIX}{s}")))
            .unwrap_or(View::Folders);
        self.hits.clear();
        self.filter()
    }
    pub(super) fn edit_folder(&mut self, vk: u32) {
        self.dirty = true;
        match vk {
            27 => {
                self.creating = None;
                self.failed = false
            }
            8 => {
                if let Some((_, name)) = &mut self.creating {
                    name.pop();
                    self.failed = false;
                }
            }
            13 => {
                if let Some((path, name)) = self.creating.clone() {
                    self.update_folder(path, Some(name.trim()))
                }
            }
            _ => {}
        }
    }
}
#[test]
fn folders_are_exclusive_and_never_resolve_as_launch_targets() {
    let p = Path::new(r"C:\Apps\demo.lnk");
    let mut c = Collections::default();
    assert!(c.assign(p, Some("Код")));
    assert!(!c.assign(p, Some("../bad")));
    assert!(c.assign(p, Some("Игры")));
    assert_eq!(c.names(), ["Игры"]);
    let mut m = Launcher::new();
    m.custom = c;
    m.view = View::Folder(format!("{PREFIX}Игры"));
    m.filter();
    assert!(m.results.is_empty());
    m.entries.push(Entry {
        name: "A".into(),
        folded: "a".into(),
        path: p.to_owned(),
    });
    m.filter();
    assert_eq!(m.results, vec![0]);
    assert!(m.custom.assign(p, None));
    m.filter();
    assert!(m.results.is_empty())
}
