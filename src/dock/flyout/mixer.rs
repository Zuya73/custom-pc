//! Per-session controls for the default playback device. All COM references
//! stay on a dedicated MTA thread, only for the lifetime of the flyout.
use super::*;
use std::collections::HashMap;
use std::sync::mpsc::RecvTimeoutError;
use windows::core::Interface;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};

pub mod bridge;
mod profiles;
const PAGE: usize = 5;
const STRIDE: i32 = 65;
const FIRST_TRACK: i32 = 103;
const START: i32 = 26;
const TRACK: i32 = 213;

#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    // Never use a PID or row index as an audio-session identifier.
    id: String,
    pub name: String,
    identity: Option<String>,
    pub active: bool,
    pub level: u8,
    pub muted: bool,
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let raw = std::path::Path::new(&full).file_stem()?.to_str()?;
        let mut chars = raw.chars();
        Some(format!(
            "{}{}",
            chars.next()?.to_uppercase(),
            chars.as_str()
        ))
    }
}

fn read(volume: &ISimpleAudioVolume) -> windows::core::Result<(u8, bool)> {
    unsafe {
        Ok((
            (volume.GetMasterVolume()?.clamp(0., 1.) * 100.).round() as u8,
            volume.GetMute()?.as_bool(),
        ))
    }
}

fn session(control: IAudioSessionControl) -> Option<(Row, ISimpleAudioVolume)> {
    unsafe {
        let state = control.GetState().ok()?;
        if state == AudioSessionStateExpired {
            return None;
        }
        let info: IAudioSessionControl2 = control.cast().ok()?;
        let volume: ISimpleAudioVolume = control.cast().ok()?;
        let (level, muted) = read(&volume).ok()?;
        let identity = info
            .GetSessionIdentifier()
            .ok()
            .filter(|s| !s.is_null())
            .and_then(|s| {
                let key = s.to_string().ok().filter(|n| !n.is_empty());
                CoTaskMemFree(Some(s.0.cast()));
                key
            });
        let value = info.GetSessionInstanceIdentifier().ok()?;
        if value.is_null() {
            return None;
        }
        let id = value.to_string();
        CoTaskMemFree(Some(value.0.cast()));
        let id = id.ok().filter(|s| !s.is_empty())?;
        let name = if info.IsSystemSoundsSession().0 == 0 {
            "Системные звуки".to_owned()
        } else {
            let pid = info.GetProcessId().ok()?;
            // The visualizer's WASAPI loopback session never plays sound.
            if pid == std::process::id() {
                return None;
            }
            process_name(pid).unwrap_or_else(|| format!("Процесс {pid}"))
        };
        Some((
            Row {
                identity,
                id,
                name,
                active: state == AudioSessionStateActive,
                level,
                muted,
            },
            volume,
        ))
    }
}
type Controls = HashMap<String, ISimpleAudioVolume>;
fn scan() -> windows::core::Result<(Vec<Row>, Controls)> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        let mut rows = Vec::new();
        let mut controls = HashMap::new();
        for index in 0..sessions.GetCount()? {
            let Some((row, volume)) = sessions.GetSession(index).ok().and_then(session) else {
                continue;
            };
            controls.insert(row.id.clone(), volume);
            rows.push(row);
        }
        // Never reorder the controls just because an app went silent.
        rows.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        distinguish(&mut rows);
        Ok((rows, controls))
    }
}

fn distinguish(rows: &mut [Row]) {
    for group in rows.chunk_by_mut(|a, b| a.name == b.name) {
        if group.len() > 1 {
            for (i, row) in group.iter_mut().enumerate() {
                row.name.push_str(&format!("  ·  {}", i + 1));
            }
        }
    }
}

