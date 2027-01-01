//! Single owner for desktop windows. UI submissions wait for a rendered first
//! frame on a helper thread. No window handle or mutable bitmap crosses threads.
use super::{
    catalog,
    effects::Effects,
    host::{Host, Screen},
    Profile, Style,
};
use crate::pacing::{period, Clock};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

enum Action {
    Apply(String, Style),
    Pause(bool),
    Disable,
    Quit,
}
type Response = Result<(), String>;
type Message = (Action, Sender<Response>);
static QUEUE: OnceLock<Sender<Message>> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
pub(crate) fn running() -> bool {
    ACTIVE.load(Ordering::Acquire)
}
pub(crate) fn paused() -> bool {
    PAUSED.load(Ordering::Acquire)
}

pub(crate) struct Session;
pub(crate) fn start() -> Option<Session> {
    let (tx, rx) = mpsc::channel();
    QUEUE.set(tx).ok()?;
    thread::Builder::new()
        .name("neon-live-desktop".into())
        .spawn(move || worker(rx))
        .ok()
        .map(|_| Session)
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(q) = QUEUE.get() {
            let (tx, rx) = mpsc::channel();
            if q.send((Action::Quit, tx)).is_ok() {
                let _ = rx.recv_timeout(Duration::from_secs(2));
            }
        }
    }
}
fn request(action: Action) -> Response {
    let (tx, rx) = mpsc::channel();
    QUEUE
        .get()
        .ok_or("Обои недоступны в безопасном режиме")?
        .send((action, tx))
        .map_err(|_| "Перезапустите Neon")?;
    rx.recv_timeout(Duration::from_secs(12))
        .map_err(|_| "Обои не ответили. Обновите список")?
}
pub(super) fn apply(file: String, style: Style) -> Response {
    request(Action::Apply(file, style))
}
pub(crate) fn playback(play: bool) -> Response {
    request(Action::Pause(!play))
}
pub(crate) fn disable() -> Response {
    request(Action::Disable)
}

struct Output {
    destinations: Vec<Screen>,
    effects: Effects,
}

// Equal resolutions share the same crop and animation buffers. Scale down
// only if the combined cost of all distinct frame buffers exceeds 4K.
fn plan(screens: &[Screen], (w, h): (u32, u32), span: bool) -> Vec<(Vec<Screen>, (u32, u32))> {
    let mut groups = std::collections::BTreeMap::new();
    if span {
        groups.insert((w, h), vec![(0, 0, w, h)]);
    } else {
        for &s in screens {
            groups.entry((s.2, s.3)).or_default().push(s);
        }
    }
    let pixels: f64 = groups
        .keys()
        .map(|&(w, h)| f64::from(w) * f64::from(h))
        .sum();
    let budget = ((3840. * 2160.) / pixels).sqrt().min(1.);
    groups
        .into_iter()
        .map(|((w, h), destinations)| {
            let scale = budget.min(16384. / f64::from(w.max(h)));
            let fit = |n: u32| (f64::from(n) * scale).floor().max(1.) as u32;
            (destinations, (fit(w), fit(h)))
        })
        .collect()
}

// A monitor rearrangement need not discard the decoded photo, surfaces or
// animation phase. Plans are sorted by destination size, not desktop position.
fn remap(
    before: &[Screen],
    after: &[Screen],
    extent: (u32, u32),
    span: bool,
) -> Option<Vec<Vec<Screen>>> {
    let old = plan(before, extent, span);
    let next = plan(after, extent, span);
    if old.len() != next.len() {
        return None;
    }
    old.into_iter()
        .zip(next)
        .map(|((prev, size), (dest, next_size))| {
            (size == next_size && (prev[0].2, prev[0].3) == (dest[0].2, dest[0].3)).then_some(dest)
        })
        .collect()
}

struct Desktop {
    host: Host,
    outputs: Vec<Output>,
    screens: Vec<Screen>,
    layout_at: Instant,
    time: f32,
    last: Option<Instant>,
    check_at: Instant,
    visible: bool,
    clock: Clock,
}

