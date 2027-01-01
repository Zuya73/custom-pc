//! Native endpoint control for volume keys, plus output device notifications.
use crate::{
    config::Rect,
    draw::{
        circle, edge, fill, gradient, line, round, solid, text, Fonts, ICE, LILAC, PALE, PINK,
        WHITE,
    },
    layer::{area, Layer},
};
use std::{
    collections::BTreeMap,
    sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender},
    time::{Duration, Instant},
};
use tiny_skia::{PathBuilder, Pixmap, Transform};
use windows::{
    core::GUID,
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::*,
        UI::Shell::PropertiesSystem::PROPERTYKEY,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOPMOST;

pub(crate) fn device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let p = device.GetId().ok()?;
        if p.is_null() {
            return None;
        }
        let id = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        id
    }
}
pub(crate) fn device_name(device: &IMMDevice) -> Option<String> {
    // PKEY_Device_FriendlyName from the Windows property system.
    const NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    unsafe {
        device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&NAME))
            .ok()
            .map(|v| v.to_string())
            .filter(|s| !s.is_empty())
    }
}
type Level = (u8, bool);
#[derive(Debug, PartialEq)]
enum Event {
    Volume(Level),
    Device(&'static str, String),
}
#[derive(Default)]
struct Output {
    names: BTreeMap<String, String>,
    current: Option<String>,
}
impl Output {
    fn change(&self, old: &Self) -> Option<Event> {
        for (id, name) in &self.names {
            if !old.names.contains_key(id) {
                return Some(Event::Device("Подключено", name.clone()));
            }
        }
        for (id, name) in &old.names {
            if !self.names.contains_key(id) {
                return Some(Event::Device("Отключено", name.clone()));
            }
        }
        if self.current != old.current {
            if let Some(name) = self.current.as_ref().and_then(|id| self.names.get(id)) {
                return Some(Event::Device("Вывод звука", name.clone()));
            }
        }
        None
    }
}
fn inventory(
    devices: &IMMDeviceEnumerator,
    current: Option<String>,
) -> windows::core::Result<Output> {
    unsafe {
        let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut names = BTreeMap::new();
        for index in 0..list.GetCount()? {
            let device = list.Item(index)?;
            if let Some(id) = device_id(&device) {
                names.insert(
                    id,
                    device_name(&device).unwrap_or_else(|| "Аудиовыход".to_owned()),
                );
            }
        }
        Ok(Output { names, current })
    }
}
// The notification inventory can race a hot unplug. Only the default endpoint
// determines key ownership, even if a different device disappears mid-scan.
fn publish_endpoint(
    ready: &AtomicBool,
    level: Option<Level>,
    list: impl FnOnce() -> windows::core::Result<Output>,
) -> windows::core::Result<Output> {
    ready.store(level.is_some(), Ordering::Release);
    list()
}
fn scan(ready: &AtomicBool) -> windows::core::Result<Output> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
                .inspect_err(|_| ready.store(false, Ordering::Release))?;
        let default = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok();
        let level = default
            .as_ref()
            .and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok())
            .as_ref()
            .and_then(read);
        publish_endpoint(ready, level, || {
            inventory(&devices, default.as_ref().and_then(device_id))
        })
    }
}
fn read(v: &IAudioEndpointVolume) -> Option<Level> {
    unsafe {
        Some((
            (v.GetMasterVolumeLevelScalar().ok()?.clamp(0., 1.) * 100.).round() as u8,
            v.GetMute().ok()?.as_bool(),
        ))
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Command {
    Refresh,
    Louder,
    Quieter,
    Toggle,
}
fn target(level: Level, command: Command) -> Level {
    match command {
        Command::Louder => (level.0.saturating_add(2).min(100), false),
        Command::Quieter => (level.0.saturating_sub(2), false),
        Command::Toggle => (level.0, !level.1),
        Command::Refresh => level,
    }
}
// Re-resolve the default playback device at key time, including after an
// endpoint change. Never create an audio stream or invoke the shell flyout.
fn adjust(cmd: Command) -> Option<Level> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let d = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None).ok()?;
        let before = read(&v)?;
        let after = target(before, cmd);
        if after.0 != before.0 {
            v.SetMasterVolumeLevelScalar(after.0 as f32 / 100., std::ptr::null())
                .ok()?;
        }
        if after.1 != before.1 {
            v.SetMute(after.1, std::ptr::null()).ok()?;
        }
        read(&v)
    }
}
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
#[derive(Clone)]
struct Route {
    tx: SyncSender<Command>,
    ready: Arc<AtomicBool>,
}
thread_local! {
    static ROUTE: std::cell::RefCell<Option<Route>>=const{std::cell::RefCell::new(None)};
    static HELD:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};
    static PASSED:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};
}
pub(crate) fn reset_volume_keys() {
    HELD.set(0);
    PASSED.set(0);
}
// Called on the UI thread by the binding. Keep COM, rendering and waits out
// of the keyboard callback. Only consume a press accepted by a live worker.
pub fn volume_key(key: u16, down: bool, modified: bool) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let (bit, command) = match key {
        VK_VOLUME_UP => (1, Command::Louder),
        VK_VOLUME_DOWN => (2, Command::Quieter),
        VK_VOLUME_MUTE => (4, Command::Toggle),
        _ => return false,
    };
    let held = HELD.get();
    if !down {
        HELD.set(held & !bit);
        PASSED.set(PASSED.get() & !bit);
        return held & bit != 0;
    }
    // Keep auto-repeat and key-up with the same handler. Otherwise changing a
    // modifier or filling the queue mid-press brings up both volume overlays.
    if PASSED.get() & bit != 0 {
        return false;
    }
    let repeat = held & bit != 0;
    if repeat && (modified || command == Command::Toggle) {
        return true;
    }
    let accepted = !modified
        && ROUTE.with_borrow(|slot| {
            slot.as_ref().is_some_and(|r| {
                // A temporary endpoint outage should not hand a held key over
                // to Windows. A fresh press still falls back immediately.
                if !r.ready.load(Ordering::Acquire) {
                    return repeat;
                }
                match r.tx.try_send(command) {
                    Ok(()) => true,
                    Err(std::sync::mpsc::TrySendError::Full(_)) => repeat,
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => false,
                }
            })
        });
    if accepted {
        HELD.set(held | bit);
    } else {
        // The worker may go away when the endpoint is disconnected.
        HELD.set(held & !bit);
        PASSED.set(PASSED.get() | bit);
    }
    accepted
}
pub const CHANGED: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 18;
fn observe(
    refresh: Receiver<Command>,
    events: Sender<Event>,
    ready: Arc<AtomicBool>,
    ui_thread: u32,
) {
    let mut previous: Option<Output> = None;
    let mut next = Instant::now();
    loop {
        if Instant::now() >= next {
            next = Instant::now() + Duration::from_secs(3);
            let was_ready = ready.load(Ordering::Acquire);
            if let Ok(info) = scan(&ready) {
                if let Some(change) = previous.as_ref().and_then(|old| info.change(old)) {
                    if events.send(change).is_err() {
                        break;
                    }
                }
                previous = Some(info);
            }
            if was_ready && !ready.load(Ordering::Acquire) {
                // Retry a transient endpoint transition once, then return to idle polling.
                next = Instant::now() + Duration::from_millis(200);
            }
        }
        match refresh.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Command::Refresh) => next = next.min(Instant::now() + Duration::from_millis(200)),
            Ok(cmd) => match adjust(cmd) {
                Some(value) => {
                    if events.send(Event::Volume(value)).is_err() {
                        break;
                    }
                    // Interrupt the idle wait after the endpoint has acknowledged the command.
                    unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                            ui_thread, CHANGED, 0, 0,
                        );
                    }
                }
                None => {
                    ready.store(false, Ordering::Release);
                    next = next.min(Instant::now() + Duration::from_millis(200));
                }
            },
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
struct Worker {
    route: Route,
    events: Receiver<Event>,
    bound: bool,
}
impl Worker {
    fn new() -> Self {
        let ui_thread = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        let (cmd, rx) = sync_channel(32);
        let (tx, events) = channel();
        let ready = Arc::new(AtomicBool::new(false));
        let route = Route {
            tx: cmd,
            ready: ready.clone(),
        };
        std::thread::spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                observe(rx, tx, ready, ui_thread);
                CoUninitialize();
            }
        });
        Self {
            route,
            events,
            bound: false,
        }
    }
    fn bind(&mut self, enabled: bool) {
        if self.bound != enabled {
            self.bound = enabled;
            reset_volume_keys();
            ROUTE.set(enabled.then(|| self.route.clone()));
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.bind(false);
    }
}