enum Change {
    Set(u8),
    Toggle,
}
struct Request {
    id: String,
    change: Change,
}
enum Update {
    Snapshot(Option<Vec<Row>>),
    Level(String, u8, bool),
    Failed,
}
fn apply(row: &Request, controls: &Controls) -> Option<Update> {
    let volume = controls.get(&row.id)?;
    unsafe {
        match row.change {
            Change::Set(n) => volume
                .SetMasterVolume(n.min(100) as f32 / 100., null())
                .ok()?,
            Change::Toggle => volume
                .SetMute(!volume.GetMute().ok()?.as_bool(), null())
                .ok()?,
        }
    }
    let (level, muted) = read(volume).ok()?;
    Some(Update::Level(row.id.clone(), level, muted))
}
fn worker(rx: Receiver<Request>, tx: Sender<Update>) {
    let mut controls = Controls::new();
    let mut next = Instant::now();
    loop {
        let now = Instant::now();
        if now >= next {
            let rows = scan().ok().map(|(rows, live)| {
                controls = live;
                rows
            });
            if rows.is_none() {
                controls.clear();
            }
            if tx.send(Update::Snapshot(rows)).is_err() {
                break;
            }
            next = Instant::now() + Duration::from_secs(1);
        }
        let first = match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(m) => m,
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => continue,
        };
        let mut batch = vec![first];
        for m in rx.try_iter() {
            if let Some(last) = batch.last_mut() {
                if m.id == last.id
                    && matches!(last.change, Change::Set(_))
                    && matches!(m.change, Change::Set(_))
                {
                    *last = m;
                    continue;
                }
            }
            batch.push(m);
        }
        for change in batch {
            let result = apply(&change, &controls).unwrap_or(Update::Failed);
            if tx.send(result).is_err() {
                return;
            }
        }
    }
}