impl Desktop {
    fn open(profile: &Profile, time: f32) -> Result<Self, String> {
        let path = profile.path().ok_or("Проверьте имя файла обоев")?;
        let source =
            catalog::decode(&path, 5120).ok_or("Не удалось открыть фото. Выберите другое")?;
        let host = Host::create()?;
        let screens = host
            .screens()
            .ok_or("Windows меняет расположение экранов")?;
        let mut outputs = Vec::new();
        for (destinations, (w, h)) in plan(&screens, host.size(), profile.style.span) {
            let effects = Effects::desktop(&source, w, h, profile.style.brightness)
                .ok_or("Недостаточно памяти для обоев")?;
            outputs.push(Output {
                destinations,
                effects,
            });
        }
        drop(source);
        let mut d = Self {
            host,
            outputs,
            screens,
            layout_at: Instant::now() + Duration::from_secs(1),
            time,
            last: None,
            check_at: Instant::now(),
            visible: true,
            clock: Clock::new(),
        };
        if !d.render(profile) {
            return Err("Ошибка отображения обоев".into());
        }
        Ok(d)
    }
    fn render(&mut self, profile: &Profile) -> bool {
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            self.time +=
                (now - last).as_secs_f32().min(0.08) * f32::from(profile.style.speed) / 100.;
        }
        let time = self.time;
        let frames = self.outputs.iter_mut().map(|out| {
            (
                out.destinations.as_slice(),
                out.effects.frame(&profile.style, time),
            )
        });
        let presented = self.host.present_bgra(frames);
        self.clock.advance(now, period(30), None);
        presented
    }

    // The total desktop size can stay the same when displays swap places.
    // Check on paused and static wallpapers too, without polling every frame.
    fn sync_layout(&mut self, now: Instant, profile: &Profile) -> bool {
        if now < self.layout_at {
            return true;
        }
        self.layout_at = now + Duration::from_secs(1);
        let Some(current) = self.host.screens() else {
            return true; // transient hotplug, keep the last complete frame
        };
        if current == self.screens {
            return true;
        }
        let Some(destinations) = remap(
            &self.screens,
            &current,
            self.host.size(),
            profile.style.span,
        ) else {
            return false;
        };
        for (output, screens) in self.outputs.iter_mut().zip(destinations) {
            output.destinations = screens;
        }
        self.screens = current;
        self.last = None;
        self.render(profile)
    }
    fn animate(&mut self, profile: &Profile, now: Instant) -> bool {
        if profile.paused || !profile.style.animated() {
            return false;
        }
        if profile.style.auto_pause && now >= self.check_at {
            self.visible = self.host.visible();
            self.check_at = now + Duration::from_millis(160);
        }
        !profile.style.auto_pause || self.visible
    }
}
fn publish(desktop: &Option<Desktop>, profile: &Profile) {
    PAUSED.store(desktop.is_some() && profile.paused, Ordering::Release);
    ACTIVE.store(desktop.is_some(), Ordering::Release);
}
// Apply edits on the rendering thread so a queued style change cannot undo
// a newer pause. A different photo or an explicitly disabled scene starts fresh.
fn edited(current: &Profile, file: String, style: Style, time: f32) -> (Profile, f32) {
    let same = current.enabled && current.file == file;
    (
        Profile {
            file,
            style,
            enabled: true,
            paused: same && current.paused,
        },
        if same { time } else { 0. },
    )
}
fn change(
    action: Action,
    desktop: &mut Option<Desktop>,
    current: &mut Profile,
    time: f32,
) -> Response {
    let mut next = current.clone();
    let mut replacement = None;
    match action {
        Action::Apply(file, style) => {
            let (profile, phase) = edited(current, file, style, time);
            next = profile;
            replacement = Some(Desktop::open(&next, phase)?);
        }
        Action::Pause(p) => {
            if desktop.is_none() {
                return Err("Сначала примените обои".into());
            }
            next.paused = p;
        }
        Action::Disable => next.enabled = false,
        Action::Quit => unreachable!(),
    }
    next.save()
        .map_err(|_| "Не удалось сохранить параметры обоев")?;
    if !next.enabled || replacement.is_some() {
        *desktop = replacement;
    }
    *current = next;
    publish(desktop, current);
    Ok(())
}

