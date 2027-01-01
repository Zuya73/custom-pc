//! An allowlist, not a command interpreter. Never pass typed text to a shell.
use super::*;
#[derive(Clone, Copy)]
enum Action {
    Group(usize),
    Settings,
    Folders,
    Favorites,
    Flyout(usize),
}
const COMMANDS: [(&str, &str, Action); 13] = [
    ("/работа", "Закрепления рабочего набора", Action::Group(1)),
    ("/игры", "Игровая панель", Action::Group(2)),
    ("/общение", "Мессенджеры", Action::Group(3)),
    ("/медиа", "Мультимедиа", Action::Group(4)),
    ("/все", "Все закрепления", Action::Group(0)),
    ("/настройки", "Открыть настройки Neon", Action::Settings),
    ("/папки", "Папки приложений", Action::Folders),
    ("/избранное", "Избранные папки", Action::Favorites),
    ("/микшер", "Уровни звука приложений", Action::Flyout(5)),
    ("/звук", "Громкость", Action::Flyout(2)),
    ("/сеть", "Быстрые настройки", Action::Flyout(1)),
    ("/события", "Уведомления Neon", Action::Flyout(3)),
    ("/календарь", "Текущий месяц", Action::Flyout(4)),
];
pub(super) fn item(i: usize) -> (&'static str, &'static str) {
    let (s, label, _) = COMMANDS[i];
    (s, label)
}
impl Launcher {
    pub(super) fn commands(&self) -> bool {
        self.query.trim_start().starts_with('/')
    }
    pub(super) fn filter_commands(&mut self) {
        let q = self.query.trim().to_lowercase();
        self.results = COMMANDS
            .iter()
            .enumerate()
            .filter_map(|(i, (key, _, _))| key.starts_with(&q).then_some(i))
            .collect();
        self.answer = None;
        self.selected = 0;
        self.failed = false;
        self.dirty = true;
        self.hits.clear();
    }
    pub(super) fn run_command(&mut self, i: usize) -> bool {
        let Some((_, _, action)) = COMMANDS.get(i) else {
            return false;
        };
        match *action {
            Action::Group(n) => crate::events::set_dock_group(n),
            Action::Settings => crate::events::open_center(),
            Action::Flyout(n) => self.pending_panel = Some(n),
            Action::Folders => {
                self.query.clear();
                self.view = View::All;
                self.switch_folders();
                return false;
            }
            Action::Favorites => {
                self.load_dirs();
                self.favorite_index = 0;
                self.favorites = true;
                self.dirty = true;
                return false;
            }
        }
        true
    }
    pub fn history(&mut self, enabled: bool) {
        self.history = enabled;
        if !enabled {
            self.recent_jobs.clear();
        }
        if !enabled && !self.recent.is_empty() {
            self.recent.clear();
            self.filter()
        }
    }
}
#[test]
fn commands_do_not_turn_paths_or_parameters_into_actions() {
    let mut m = Launcher::new();
    for s in ["/cmd", "/звук /s", "/игры.exe", "/shutdown", "//example"] {
        m.query = s.into();
        m.filter();
        assert!(m.results.is_empty());
        assert!(!m.key(13));
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        m.query = "/".into();
        m.filter();
        assert_eq!(m.results.len(), COMMANDS.len());
        m.draw(&Fonts::load().unwrap(), &[], None)
            .save_png(std::path::PathBuf::from(dir).join("commands15.png"))
            .unwrap();
    }
    m.query = "/МиК".into();
    m.filter();
    assert_eq!(m.results.len(), 1);
    assert!(m.key(13));
    assert_eq!(m.pending_panel.take(), Some(5));
    m.recent.push("sample".into());
    m.history(false);
    assert!(m.recent.is_empty());
}
