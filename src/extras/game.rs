use super::*;
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::*,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, HWND_TOPMOST},
};
fn duration(t: u64) -> String {
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
struct Session {
    pid: u32,
    start: Instant,
}
#[derive(Default)]
pub(super) struct Gaming {
    active: Option<crate::config::GameOptions>,
    hud: Option<Layer>,
    session: Option<Session>,
    due: Option<Instant>,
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
    let usage = |j: usize| stats.usage[j].map(|n| format!("{n}%"));
    let metric = |j: usize, t: Option<i32>| t.map(|v| format!("{v}°")).or_else(|| usage(j));
    let items = [
        (
            stats
                .fps
                .map(|v| format!("{v} FPS"))
                .or_else(|| usage(2).map(|v| format!("RAM  {v}"))),
            ICE,
        ),
        (metric(0, stats.cpu_c).map(|v| format!("CPU  {v}")), WHITE),
        (metric(1, stats.gpu_c).map(|v| format!("GPU  {v}")), PINK),
        (Some(duration(secs)), LILAC),
    ];
    let count = items.iter().filter(|v| v.0.is_some()).count() as f32;
    for (i, (name, c)) in items
        .into_iter()
        .filter_map(|(n, c)| Some((n?, c)))
        .enumerate()
    {
        let x = 5. + 410. * (i as f32 + 0.5) / count;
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
        if !cfg.game_hud && cfg.game_profiles.is_empty() {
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
            || (cfg.game_hud && recognized(&current, &cfg.scene_apps[0], fullscreen, s.fps));
        if g.session
            .as_ref()
            .is_some_and(|old| old.pid != pid && (identified || process(old.pid).is_none()))
        {
            g.session = None;
        }
        if g.session.is_none() && identified {
            g.session = Some(Session { pid, start: now });
        }
        let Some(session) = g.session.as_ref().filter(|v| v.pid == pid) else {
            if let Some(w) = g.hud.as_mut() {
                w.hide()
            }
            return;
        };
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
fn game_detection_for_hud() {
    assert!(recognized(
        "C:/Steam/steamapps/common/Test/x.exe",
        "",
        true,
        None
    ));
    assert!(recognized("C:/Games/X.exe", r"c:\games\x.exe", false, None));
    assert!(!recognized("chrome.exe", "", true, Some(60)));
    assert!(!recognized("explorer.exe", "", false, None));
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
