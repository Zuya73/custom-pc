//! Single owner for desktop windows. UI submissions wait for a rendered first
//! frame on a helper thread. No window handle or mutable bitmap crosses threads.
use super::{catalog, effects::Effects, host::Host, Profile};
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
    Apply(Profile),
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
pub(super) fn apply(profile: Profile) -> Response {
    request(Action::Apply(profile))
}
pub(crate) fn playback(play: bool) -> Response {
    request(Action::Pause(!play))
}
pub(crate) fn disable() -> Response {
    request(Action::Disable)
}

struct Desktop {
    host: Host,
    effects: Effects,
    time: f32,
    last: Option<Instant>,
    check_at: Instant,
    visible: bool,
    clock: Clock,
}

// Keep the existing 4K pixel budget, independent of how monitors are arranged.
// In particular a 2560+1920 desktop fits at native resolution without a stretch.
fn surface_size(w: u32, h: u32) -> (u32, u32) {
    let scale = ((3840. * 2160.) / (w as f64 * h as f64))
        .sqrt()
        .min(16384. / w.max(h) as f64)
        .min(1.);
    (
        (w as f64 * scale).round().max(1.) as u32,
        (h as f64 * scale).round().max(1.) as u32,
    )
}

impl Desktop {
    fn open(profile: &Profile) -> Result<Self, String> {
        let path = profile.path().ok_or("Проверьте имя файла обоев")?;
        let source =
            catalog::decode(&path, 5120).ok_or("Не удалось открыть фото. Выберите другое")?;
        let host = Host::create()?;
        let (w, h) = host.size();
        if w == 0 || h == 0 {
            return Err("Нет доступного монитора".into());
        }
        let (w, h) = surface_size(w, h);
        let effects = Effects::desktop(&source, w, h, profile.style.brightness)
            .ok_or("Недостаточно памяти для обоев")?;
        drop(source);
        let mut d = Self {
            host,
            effects,
            time: 0.,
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
        let presented = self
            .host
            .present_bgra(self.effects.frame(&profile.style, self.time));
        self.clock.advance(now, period(30), None);
        presented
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
fn change(action: Action, desktop: &mut Option<Desktop>, current: &mut Profile) -> Response {
    let mut next = current.clone();
    let mut replacement = None;
    match action {
        Action::Apply(p) => {
            next = p;
            replacement = Some(Desktop::open(&next)?);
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
    let mut retry = Instant::now();
    loop {
        let start = Instant::now();
        let mut delay = Duration::from_secs(60);
        if desktop.is_none() && current.enabled && start >= retry {
            desktop = Desktop::open(&current).ok();
            publish(&desktop, &current);
            retry = Instant::now() + Duration::from_secs(10);
        }
        if let Some(d) = &mut desktop {
            let alive = d.host.pump();
            let animate = alive && d.animate(&current, start);
            if !alive || (animate && d.clock.due() && !d.render(&current)) {
                desktop = None;
                publish(&desktop, &current);
                retry = Instant::now() + Duration::from_secs(2);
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
                let _ = tx.send(change(action, &mut desktop, &mut current));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[test]
fn display_layout_budget() {
    for (w, h) in [(4480, 1440), (2560, 1440), (1920, 3240), (3840, 2160)] {
        assert_eq!(surface_size(w, h), (w, h));
    }
    assert_eq!(surface_size(7680, 4320), (3840, 2160));
    assert_eq!(surface_size(65536, 1), (16384, 1));
}