pub struct Mixer {
    send: Sender<Request>,
    recv: Receiver<Update>,
    rows: Vec<Row>,
    page: usize,
    status: Option<&'static str>,
    drag: Option<(String, u8)>,
    slot: usize,
    message: Option<(String, Instant)>,
}
impl Mixer {
    pub fn new() -> Self {
        let (send, rx) = channel();
        let (tx, recv) = channel();
        std::thread::spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                worker(rx, tx);
                CoUninitialize();
            } else {
                let _ = tx.send(Update::Snapshot(None));
            }
        });
        Self {
            send,
            recv,
            rows: Vec::new(),
            page: 0,
            status: Some("Загрузка…"),
            drag: None,
            slot: 0,
            message: None,
        }
    }
    pub fn height(&self) -> i32 {
        205 + STRIDE * self.rows.len().clamp(1, PAGE) as i32
    }
    fn pages(&self) -> usize {
        self.rows.len().div_ceil(PAGE).max(1)
    }
    pub fn scroll(&mut self, up: bool) {
        if self.drag.is_none() {
            self.page = if up {
                self.page.saturating_sub(1)
            } else {
                (self.page + 1).min(self.pages() - 1)
            };
        }
    }
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        if self
            .message
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed().as_secs() >= 4)
        {
            self.message = None;
            changed = true;
        }
        while let Ok(update) = self.recv.try_recv() {
            match update {
                Update::Snapshot(Some(rows)) => {
                    if let Some((id, _)) = &self.drag {
                        if rows.iter().any(|row| row.id == *id) {
                            // Keep the grabbed slider under the pointer.
                            continue;
                        }
                        // A session or device can disappear during the gesture.
                        // Never let the next movement target a replacement row.
                        self.drag = None;
                    }
                    changed |= self.rows != rows || self.status.is_some();
                    self.rows = rows;
                    self.page = self.page.min(self.pages() - 1);
                    self.status = None;
                }
                Update::Snapshot(None) => {
                    self.drag = None;
                    self.rows.clear();
                    self.page = 0;
                    self.status = Some("Устройство недоступно");
                    changed = true;
                }
                Update::Level(id, n, m) => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.id == id) {
                        if self.drag.as_ref().is_none_or(|(owner, _)| *owner != id) {
                            row.level = n;
                        }
                        row.muted = m;
                        changed = true;
                    }
                }
                Update::Failed => {
                    self.status = Some("Не удалось изменить");
                    changed = true;
                }
            }
        }
        changed
    }
    pub fn down(&mut self, x: i32, y: i32) -> bool {
        for (i, row) in self
            .rows
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let track = FIRST_TRACK + i as i32 * STRIDE;
            if (253..=338).contains(&x) && (track - 33..=track + 3).contains(&y) {
                let _ = self.send.send(Request {
                    id: row.id.clone(),
                    change: Change::Toggle,
                });
                break;
            }
            if (15..=249).contains(&x) && y.abs_diff(track) <= 15 {
                self.drag = Some((row.id.clone(), 101));
                return true;
            }
        }
        false
    }
    pub fn drag(&mut self, x: i32) {
        let Some((id, last)) = self.drag.as_mut() else {
            return;
        };
        let n = position(x);
        if n == *last {
            return;
        }
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == *id) {
            if self
                .send
                .send(Request {
                    id: id.clone(),
                    change: Change::Set(n),
                })
                .is_ok()
            {
                *last = n;
                row.level = n;
            } else {
                self.drag = None;
                self.status = Some("Устройство недоступно");
            }
        }
    }
    pub fn up(&mut self) {
        self.drag = None;
    }
    pub fn paint(&self, b: &mut Pixmap, f: &Fonts, hover: Option<(i32, i32)>) {
        let button = |b: &mut Pixmap, label: &str, x: i32, y: i32, w: i32, active: bool| {
            let hot = hover.is_some_and(|(a, c)| a >= x && a < x + w && c >= y && c < y + 36);
            let ink = if active {
                [225, 60, 158, if hot { 174 } else { 106 }]
            } else {
                [171, 131, 229, if hot { 106 } else { 44 }]
            };
            fill(
                b,
                &round(x as f32, y as f32, w as f32, 36., 10.),
                &solid(ink),
                T,
            );
            text(
                b,
                &f.semibold,
                label,
                ((x + w / 2) as f32, (y + 18) as f32),
                14.,
                0.,
                if hot || active { WHITE } else { PALE },
            );
        };
        text(b, &f.semibold, "Микшер", (178., 25.), 18., 0., WHITE);
        let page = format!("Аудиосеансы   ·   {} / {}", self.page + 1, self.pages());
        text(
            b,
            &f.semibold,
            self.status
                .or_else(|| self.message.as_ref().map(|(s, _)| s.as_str()))
                .unwrap_or(&page),
            (178., 48.),
            13.,
            0.,
            if self.status.is_some() { PINK } else { LILAC },
        );
        if self.pages() > 1 {
            button(b, "‹", 16, 16, 42, false);
            button(b, "›", 298, 16, 42, false);
        }
        if self.rows.is_empty() {
            text(
                b,
                &f.semibold,
                "Нет доступных аудиосеансов",
                (178., 92.),
                16.,
                0.,
                PALE,
            );
        }
        for (i, row) in self
            .rows
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let y = FIRST_TRACK + i as i32 * STRIDE;
            let active = row.active && !row.muted;
            circle(
                b,
                26.,
                (y - 24) as f32,
                3.,
                if active { PINK } else { LILAC },
                T,
            );
            crate::launcher::label(
                b,
                f,
                &row.name,
                (38, y - 24, 148),
                14.,
                if active { WHITE } else { PALE },
            );
            text(
                b,
                &f.semibold,
                &format!("{}%", row.level),
                (218., (y - 24) as f32),
                14.,
                0.,
                ICE,
            );
            let y = y as f32;
            let len = TRACK as f32 * row.level as f32 / 100.;
            fill(
                b,
                &round(START as f32, y - 3., TRACK as f32, 6., 3.),
                &solid([73, 54, 94, 255]),
                T,
            );
            if len > 1. {
                let pigment = if row.muted {
                    solid([148, 128, 169, 255])
                } else {
                    gradient(START as f32, y, TRACK as f32, 0., &[ICE, LILAC, PINK])
                };
                fill(b, &round(START as f32, y - 3., len, 6., 3.), &pigment, T);
            }
            circle(
                b,
                START as f32 + len,
                y,
                7.,
                if row.muted { LILAC } else { WHITE },
                T,
            );
            button(
                b,
                if row.muted {
                    "Включить"
                } else {
                    "Выключить"
                },
                253,
                y as i32 - 33,
                85,
                row.muted,
            );
        }
        for (i, s) in ["Работа", "Игры", "Медиа"].into_iter().enumerate() {
            button(
                b,
                s,
                18 + i as i32 * 109,
                self.height() - 143,
                101,
                i == self.slot,
            );
        }
        button(b, "Сохранить уровни", 18, self.height() - 99, 155, false);
        button(b, "Применить", 183, self.height() - 99, 155, false);
        button(b, "Назад", 18, self.height() - 55, 113, false);
        button(b, "Микшер Windows", 139, self.height() - 55, 199, false);
    }
}
fn position(x: i32) -> u8 {
    (((x - START).clamp(0, TRACK) * 100 + TRACK / 2) / TRACK) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sandbox() -> (Mixer, Receiver<Request>, Sender<Update>) {
        let (send, rx) = channel();
        let (tx, recv) = channel();
        let rows = (1..=8)
            .map(|id| Row {
                id: id.to_string(),
                name: "Тест".into(),
                identity: Some(format!("test-{id}")),
                level: ((id * 17) % 101) as u8,
                muted: id == 1,
                active: id < 5,
            })
            .collect();
        (
            Mixer {
                send,
                recv,
                rows,
                page: 0,
                status: None,
                drag: None,
                slot: 0,
                message: None,
            },
            rx,
            tx,
        )
    }
    #[test]
    fn mixer_drag_keeps_other_updates_and_stops_when_session_disappears() {
        let (mut m, rx, tx) = sandbox();
        assert!(m.down(38, FIRST_TRACK));
        m.drag(START + TRACK);
        assert_eq!(rx.try_recv().unwrap().id, "1");
        tx.send(Update::Level("2".into(), 80, false)).unwrap();
        tx.send(Update::Level("1".into(), 15, false)).unwrap();
        assert!(m.tick());
        assert_eq!(m.rows[0].level, 100);
        assert_eq!(m.rows[1].level, 80);
        tx.send(Update::Snapshot(Some(m.rows[1..].to_vec())))
            .unwrap();
        assert!(m.tick());
        assert!(m.drag.is_none());
        assert_eq!(m.rows[0].id, "2");
        m.drag(START);
        assert!(rx.try_recv().is_err());
        assert_eq!(m.rows[0].level, 80);
        assert!(m.down(38, FIRST_TRACK));
        tx.send(Update::Snapshot(None)).unwrap();
        assert!(m.tick());
        assert!(m.rows.is_empty() && m.drag.is_none());
    }

    #[test]
    fn mixer_disconnected_worker_never_reports_an_unapplied_level() {
        let (mut m, rx, _tx) = sandbox();
        drop(rx);
        assert!(m.down(38, FIRST_TRACK));
        m.drag(START + TRACK);
        assert_eq!(m.rows[0].level, 17);
        assert!(m.drag.is_none() && m.status.is_some());
    }

    #[test]
    fn mixer_profiles_render() {
        let (mut m, rx, _) = sandbox();
        let h = m.height();
        assert!(m.profile_click(143, h - 125));
        assert_eq!(m.slot, 1);
        assert!(rx.try_recv().is_err());
        let mut b = Pixmap::new(356, h as u32).unwrap();
        b.fill(tiny_skia::Color::from_rgba8(25, 16, 43, 255));
        m.paint(&mut b, &Fonts::load().unwrap(), Some((150, h - 120)));
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            b.save_png(std::path::PathBuf::from(dir).join("mixer14.png"))
                .unwrap();
        }
    }
    #[test]
    fn mixer_drag_and_toggle_target_instances() {
        let (mut m, rx, tx) = sandbox();
        distinguish(&mut m.rows);
        assert!(m.rows[1].name.ends_with('2'));
        assert!(m.down(38, FIRST_TRACK + STRIDE));
        m.drag(-1);
        m.drag(999);
        m.drag(999);
        m.scroll(false);
        assert_eq!(m.page, 0);
        let first = rx.recv().unwrap();
        assert_eq!(first.id, "2");
        assert!(matches!(first.change, Change::Set(0)));
        assert!(matches!(rx.recv().unwrap().change, Change::Set(100)));
        assert!(rx.try_recv().is_err());
        m.up();
        m.scroll(false);
        assert_eq!(m.page, 1);
        assert!(!m.down(288, FIRST_TRACK - 20));
        let mute = rx.recv().unwrap();
        assert_eq!(mute.id, "6");
        assert!(matches!(mute.change, Change::Toggle));
        tx.send(Update::Snapshot(Some(m.rows[..2].to_vec())))
            .unwrap();
        assert!(m.tick());
        assert_eq!(m.page, 0);
        tx.send(Update::Level("6".into(), 72, false)).unwrap();
        assert!(!m.tick());
        assert_eq!(m.rows[0].level, 17);
    }
    #[test]
    #[ignore = "read-only Windows audio session discovery and rendering"]
    fn mixer_read_only() {
        let _ = register(Some(DefWindowProcW));
        let mut flyout = Flyout::new();
        flyout.toggle(5);
        let mixer = flyout.mixer.as_mut().unwrap();
        let started = Instant::now();
        while !mixer.tick() && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(mixer.status.is_none());
        assert!(mixer
            .rows
            .iter()
            .all(|row| row.level <= 100 && !row.id.is_empty()));
        println!("Read {} playback sessions", mixer.rows.len());
        let f = Fonts::load().unwrap();
        let r = flyout.rect(Rect::new(0, 720, 1366, 48));
        let image = flyout.paint(&f, r);
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            let dir = std::path::PathBuf::from(dir);
            image.save_png(dir.join("popup-mixer.png")).unwrap();
            let (mut fake, _, _) = sandbox();
            distinguish(&mut fake.rows);
            flyout.mixer = Some(fake);
            let r = flyout.rect(Rect::new(0, 720, 1366, 48));
            flyout
                .paint(&f, r)
                .save_png(dir.join("popup-mixer-test.png"))
                .unwrap();
        }
        flyout.hide();
        assert!(flyout.mixer.is_none());
    }
}
