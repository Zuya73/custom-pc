//! Editing state and setting changes, including confirmation and undo snapshots.
use super::{
    city_dialog, journal, layout_editor, new_settings, studio, theme_file, Action, Command,
    PanelMode, Rect, Settings, CARD_IDS, FRAME_RATES, HWND, SCALES, STYLES, THEMES,
};

pub(super) fn cycle<T: Copy + PartialEq>(choices: &[T], value: T, dir: i32) -> T {
    let i = choices.iter().position(|v| *v == value).unwrap_or_default();
    choices[(i as i32 + dir).rem_euclid(choices.len() as i32) as usize]
}

// The tray, desktop and automatic profiles can edit the same settings while
// the window stays open. Undo only values still owned by this operation.
struct Edit {
    before: Settings,
    after: Settings,
}

impl Edit {
    fn reverse(self, current: &mut Settings) -> Option<Self> {
        let next = current.reverting(&self.before, &self.after)?;
        if next == *current {
            return None;
        }
        // Redo exactly what this undo changed, including partially superseded edits.
        Some(Self {
            before: std::mem::replace(current, next),
            after: current.clone(),
        })
    }
}

pub(super) struct Session {
    pub(super) log: journal::Page,
    pub(super) point: usize,
    pub(super) city: Option<city_dialog::Editor>,
    pub(super) server: Option<studio::ServerEdit>,
    redo: Vec<Edit>,
    history: std::collections::VecDeque<Edit>,
    pub(super) command: Option<Command>,
    pub(super) card: usize,
    pub(super) editor: layout_editor::Editor,
    pub(super) owner: HWND,
    pub(super) dialog: Option<std::sync::mpsc::Receiver<theme_file::Reply>>,
    pub(super) before: Settings,
    pub(super) slot: usize,
    pub(super) confirm: Option<Action>,
    pub(super) message: &'static str,
}

