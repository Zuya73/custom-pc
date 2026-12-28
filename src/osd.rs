//! Short read-only overlays for system output changes.
//! The audio worker never creates playback streams or modifies endpoint volume.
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
fn scan() -> windows::core::Result<(Output, Option<IAudioEndpointVolume>)> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let default = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok();
        let current = default.as_ref().and_then(device_id);
        let volume = default
            .as_ref()
            .and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok());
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
        Ok((Output { names, current }, volume))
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
fn observe(refresh: Receiver<()>, events: Sender<Event>) {
    let mut previous: Option<Output> = None;
    let mut level = None;
    let mut volume = None;
    let mut next = Instant::now();
    loop {
        if Instant::now() >= next {
            next = Instant::now() + Duration::from_secs(3);
            if let Ok((info, device)) = scan() {
                if let Some(old) = &previous {
                    if let Some(change) = info.change(old) {
                        if events.send(change).is_err() {
                            break;
                        }
                    }
                    if info.current != old.current {
                        level = None;
                    }
                }
                previous = Some(info);
                volume = device;
            }
        }
        if let Some(value) = volume.as_ref().and_then(read) {
            if level.replace(value).is_some_and(|old| old != value)
                && events.send(Event::Volume(value)).is_err()
            {
                break;
            }
        }
        match refresh.recv_timeout(Duration::from_millis(110)) {
            Ok(()) => next = Instant::now() + Duration::from_millis(200),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
struct Worker {
    refresh: SyncSender<()>,
    events: Receiver<Event>,
}
impl Worker {
    fn new() -> Self {
        let (refresh, rx) = sync_channel(1);
        let (tx, events) = channel();
        std::thread::spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                observe(rx, tx);
                CoUninitialize();
            }
        });
        Self { refresh, events }
    }
}
struct Overlay {
    event: Event,
    shown: Instant,
    changed: Instant,
    rect: Rect,
    alpha: u8,
}
pub struct Osd {
    layer: Layer,
    worker: Option<Worker>,
    view: Option<Overlay>,
}
impl Osd {
    pub fn new() -> Self {
        Self {
            layer: Layer::new("Neon · Звук", false),
            worker: None,
            view: None,
        }
    }
    pub fn hide(&mut self) {
        self.layer.hide();
        self.worker = None;
        self.view = None;
    }
    pub fn devices_changed(&mut self) {
        if let Some(w) = &self.worker {
            let _ = w.refresh.try_send(());
        }
    }
    pub fn tick(&mut self, f: &Fonts, enabled: bool) -> bool {
        if !enabled {
            self.hide();
            return false;
        }
        let worker = self.worker.get_or_insert_with(Worker::new);
        let mut dirty = false;
        while let Ok(event) = worker.events.try_recv() {
            let now = Instant::now();
            let a = area();
            let rect = Rect::new(a.x + (a.w - 336) / 2, a.y + 28, 336, 76).fit(a);
            let mut shown = now;
            if let Some(view) = &self.view {
                if matches!(event, Event::Volume(_)) && matches!(view.event, Event::Volume(_)) {
                    shown = view.shown;
                }
            }
            self.view = Some(Overlay {
                event,
                shown,
                changed: now,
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
        let animated = crate::ui::animations_enabled();
        let progress = if animated {
            (view.shown.elapsed().as_secs_f32().min(duration - elapsed) / 0.18).clamp(0., 1.)
        } else {
            1.
        };
        let ease = 1. - (1. - progress).powi(3);
        let pos = Rect {
            y: view.rect.y - ((1. - ease) * 12.).round() as i32,
            ..view.rect
        };
        let alpha = (ease * 255.).max(1.) as u8;
        let pulse = device && animated && elapsed < 0.7;
        if dirty || pulse {
            let img = paint(f, &view.event, if pulse { elapsed / 0.7 } else { 1. });
            self.layer.upload(pos, &img, alpha);
        } else if view.alpha != alpha {
            self.layer.present(pos, alpha);
        }
        view.alpha = alpha;
        self.layer.place(pos, HWND_TOPMOST);
        pulse || progress < 1.
    }
}
fn paint(f: &Fonts, event: &Event, pulse: f32) -> Pixmap {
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
                (77., 25.),
                15.,
                0.,
                if *mute { PINK } else { WHITE },
            );
            text(
                &mut b,
                &f.semibold,
                &format!("{level}%"),
                (285., 25.),
                16.,
                0.,
                ICE,
            );
            let length = 2.84 * (*level as f32);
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
            let (out, vol) = scan().unwrap();
            assert!(vol.as_ref().and_then(read).is_some());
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
        let img = paint(&f, &event, 0.5);
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            img.save_png(std::path::PathBuf::from(dir).join(format!("osd-{n}.png")))
                .unwrap();
        }
    }
}