fn overlay_progress(initial: f32, elapsed: f32, duration: f32) -> f32 {
    (initial + crate::motion::scaled(elapsed) / 0.18)
        .min(crate::motion::scaled(duration - elapsed) / 0.18)
        .clamp(0., 1.)
}
#[test]
fn volume_steps_reverse_fade_without_flashing() {
    let fading = overlay_progress(0., 1.54, 1.6);
    assert!(fading > 0. && fading < 1.);
    assert_eq!(overlay_progress(fading, 0., 1.6), fading);
    assert!(overlay_progress(fading, 0.01, 1.6) > fading);
    assert_eq!(overlay_progress(fading, 0.5, 1.6), 1.);
    assert_eq!(overlay_progress(fading, 1.6, 1.6), 0.);
}
struct Overlay {
    event: Event,
    initial_progress: f32,
    progress: f32,
    changed: Instant,
    rect: Rect,
    alpha: u8,
    from: f32,
}
pub struct Osd {
    layer: Layer,
    worker: Option<Worker>,
    view: Option<Overlay>,
}
impl Overlay {
    fn position(&self, animated: bool) -> f32 {
        if let Event::Volume((level, _)) = self.event {
            let u = if animated {
                (crate::motion::scaled(self.changed.elapsed().as_secs_f32()) / 0.075).min(1.)
            } else {
                1.
            };
            level as f32 + (self.from - level as f32) * (1. - u).powi(3)
        } else {
            0.
        }
    }
}
impl Osd {
    pub fn new() -> Self {
        Self {
            layer: Layer::new("Neon · Звук", true),
            worker: None,
            view: None,
        }
    }
    pub fn hide(&mut self) {
        self.layer.hide();
        self.worker = None;
        self.view = None;
    }
    pub fn owns(&self, h: windows_sys::Win32::Foundation::HWND) -> bool {
        self.view.is_some() && self.layer.hwnd == h
    }
    pub fn dismiss(&mut self) {
        self.layer.hide();
        self.view = None;
    }
    pub fn devices_changed(&mut self) {
        if let Some(w) = &self.worker {
            let _ = w.route.tx.try_send(Command::Refresh);
        }
    }
    pub fn tick(&mut self, f: &Fonts, notify: bool, volume: bool) -> bool {
        if !notify && !volume {
            self.hide();
            return false;
        }
        let worker = self.worker.get_or_insert_with(Worker::new);
        worker.bind(volume);
        let allowed = |event: &Event| match event {
            Event::Volume(_) => volume,
            Event::Device(..) => notify,
        };
        if self.view.as_ref().is_some_and(|v| !allowed(&v.event)) {
            self.layer.hide();
            self.view = None;
        }
        let mut dirty = false;
        while let Ok(event) = worker.events.try_recv() {
            if !allowed(&event) {
                continue;
            }
            let now = Instant::now();
            let a = area();
            let rect = Rect::new(a.x + (a.w - 336) / 2, a.y + 28, 336, 76).fit(a);
            let mut initial_progress = 0.;
            let mut from = if let Event::Volume((value, _)) = event {
                value as f32
            } else {
                0.
            };
            if let Some(view) = &self.view {
                if matches!(event, Event::Volume(_)) && matches!(view.event, Event::Volume(_)) {
                    initial_progress = view.progress;
                    from = view.position(crate::motion::animations_enabled());
                }
            }
            self.view = Some(Overlay {
                event,
                initial_progress,
                progress: initial_progress,
                changed: now,
                from,
                rect,
                alpha: 0,
            });
            dirty = true;
        }
        let Some(view) = &mut self.view else {
            return false;
        };
        let device = matches!(view.event, Event::Device(..));
        let duration = if device { 3.4 } else { 1.6 };
        let elapsed = view.changed.elapsed().as_secs_f32();
        if elapsed >= duration {
            self.layer.hide();
            self.view = None;
            return false;
        }
        let animated = crate::motion::animations_enabled();
        let progress = if animated {
            overlay_progress(view.initial_progress, elapsed, duration)
        } else {
            1.
        };
        view.progress = progress;
        let ease = 1. - (1. - progress).powi(3);
        let pos = Rect {
            y: view.rect.y - ((1. - ease) * 12.).round() as i32,
            ..view.rect
        };
        let alpha = (ease * 255.).max(1.) as u8;
        let motion = crate::motion::scaled(elapsed);
        let pulse = device && animated && motion < 0.7;
        let moving = animated && matches!(view.event,Event::Volume((v,_)) if v as f32!=view.from);
        if dirty || pulse || moving {
            let position = view.position(animated);
            if motion >= 0.075 || !animated {
                view.from = position;
            }
            let img = paint(
                f,
                &view.event,
                if pulse { motion / 0.7 } else { 1. },
                position,
            );
            self.layer.upload(pos, &img, alpha);
        } else if view.alpha != alpha {
            self.layer.present(pos, alpha);
        }
        view.alpha = alpha;
        self.layer.place(pos, HWND_TOPMOST);
        pulse || moving || progress < 1.
    }
}
fn paint(f: &Fonts, event: &Event, pulse: f32, position: f32) -> Pixmap {
    let mut b = Pixmap::new(336, 76).unwrap();
    let t = Transform::identity();
    let body = round(2., 2., 332., 72., 19.);
    fill(
        &mut b,
        &body,
        &gradient(
            0.,
            0.,
            332.,
            72.,
            &[[45, 27, 64, 253], [26, 18, 44, 252], [17, 13, 31, 255]],
        ),
        t,
    );
    line(&mut b, &body, &edge(332., 72.), 1.4, t);
    match event {
        Event::Volume((level, mute)) => {
            text(
                &mut b,
                &f.semibold,
                if *mute {
                    "Без звука"
                } else {
                    "Громкость"
                },
                (103., 25.),
                15.,
                0.,
                if *mute { PINK } else { WHITE },
            );
            text(
                &mut b,
                &f.semibold,
                &format!("{level}%"),
                (260., 25.),
                16.,
                0.,
                ICE,
            );
            let mut speaker = PathBuilder::new();
            speaker.move_to(26., 22.);
            speaker.line_to(30., 22.);
            speaker.line_to(36., 17.);
            speaker.line_to(36., 33.);
            speaker.line_to(30., 28.);
            speaker.line_to(26., 28.);
            speaker.close();
            fill(&mut b, &speaker.finish().unwrap(), &solid(ICE), t);
            let mut waves = PathBuilder::new();
            if *mute {
                waves.move_to(40., 22.);
                waves.line_to(46., 28.);
                waves.move_to(46., 22.);
                waves.line_to(40., 28.);
            } else {
                waves.move_to(39., 21.);
                waves.quad_to(44., 25., 39., 29.);
                waves.move_to(42., 18.);
                waves.quad_to(51., 25., 42., 32.);
            }
            line(
                &mut b,
                &waves.finish().unwrap(),
                &solid(if *mute { PINK } else { ICE }),
                1.6,
                t,
            );
            let mut arrow = PathBuilder::new();
            arrow.move_to(297., 23.);
            arrow.line_to(303., 29.);
            arrow.line_to(309., 23.);
            line(&mut b, &arrow.finish().unwrap(), &solid(LILAC), 1.7, t);
            let length = 2.84 * position;
            fill(
                &mut b,
                &round(26., 46., 284., 7., 3.5),
                &solid([73, 54, 94, 255]),
                t,
            );
            if length > 1. {
                let ink = if *mute {
                    solid([148, 128, 169, 255])
                } else {
                    gradient(26., 46., 284., 0., &[ICE, LILAC, PINK])
                };
                fill(&mut b, &round(26., 46., length, 7., 3.5), &ink, t);
            }
            circle(
                &mut b,
                26. + length,
                49.5,
                7.,
                if *mute { LILAC } else { WHITE },
                t,
            );
        }
        Event::Device(title, name) => {
            let ink = if *title == "Отключено" {
                PINK
            } else {
                ICE
            };
            circle(&mut b, 41., 38., 18., [112, 74, 172, 112], t);
            let ring = PathBuilder::from_circle(41., 38., 18. + pulse * 12.).unwrap();
            line(
                &mut b,
                &ring,
                &solid([ink[0], ink[1], ink[2], ((1. - pulse) * 195.) as u8]),
                2.,
                t,
            );
            for (i, len) in [5., 10., 7., 4.].into_iter().enumerate() {
                fill(
                    &mut b,
                    &round(32. + 5. * i as f32, 38. - len, 3., 2. * len, 1.5),
                    &solid(ink),
                    t,
                );
            }
            crate::launcher::label(&mut b, f, title, (77, 24, 235), 14., ink);
            crate::launcher::label(&mut b, f, name, (77, 49, 235), 15., PALE);
        }
    }
    b
}
#[test]
fn device_event_changes() {
    let mut before = Output::default();
    let mut after = Output::default();
    after.names.insert("id".into(), "Output".into());
    assert_eq!(
        after.change(&before),
        Some(Event::Device("Подключено", "Output".into()))
    );
    assert_eq!(
        before.change(&after),
        Some(Event::Device("Отключено", "Output".into()))
    );
    before.names = after.names.clone();
    after.current = Some("id".into());
    assert_eq!(
        after.change(&before),
        Some(Event::Device("Вывод звука", "Output".into()))
    );
    assert_eq!(after.change(&after), None);
}
#[test]
#[ignore = "reads the default Windows endpoint without changing any levels"]
fn read_only_osd() {
    let count = std::thread::spawn(|| unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let count = {
            let ready = AtomicBool::new(false);
            let out = scan(&ready).unwrap();
            assert!(ready.load(Ordering::Acquire));
            out.names.len()
        };
        CoUninitialize();
        count
    })
    .join()
    .unwrap();
    assert!(count > 0);
    let f = Fonts::load().unwrap();
    for (n, event) in [
        Event::Volume((73, false)),
        Event::Volume((0, true)),
        Event::Device("Подключено", "USB Audio Device".to_owned()),
    ]
    .into_iter()
    .enumerate()
    {
        let img = paint(
            &f,
            &event,
            0.5,
            if let Event::Volume((n, _)) = event {
                n as f32
            } else {
                0.
            },
        );
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            img.save_png(std::path::PathBuf::from(dir).join(format!("osd-{n}.png")))
                .unwrap();
        }
    }
}

