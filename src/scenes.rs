use super::Settings;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::CloseHandle, System::Threading::*, UI::WindowsAndMessaging::*,
};

pub const SCENES: [&str; 6] = ["Gaming", "Audio", "Work", "Cinema", "Night", "Showcase"];

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Restore {
    id: usize,
    before: Settings,
}

impl Settings {
    pub fn preset(&mut self, id: usize) {
        // Scope presets to presentation. Never change keybindings, launch
        // behavior, app associations, permissions or monitor coordinates.
        let (accent, fps, style, hidden, audio, alerts, opacity) = match id {
            0 => (18, 60, 2, [false, false, true, true], false, false, 100),
            1 => (3, 120, 1, [false, true, true, true], true, true, 95),
            2 => (1, 60, 0, [false, false, false, true], false, true, 100),
            3 => (20, 30, 0, [true; 4], false, false, 100),
            4 => (16, 30, 4, [false, true, false, true], true, false, 84),
            5 => (21, 144, 3, [false, false, false, true], true, true, 95),
            _ => return,
        };
        self.accent = accent;
        self.fps = fps;
        self.spectrum_style = style;
        self.hidden = hidden;
        self.audio = audio;
        self.notifications = alerts;
        self.card_opacity = opacity;
        self.animations = id != 3;
        self.show_weather = !matches!(id, 0 | 1 | 3);
        if id == 3 {
            self.extra.fill(false);
        }
        self.media_only = id == 1 || id == 4;
        self.spectrum_height = if id == 4 { 45 } else { 100 };
    }
    pub fn restore_scene(&mut self) {
        if let Some(state) = self.active_scene.take() {
            let before = state.before;
            let mut applied = before.clone();
            applied.preset(state.id);
            // Preserve explicit edits while the app was active.
            macro_rules! restore { ($($field:ident),*)=>{$(
                if self.$field==applied.$field {self.$field=before.$field;}
            )*}; }
            restore!(
                accent,
                fps,
                spectrum_style,
                hidden,
                audio,
                notifications,
                card_opacity,
                animations,
                show_weather,
                extra,
                media_only,
                spectrum_height
            );
        }
    }
    fn switch_scene(&mut self, id: Option<usize>) -> bool {
        if self.active_scene.as_ref().map(|old| old.id) == id {
            return false;
        }
        self.restore_scene();
        if let Some(id) = id {
            let before = self.clone();
            self.preset(id);
            self.active_scene = Some(Box::new(Restore { id, before }));
        }
        true
    }
    pub fn bind_scene(&mut self, path: String) {
        for s in &mut self.scene_apps {
            if s.eq_ignore_ascii_case(&path) {
                s.clear();
            }
        }
        self.scene_apps[self.scene as usize] = path;
        self.auto_scenes = true;
    }
}

pub(crate) fn foreground_path() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub fn auto_scene(s: &mut Settings) -> bool {
    thread_local! { static NEXT:Cell<Option<Instant>>=const{Cell::new(None)}; }
    if !s.auto_scenes || s.scene_apps.iter().all(String::is_empty) {
        return s.switch_scene(None);
    }
    let now = Instant::now();
    if NEXT.get().is_some_and(|t| t > now) {
        return false;
    }
    NEXT.set(Some(now + Duration::from_millis(500)));
    let id = foreground_path().and_then(|path| {
        s.scene_apps
            .iter()
            .position(|v| v.eq_ignore_ascii_case(&path))
    });
    s.switch_scene(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_scene_restores_without_chaining() {
        let mut s = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
        s.extra[9] = true;
        let before = s.clone();
        for id in 0..6 {
            assert!(s.switch_scene(Some(id)));
            assert!(!s.switch_scene(Some(id)));
            assert_eq!(s.extra[9], id != 3);
            let mut saved = s.clone();
            saved.restore_scene();
            assert!(saved == before);
        }
        s.dock_margin = 16;
        assert!(s.switch_scene(None));
        let mut expected = before;
        expected.dock_margin = 16;
        assert!(s == expected);
    }
    #[test]
    fn binding_unique_and_opt_out_restores() {
        let mut s = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
        s.bind_scene("Game.exe".into());
        s.scene = 3;
        s.bind_scene("game.EXE".into());
        assert!(s.scene_apps[0].is_empty());
        s.switch_scene(Some(3));
        s.auto_scenes = false;
        assert!(auto_scene(&mut s));
        assert_eq!(s.hidden, [false, false, false, true]);
    }
}