fn worker(rx: Receiver<Message>) {
    let mut current = Profile::load();
    let mut desktop = None;
    // Keep the last frame's phase across a display resize or Explorer restart.
    let mut recovery_time = 0.;
    let mut retry = Instant::now();
    loop {
        let start = Instant::now();
        let mut delay = Duration::from_secs(60);
        if desktop.is_none() && current.enabled && start >= retry {
            desktop = Desktop::open(&current, recovery_time).ok();
            publish(&desktop, &current);
            retry = Instant::now() + Duration::from_secs(3);
        }
        if let Some(d) = &mut desktop {
            let alive = d.host.pump() && d.sync_layout(start, &current);
            let animate = alive && d.animate(&current, start);
            if !alive || (animate && d.clock.due() && !d.render(&current)) {
                recovery_time = d.time;
                desktop = None;
                publish(&desktop, &current);
                retry = Instant::now() + Duration::from_millis(350);
            } else if animate {
                // A window message can wake the timer early. Only paint on a
                // real deadline, and check queued commands on every wakeup.
                d.clock.wait();
                delay = Duration::ZERO;
            } else {
                d.last = None;
                delay = Duration::from_millis(180);
            }
        }
        if current.enabled && desktop.is_none() {
            delay = retry.saturating_duration_since(Instant::now());
        }
        match rx.recv_timeout(delay) {
            Ok((Action::Quit, tx)) => {
                drop(desktop.take());
                publish(&desktop, &current);
                let _ = tx.send(Ok(()));
                break;
            }
            Ok((action, tx)) => {
                let time = desktop.as_ref().map_or(recovery_time, |d| d.time);
                let _ = tx.send(change(action, &mut desktop, &mut current, time));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[test]
fn changing_span_keeps_manual_pause_and_phase_only_for_the_active_photo() {
    let mut current = Profile {
        file: "photo.jpg".into(),
        enabled: true,
        paused: true,
        ..Default::default()
    };
    let style = Style {
        span: true,
        ..current.style
    };
    let (next, phase) = edited(&current, current.file.clone(), style, 13.5);
    assert!(next.enabled && next.style.span && next.paused);
    assert_eq!(phase, 13.5);
    let (other, phase) = edited(&current, "other.jpg".into(), style, 13.5);
    assert!(other.enabled && !other.paused);
    assert_eq!(phase, 0.);
    current.enabled = false;
    let (reopened, phase) = edited(&current, current.file.clone(), style, 13.5);
    assert!(reopened.enabled && !reopened.paused);
    assert_eq!(phase, 0.);
}

#[test]
fn swap_monitor_and_tv_reuses_frames_but_repaints_new_destinations() {
    let before = [(0, 0, 2560, 1440), (2560, 0, 1920, 1080)];
    let after = [(0, 360, 1920, 1080), (1920, 0, 2560, 1440)];
    let extent = (4480, 1440);
    assert_eq!(
        remap(&before, &after, extent, false),
        Some(vec![vec![after[0]], vec![after[1]]])
    );
    let changed = [(0, 0, 2240, 1440), (2240, 0, 2240, 1440)];
    assert!(remap(&before, &changed, extent, false).is_none());
    assert_eq!(
        remap(&before, &changed, extent, true),
        Some(vec![vec![(0, 0, 4480, 1440)]])
    );
}

#[test]
fn separate_monitor_and_tv_preserve_their_own_frames() {
    let a = (0, 0, 2560, 1440);
    let b = (2560, 0, 1920, 1080);
    let d = (4480, 1440);
    let independent = plan(&[a, b], d, false);
    assert_eq!(
        independent,
        vec![(vec![b], (1920, 1080)), (vec![a], (2560, 1440))]
    );
    assert_eq!(plan(&[a, b], d, true), vec![(vec![(0, 0, 4480, 1440)], d)]);
    assert_ne!(
        independent,
        plan(&[(1920, 0, 2560, 1440), (0, 360, 1920, 1080)], d, false)
    );
}

#[test]
fn duplicate_resolutions_share_a_frame_and_distinct_sizes_share_a_budget() {
    let screens = [(0, 0, 3840, 2160), (3840, 0, 3840, 2160)];
    assert_eq!(
        plan(&screens, (7680, 2160), false),
        vec![(screens.to_vec(), (3840, 2160))]
    );
    let outputs = plan(&[screens[0], (3840, 120, 2160, 3840)], (6000, 3960), false);
    assert_eq!(outputs.len(), 2);
    assert!(outputs.iter().map(|(_, (w, h))| w * h).sum::<u32>() <= 3840 * 2160);
    assert_eq!(
        plan(&[(0, 0, 65536, 1)], (65536, 1), false)[0].1,
        (16384, 1)
    );
}