#[cfg(test)]
mod controls {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    #[test]
    fn suspended_shortcuts_forget_missed_volume_releases() {
        let (tx, rx) = sync_channel(2);
        let mut worker = Worker {
            route: Route {
                tx,
                ready: Arc::new(AtomicBool::new(true)),
            },
            events: channel().1,
            bound: false,
        };
        worker.bind(true);
        assert!(volume_key(VK_VOLUME_MUTE, true, false));
        assert_eq!(rx.try_recv(), Ok(Command::Toggle));
        assert!(!volume_key(VK_VOLUME_UP, true, true));

        // Fullscreen on a secondary display suspends the shortcuts but keeps
        // the primary display's audio worker alive. Both releases go elsewhere.
        crate::winkey::Binding::default().sync(crate::winkey::Keys::off(), std::ptr::null_mut());
        assert!(volume_key(VK_VOLUME_MUTE, true, false));
        assert_eq!(rx.try_recv(), Ok(Command::Toggle));
        assert!(volume_key(VK_VOLUME_UP, true, false));
        assert_eq!(rx.try_recv(), Ok(Command::Louder));
    }

    #[test]
    fn transient_endpoint_loss_does_not_split_one_press_between_two_overlays() {
        let (tx, rx) = sync_channel(1);
        let ready = Arc::new(AtomicBool::new(true));
        let mut worker = Worker {
            route: Route {
                tx,
                ready: ready.clone(),
            },
            events: channel().1,
            bound: false,
        };
        worker.bind(true);
        assert!(volume_key(VK_VOLUME_DOWN, true, false));
        assert_eq!(rx.try_recv(), Ok(Command::Quieter));
        ready.store(false, Ordering::Release);
        assert!(volume_key(VK_VOLUME_DOWN, true, false));
        assert!(rx.try_recv().is_err());
        ready.store(true, Ordering::Release);
        assert!(volume_key(VK_VOLUME_DOWN, true, false));
        assert_eq!(rx.try_recv(), Ok(Command::Quieter));
        assert!(volume_key(VK_VOLUME_DOWN, false, false));
        ready.store(false, Ordering::Release);
        assert!(!volume_key(VK_VOLUME_DOWN, true, false));
        assert!(!volume_key(VK_VOLUME_DOWN, false, false));
    }

