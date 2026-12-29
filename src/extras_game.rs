use super::*;
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::*,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, HWND_TOPMOST},
};
#[derive(Clone, Default)]
pub(super) struct Summary {
    pub(super) name: String,
    pub(super) seconds: u64,
    pub(super) frames: u64,
    pub(super) samples: u64,
    pub(super) peak: [Option<i32>; 3],
    pub(super) hour: history::Hour,
}
impl Summary {
    fn record(&mut self, s: &Snapshot) {
        self.hour.record(Instant::now(), s);
        if let Some(v) = s.fps.filter(|v| *v > 0) {
            self.frames += u64::from(v);
            self.samples += 1;
        }
        for (old, v) in self.peak.iter_mut().zip([s.cpu_c, s.gpu_c, s.ram_c]) {
            *old = (*old).max(v);
        }
    }
    fn average(&self) -> Option<u64> {
        (self.frames + self.samples / 2).checked_div(self.samples)
    }
    pub(super) fn title(&self, fonts: &Fonts, s: f32) -> String {
        if self.name.is_empty() {
            "Последняя игра".into()
        } else {
            shorten(fonts, &self.name, s, 159.)
        }
    }
    pub(super) fn draw(&self, b: &mut Pixmap, fonts: &Fonts) {
        let s = b.width() as f32 / 412.;
        let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
            text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
        };
        if self.name.is_empty() {
            label(b, "Итоги появятся после игры", 206., 80., 17., WHITE);
            label(b, "Привязка игры в профиле Gaming", 206., 112., 14., PALE);
            return;
        }
        let fps = self.average().map_or_else(|| "—".into(), |v| v.to_string());
        label(b, &duration(self.seconds), 113., 75., 23., ICE);
        label(b, &format!("Средний FPS  {fps}"), 290., 75., 17., WHITE);
        label(b, "Пиковая температура", 206., 101., 13., PALE);
        for (i, val) in self.peak.iter().enumerate() {
            let v = val.map_or_else(|| "—".into(), |n| format!("{n}°"));
            label(
                b,
                &format!("{}  {v}", ["CPU", "GPU", "RAM"][i]),
                85. + 121. * i as f32,
                126.,
                15.,
                [ICE, LILAC, PINK][i],
            );
        }
    }
}
fn duration(t: u64) -> String {
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
struct Session {
    pid: u32,
    start: Instant,
    stats: Summary,
}
#[derive(Default)]
pub(super) struct Gaming {
    active: Option<crate::config::GameOptions>,
    hud: Option<Layer>,
    session: Option<Session>,
    due: Option<Instant>,
    pub(super) sampled: bool,
    last_window: usize,
}
fn process(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut path = [0u16; 2048];
        let mut len = path.len() as u32;
        let mut exit = 0;
        let ok = GetExitCodeProcess(h, &mut exit) != 0
            && exit == 259
            && QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&path[..len as usize]))
    }
}
fn recognized(path: &str, profile: &str, fullscreen: bool, fps: Option<u32>) -> bool {
    if path.is_empty() {
        return false;
    }
    let path = path.to_lowercase().replace('/', "\\");
    if !profile.is_empty() {
        let key = profile.trim_matches('"').to_lowercase().replace('/', "\\");
        if path == key || path.rsplit('\\').next() == Some(&key) {
            return true;
        }
    }
    if !fullscreen {
        return false;
    }
    if path.contains("\\windows\\system32\\") {
        return false;
    }
    let name = path.rsplit('\\').next().unwrap_or("");
    !matches!(
        name,
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "browser.exe"
            | "opera.exe"
            | "explorer.exe"
            | "vlc.exe"
            | "steam.exe"
            | "steamwebhelper.exe"
            | "discord.exe"
            | "neon-tokyo.exe"
    ) && (path.contains("\\steamapps\\common\\") || fps.is_some_and(|v| v > 0))
}
fn strip(fonts: &Fonts, stats: &Snapshot, secs: u64, scale: i32) -> Pixmap {
    let s = scale as f32 / 100.;
    let t = Transform::from_scale(s, s);
    let mut b = Pixmap::new((420. * s).round() as u32, (42. * s).round() as u32).unwrap();
    let pill = round(2., 2., 416., 38., 13.);
    fill(&mut b, &pill, &solid([16, 11, 30, 242]), t);
    line(&mut b, &pill, &crate::draw::edge(420., 42.), 1.4, t);
    let temp = |v: Option<i32>| v.map_or_else(|| "—".into(), |n| format!("{n}°"));
    let fps = stats.fps.map_or_else(|| "—".into(), |v| v.to_string());
    for (x, name, c) in [
        (56., format!("{fps} FPS"), ICE),
        (159., format!("CPU  {}", temp(stats.cpu_c)), WHITE),
        (261., format!("GPU  {}", temp(stats.gpu_c)), PINK),
        (363., duration(secs), LILAC),
    ] {
        text(
            &mut b,
            &fonts.semibold,
            &name,
            (x * s, 20. * s),
            15. * s,
            0.,
            c,
        );
    }
    b
}
impl Extras {
    pub(crate) fn game_mode(&self, cfg: &Settings) -> bool {
        self.gaming.active.map_or(cfg.game_mode, |v| v.economy)
    }
    pub(crate) fn game_hud(&self, cfg: &Settings) -> bool {
        self.gaming.active.map_or(cfg.game_hud, |v| v.hud)
    }
    pub(crate) fn game(&mut self, cfg: &Settings, fonts: &Fonts, s: &Snapshot, fullscreen: bool) {
        if fullscreen && self.state.mixer.sync(false) {
            self.dirty[7] = true;
        }
        if !cfg.game_hud && !cfg.extra[14] && cfg.game_profiles.is_empty() {
            self.gaming.active = None;
            if self.gaming.session.is_some() || self.gaming.hud.is_some() {
                self.gaming = Gaming::default()
            }
            return;
        }
        let now = Instant::now();
        let g = &mut self.gaming;
        let hwnd = unsafe { GetForegroundWindow() };
        if g.due.is_some_and(|at| at > now) && g.last_window == hwnd as usize {
            return;
        }
        g.last_window = hwnd as usize;
        g.due = Some(now + Duration::from_millis(500));
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        let current = process(pid).unwrap_or_default();
        g.active = cfg.game_for(&current);
        let hud = g.active.map_or(cfg.game_hud, |v| v.hud);
        let identified = g.active.is_some()
            || ((cfg.game_hud || cfg.extra[14])
                && recognized(&current, &cfg.scene_apps[0], fullscreen, s.fps));
        if g.session
            .as_ref()
            .is_some_and(|old| old.pid != pid && (identified || process(old.pid).is_none()))
        {
            let mut session = g.session.take().unwrap();
            session.stats.seconds = (now - session.start).as_secs();
            let fps = session
                .stats
                .average()
                .map_or_else(String::new, |v| format!(" · {v} FPS"));
            let peaks = session.stats.peak[..2]
                .iter()
                .enumerate()
                .filter_map(|(i, temp)| temp.map(|v| format!(" · {} {v}°", ["CPU", "GPU"][i])))
                .collect::<String>();
            self.messages.push(format!(
                "Итоги · {}{fps}{peaks}",
                duration(session.stats.seconds)
            ));
            self.state.session = session.stats;
            self.dirty[14] = true;
        }
        if g.session.is_none() && identified {
            let name = std::path::Path::new(&current)
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("Игра")
                .to_owned();
            g.session = Some(Session {
                pid,
                start: now,
                stats: Summary {
                    name,
                    ..Default::default()
                },
            });
            // The currently displayed metrics may predate this game. Start
            // aggregating when the next AIDA snapshot arrives.
            g.sampled = false;
        }
        let Some(session) = g.session.as_mut().filter(|v| v.pid == pid) else {
            // Samples collected in other foreground applications do not belong to this session.
            g.sampled = false;
            if let Some(w) = g.hud.as_mut() {
                w.hide()
            }
            return;
        };
        if g.sampled {
            session.stats.record(s);
            session.stats.seconds = (now - session.start).as_secs();
            if cfg.extra[14] {
                self.state.session = session.stats.clone();
                self.periodic[14] = true;
            }
            g.sampled = false
        }
        if !hud {
            g.hud = None;
            return;
        }
        let Some(r) = crate::layer::bounds(hwnd) else {
            if let Some(w) = g.hud.as_mut() {
                w.hide()
            }
            return;
        };
        let pic = strip(
            fonts,
            s,
            (now - session.start).as_secs(),
            cfg.scale.clamp(65, 150),
        );
        let w = g
            .hud
            .get_or_insert_with(|| Layer::new("Neon · Game HUD", false));
        let pos = Rect::new(
            r.x + (r.w - pic.width() as i32) / 2,
            r.y + if fullscreen { 14 } else { 46 },
            pic.width() as i32,
            pic.height() as i32,
        )
        .fit(crate::layer::monitor_rect(r, true));
        if w.upload(pos, &pic, 245) {
            w.place(pos, HWND_TOPMOST)
        }
    }
}
#[test]
fn game_overrides_do_not_change_global_flags() {
    let cfg = Settings::new(Rect::new(0, 0, 1920, 1080));
    let mut extras = Extras::new();
    extras.gaming.active = Some(crate::config::GameOptions {
        hud: !cfg.game_hud,
        economy: !cfg.game_mode,
    });
    assert_ne!(extras.game_mode(&cfg), cfg.game_mode);
    assert_ne!(extras.game_hud(&cfg), cfg.game_hud);
    extras.gaming.active = None;
    assert_eq!(extras.game_mode(&cfg), cfg.game_mode);
    assert_eq!(extras.game_hud(&cfg), cfg.game_hud);
}
#[test]
fn game_detection_and_sparse_fps() {
    assert!(recognized(
        "C:/Steam/steamapps/common/Test/x.exe",
        "",
        true,
        None
    ));
    assert!(recognized("C:/Games/X.exe", r"c:\games\x.exe", false, None));
    assert!(!recognized("chrome.exe", "", true, Some(60)));
    assert!(!recognized("explorer.exe", "", false, None));
    let mut g = Summary::default();
    assert_eq!(g.average(), None);
    for fps in [Some(80), None, Some(110)] {
        g.record(&Snapshot {
            fps,
            cpu_c: fps.map(|v| v as i32 / 2),
            ..Default::default()
        })
    }
    assert_eq!(g.average(), Some(95));
    assert_eq!(g.peak, [Some(55), None, None]);
}

#[test]
#[ignore = "uses Windows fonts; renders to memory only"]
fn game_hud_at_scales() {
    let fonts = Fonts::load().unwrap();
    let stats = Snapshot {
        fps: Some(144),
        cpu_c: Some(65),
        gpu_c: Some(58),
        ..Default::default()
    };
    for scale in [65, 100, 150] {
        let hud = strip(&fonts, &stats, 4593, scale);
        assert!(
            hud.pixel(hud.width() / 2, hud.height() / 2)
                .unwrap()
                .alpha()
                > 0
        );
        let missing = strip(&fonts, &Snapshot::default(), 4593, scale);
        assert_ne!(missing.data(), hud.data());
    }
}