impl Session {
    pub(super) fn new(cfg: &Settings) -> Self {
        Self {
            card: 0,
            log: Default::default(),
            point: 0,
            city: None,
            server: None,
            redo: Vec::new(),
            history: Default::default(),
            command: None,
            editor: Default::default(),
            owner: std::ptr::null_mut(),
            dialog: None,
            before: cfg.clone(),
            slot: 1,
            confirm: None,
            message: "Изменения применяются сразу",
        }
    }
    pub(super) fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub(super) fn remember(&mut self, before: Settings, after: &Settings) {
        if before == *after {
            return;
        }
        self.redo.clear();
        if self.history.len() == 40 {
            self.history.pop_front();
        }
        self.history.push_back(Edit {
            before,
            after: after.clone(),
        });
    }
    pub(super) fn undo(&mut self, s: &mut Settings) -> bool {
        if self.dialog.is_some() {
            return false;
        }
        while let Some(old) = self.history.pop_back() {
            let Some(inverse) = old.reverse(s) else {
                continue;
            };
            self.redo.push(inverse);
            self.clear();
            self.message = "Последнее изменение отменено";
            return true;
        }
        self.message = "Нет изменений для отмены";
        false
    }
    pub(super) fn redo(&mut self, s: &mut Settings) -> bool {
        if self.dialog.is_some() {
            return false;
        }
        while let Some(next) = self.redo.pop() {
            let Some(inverse) = next.reverse(s) else {
                continue;
            };
            self.history.push_back(inverse);
            self.clear();
            self.message = "Изменение повторено";
            return true;
        }
        self.message = "Нет изменений для повтора";
        false
    }
    pub(super) fn clear(&mut self) {
        self.message = "Изменения применяются сразу";
        self.confirm = None;
    }
    pub(super) fn change(
        &mut self,
        s: &mut Settings,
        action: Action,
        dir: i32,
        area: Rect,
    ) -> bool {
        use Action::*;
        if self.dialog.is_some() {
            return false;
        }
        let initial = s.clone();
        let confirmed = self.confirm == Some(action);
        self.clear();
        if matches!(
            action,
            Reset | Store | Recall | New(123) | Invoke(Command::Unbind)
        ) && !confirmed
        {
            self.confirm = Some(action);
            self.message = match action {
                New(123) => "Нажмите ещё раз, чтобы очистить журнал",
                Reset => "Нажмите ещё раз для сброса настроек",
                Invoke(Command::Unbind) => "Повторите для удаления активной или последней привязки",
                Store => "Нажмите ещё раз для перезаписи профиля",
                _ => "Нажмите ещё раз для загрузки профиля",
            };
            return false;
        }
        let step = |n: u8, amount: i32, min: i32, max: i32| {
            (n as i32 + dir * amount).clamp(min, max) as u8
        };
        match action {
            New(id) => new_settings::change(self, s, id, dir, area),
            Invoke(cmd) => self.command = Some(cmd),
            SyncRefresh => s.sync_refresh = !s.sync_refresh,
            DockEffects => s.dock_effects = !s.dock_effects,
            FocusBorder => s.focus_border = !s.focus_border,
            AudioPulse => s.music_pulse = !s.music_pulse,
            BassCards => s.bass_cards = !s.bass_cards,
            FileShelf => s.file_shelf = !s.file_shelf,
            Explorer => s.explorer_style = !s.explorer_style,
            GameHud => s.game_hud = !s.game_hud,
            SoundFx => s.sound_fx = !s.sound_fx,
            SoundVolume => s.sound_volume = step(s.sound_volume, 5, 0, 100),
            Lock(i) if i < 3 => s.locked[i] = !s.locked[i],
            Lock(_) => return false,
            ClockFormat => s.clock_12h = !s.clock_12h,
            DateFormat => s.short_date = !s.short_date,
            City => self.city = Some(city_dialog::Editor::new(&s.weather_city)),
            DayNames => s.relative_days = !s.relative_days,
            PickCard => self.card = cycle(&CARD_IDS, self.card, dir),
            Weight => {
                s.widget_font[self.card] =
                    (s.widget_font[self.card] as i32 + dir).rem_euclid(3) as u8
            }
            Glow => s.widget_glow[self.card] = step(s.widget_glow[self.card], 5, 0, 100),
            Alpha => s.widget_alpha[self.card] = step(s.widget_alpha[self.card], 5, 40, 100),
            Group => {
                s.stacks[self.card] = (s.stacks[self.card] as i32 + dir).rem_euclid(5) as u8;
                if s.stacks[self.card] != 0 {
                    s.column[self.card] = false;
                }
            }
            ResetCard => {
                s.widget_alpha[self.card] = 100;
                s.widget_font[self.card] = 0;
                s.widget_glow[self.card] = 0;
                s.widget_line[self.card] = 14;
                s.widget_blur[self.card] = 0;
                s.widget_zoom[self.card] = 100;
                s.widget_radius[self.card] = None;
                s.widget_accent[self.card] = None;
            }
            DockWidth => s.dock_width = (s.dock_width + dir * 2).clamp(38, 58),
            DockHeight => s.dock_height = (s.dock_height + dir).clamp(40, 48),
            DockMargin => s.dock_margin = (s.dock_margin + dir).clamp(0, 28),
            Caps => s.caps_osd = !s.caps_osd,
            Language => s.language_osd = !s.language_osd,
            DesktopToggle => s.desktop_toggle = !s.desktop_toggle,
            DesktopGlow => s.desktop_glow = !s.desktop_glow,
            DesktopIcons => s.desktop_icons = !s.desktop_icons,
            Shortcuts => s.shortcuts = !s.shortcuts,
            Clipboard => s.clipboard_history = !s.clipboard_history,
            Scene => s.scene = (s.scene as i32 + dir).rem_euclid(6) as u8,
            ApplyScene => {
                s.restore_scene();
                s.preset(s.scene as usize);
                self.message = "Сценарий применён · откат в разделе восстановления";
            }
            AutoScenes => s.auto_scenes = !s.auto_scenes,
            Unbind => {
                s.scene_apps[s.scene as usize].clear();
                self.message = "Привязка удалена";
            }
            SaveGame | ForgetGame => {
                let options = matches!(action, SaveGame).then(|| s.game_defaults());
                self.dialog = Some(theme_file::start(
                    self.owner,
                    theme_file::Request::Game(options),
                    s,
                ));
                self.message = "Выберите .exe игры без запуска";
            }
            Bind => {
                self.dialog = Some(theme_file::start(self.owner, theme_file::Request::Bind, s));
                self.message = "Выберите программу без запуска";
            }
            EditorCard => self.editor.cycle(s, dir),
            Accent => {
                s.gradient.clear();
                s.theme_override = false;
                s.accent = (s.accent as i32 + dir).rem_euclid(THEMES.len() as i32) as u8;
            }
            Notifications => s.notifications = !s.notifications,
            Radius => s.radius = step(s.radius, 1, 0, 32),
            Background => s.card_opacity = step(s.card_opacity, 5, 40, 100),
            Acrylic => s.acrylic = !s.acrylic,
            Snap => s.snap = !s.snap,
            Grid => s.grid = !s.grid,
            StepSize => s.grid_step = (s.grid_step + dir * 2).clamp(4, 48),
            Extra(i) => {
                if CARD_IDS.contains(&(i + 4)) {
                    s.extra[i] = !s.extra[i];
                }
            }
            Notes => crate::extras::edit_notes(),
            VolumeOsd => s.volume_osd = !s.volume_osd,
            GameMode => s.game_mode = !s.game_mode,
            Cursors => {
                let mode = if !s.neon_cursors {
                    0
                } else if s.system_cursors {
                    2
                } else {
                    1
                };
                let next = (mode + dir).rem_euclid(3);
                s.neon_cursors = next != 0;
                s.system_cursors = next == 2;
            }
            Switcher => s.switcher = !s.switcher,
            LiveWallpaper => {
                s.live_wallpaper = !(s.live_wallpaper && s.accent == 4);
                if s.live_wallpaper {
                    s.accent = 4;
                }
            }
            SnapNow => {
                s.align_grid(crate::layer::work_for);
                self.message = "Видимые карточки выровнены по сетке";
            }
            Limit(i) => s.temp_limits[i] = (s.temp_limits[i] + dir).clamp(35, 110),
            Updates => {
                s.release_notifications = !s.release_notifications;
                if !s.release_notifications {
                    s.auto_update = false;
                }
            }
            Preload => {
                s.auto_update = !s.auto_update;
                if s.auto_update {
                    s.release_notifications = true;
                }
            }
            Releases => {
                if !crate::launch::open(std::path::Path::new(
                    "https://github.com/Zuya73/custom-pc/releases",
                )) {
                    self.message = "Не удалось открыть GitHub Releases"
                }
            }
            Color | Export | Import => {
                let request = match action {
                    Color => theme_file::Request::Color,
                    Export => theme_file::Request::Export,
                    _ => theme_file::Request::Import,
                };
                self.dialog = Some(theme_file::start(self.owner, request, s));
                self.message = "Выберите параметры в открывшемся окне";
            }
            Motion => s.animations = !s.animations,
            Rate => s.fps = cycle(&FRAME_RATES, s.fps, dir),
            Economy => {
                s.fps = 30;
                s.animations = false;
                s.media_only = true;
            }
            Balanced => {
                s.fps = 60;
                s.animations = true;
                s.media_only = false;
            }
            Mode => {
                s.panel_mode = cycle(
                    &[PanelMode::Custom, PanelMode::Classic, PanelMode::Stock],
                    s.panel_mode,
                    dir,
                )
            }
            WinKey => s.win_key = !s.win_key,
            Weather => s.show_weather = !s.show_weather,
            Frame => s.dock = !s.dock,
            Islands => s.islands = !s.islands,
            Logo => s.logo = !s.logo,
            Start => s.start = !s.start,
            Tray => s.overflow = !s.overflow,
            Scale => {
                let i = SCALES.iter().position(|n| *n == s.scale).unwrap_or(6);
                let next = (i as i32 + dir).clamp(0, SCALES.len() as i32 - 1);
                s.resize(SCALES[next as usize], area, false, crate::layer::work_for);
            }
            Card(i) if i < 3 => s.hidden[i] = !s.hidden[i],
            Card(_) => return false,
            Align => {
                s.extra_pos.fill(None);
                s.resize(s.scale, area, true, crate::layer::work_for);
            }
            Equalizer => s.audio = !s.audio,
            Media => s.media_only = !s.media_only,
            Style => {
                s.spectrum_style =
                    (s.spectrum_style as i32 + dir).rem_euclid(STYLES.len() as i32) as u8
            }
            Height => s.spectrum_height = step(s.spectrum_height, 5, 30, 100),
            Opacity => s.spectrum_opacity = step(s.spectrum_opacity, 5, 20, 100),
            Sensitivity => s.sensitivity = step(s.sensitivity, 10, 50, 200),
            Decay => s.spectrum_decay = (s.spectrum_decay as i32 + dir * 10).clamp(60, 300) as u16,
            Profile => self.slot = cycle(&[1, 2, 3], self.slot, dir),
            Store => {
                self.message = if s.save_profile(self.slot).is_ok() {
                    "Профиль сохранён"
                } else {
                    "Не удалось сохранить профиль"
                }
            }
            Recall => match Settings::profile(self.slot, area, crate::layer::work_for) {
                Some(mut saved) => {
                    saved.auto_update = s.auto_update;
                    saved.release_notifications = s.release_notifications;
                    *s = saved;
                    self.message = "Профиль загружен"
                }
                None => self.message = "Профиль пуст или повреждён",
            },
            Undo => {
                *s = self.before.clone();
                s.resize(s.scale, area, false, crate::layer::work_for);
                self.message = "Настройки восстановлены"
            }
            Stock => s.panel_mode = PanelMode::Stock,
            Reset => {
                *s = Settings::new(area);
                self.message = "Настройки сброшены"
            }
        }
        if initial == *s {
            return false;
        }
        self.remember(initial, s);
        true
    }
}