    #[test]
    fn inventory_failure_keeps_volume_keys_only_for_a_working_output() {
        let (tx, rx) = sync_channel(1);
        let ready = Arc::new(AtomicBool::new(false));
        let mut worker = Worker {
            route: Route {
                tx,
                ready: ready.clone(),
            },
            events: channel().1,
            bound: false,
        };
        worker.bind(true);
        assert!(publish_endpoint(&ready, Some((100, false)), || {
            assert!(volume_key(VK_VOLUME_DOWN, true, false));
            Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ))
        })
        .is_err());
        assert!(volume_key(VK_VOLUME_DOWN, false, false));
        assert_eq!(rx.try_recv(), Ok(Command::Quieter));
        assert!(volume_key(VK_VOLUME_UP, true, false));
        assert!(volume_key(VK_VOLUME_UP, false, false));
        assert_eq!(rx.try_recv(), Ok(Command::Louder));
        publish_endpoint(&ready, None, || Ok(Output::default())).unwrap();
        assert!(!volume_key(VK_VOLUME_UP, true, false));
        assert!(!volume_key(VK_VOLUME_UP, false, false));
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn held_volume_key_never_switches_overlays_on_modifiers_or_queue_pressure() {
        let (tx, rx) = sync_channel(1);
        let mut w = Worker {
            route: Route {
                tx,
                ready: Arc::new(AtomicBool::new(true)),
            },
            events: channel().1,
            bound: false,
        };
        w.bind(true);
        assert!(volume_key(VK_VOLUME_UP, true, false));
        assert!(volume_key(VK_VOLUME_UP, true, false));
        assert!(volume_key(VK_VOLUME_UP, true, true));
        assert_eq!(rx.try_recv(), Ok(Command::Louder));
        assert!(volume_key(VK_VOLUME_UP, false, true));
        assert!(!volume_key(VK_VOLUME_DOWN, true, true));
        assert!(!volume_key(VK_VOLUME_DOWN, true, false));
        assert!(!volume_key(VK_VOLUME_DOWN, false, false));
        assert!(rx.try_recv().is_err());
        assert!(volume_key(VK_VOLUME_DOWN, true, false));
        drop(rx);
        assert!(!volume_key(VK_VOLUME_DOWN, true, false));
        assert!(!volume_key(VK_VOLUME_DOWN, false, false));
    }
    #[test]
    fn safe_bounds_and_mute() {
        assert_eq!(target((99, false), Command::Louder), (100, false));
        assert_eq!(target((0, false), Command::Quieter), (0, false));
        assert_eq!(target((64, true), Command::Louder), (66, false));
        assert_eq!(target((64, true), Command::Toggle), (64, false));
        assert_eq!(target((64, false), Command::Toggle), (64, true));
    }
    #[test]
    fn key_route_suppresses_only_accepted_media_presses() {
        let (tx, rx) = sync_channel(2);
        let ready = Arc::new(AtomicBool::new(false));
        let mut w = Worker {
            route: Route {
                tx,
                ready: ready.clone(),
            },
            events: channel().1,
            bound: false,
        };
        w.bind(true);
        assert!(!volume_key(VK_VOLUME_UP, true, false));
        ready.store(true, Ordering::Release);
        assert!(!volume_key(VK_VOLUME_UP, true, true));
        assert!(!volume_key(VK_VOLUME_UP, false, false));
        assert!(!volume_key(VK_MEDIA_NEXT_TRACK, true, false));
        for (key, cmd) in [
            (VK_VOLUME_UP, Command::Louder),
            (VK_VOLUME_DOWN, Command::Quieter),
            (VK_VOLUME_MUTE, Command::Toggle),
        ] {
            assert!(volume_key(key, true, false));
            assert!(volume_key(key, true, false));
            assert!(volume_key(key, false, false));
            assert_eq!(rx.try_recv(), Ok(cmd));
            if cmd != Command::Toggle {
                assert_eq!(rx.try_recv(), Ok(cmd));
            }
            assert!(rx.try_recv().is_err());
        }
        w.bind(false);
        assert!(!volume_key(VK_VOLUME_DOWN, true, false));
        w.bind(true);
        drop(rx);
        assert!(!volume_key(VK_VOLUME_DOWN, true, false));
    }
    #[test]
    #[ignore = "interactive default audio endpoint; read only"]
    fn real_worker_connects_and_releases_keys() {
        let mut worker = Worker::new();
        worker.bind(true);
        let started = Instant::now();
        while !worker.route.ready.load(Ordering::Acquire)
            && started.elapsed() < Duration::from_secs(4)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(worker.route.ready.load(Ordering::Acquire));
        assert!(ROUTE.with_borrow(Option::is_some));
        drop(worker);
        assert!(ROUTE.with_borrow(Option::is_none));
    }
}

#[test]
#[ignore = "temporary overlay on a Windows desktop with a simulated volume endpoint"]
fn media_callback_uses_one_overlay() {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    if std::env::var_os("NEON_TEST_OVERFLOW").is_none() {
        return;
    }
    let _ = crate::layer::register(Some(DefWindowProcW));
    let f = Fonts::load().unwrap();
    let (tx, rx) = sync_channel(4);
    let (send, events) = channel();
    let mut osd = Osd::new();
    osd.worker = Some(Worker {
        route: Route {
            tx,
            ready: Arc::new(AtomicBool::new(true)),
        },
        events,
        bound: false,
    });
    osd.tick(&f, false, true);
    let mut value = (75, false);
    let window = osd.layer.hwnd;
    for (key, cmd) in [
        (VK_VOLUME_DOWN, Command::Quieter),
        (VK_VOLUME_UP, Command::Louder),
        (VK_VOLUME_MUTE, Command::Toggle),
        (VK_VOLUME_MUTE, Command::Toggle),
    ] {
        assert!(crate::winkey::test_media_callback(key, true));
        assert!(crate::winkey::test_media_callback(key, false));
        assert_eq!(rx.try_recv().unwrap(), cmd);
        assert!(rx.try_recv().is_err());
        value = target(value, cmd);
        send.send(Event::Volume(value)).unwrap();
        osd.tick(&f, false, true);
        assert_eq!(osd.view.as_ref().unwrap().event, Event::Volume(value));
        assert_eq!(osd.layer.hwnd, window);
        assert!(crate::layer::visible(window));
    }
    assert_eq!(value, (75, false));
    osd.tick(&f, false, false);
    assert!(!crate::layer::visible(window));
    assert!(!volume_key(VK_VOLUME_UP, true, false));
}
