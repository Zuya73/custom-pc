//! Control only the mute property of the default multimedia capture endpoint.
//! No audio client, stream, sample buffer or recording permission is involved.
use super::*;
use std::sync::mpsc::TryRecvError;

const UNAVAILABLE: &str = "Микрофон недоступен";
const CHANGED: &str = "Вход изменился. Проверьте микрофон";
const FAILED: &str = "Не удалось переключить микрофон";

#[derive(Clone, PartialEq, Eq)]
struct Snapshot {
    id: String,
    muted: bool,
}
impl Snapshot {
    fn wants(&self, current: &Snapshot, age: Duration) -> Result<bool, &'static str> {
        if self != current || age > Duration::from_secs(2) {
            Err(CHANGED)
        } else {
            Ok(!self.muted)
        }
    }
}
type Answer = Result<Snapshot, &'static str>;
struct Request {
    expected: Option<Snapshot>,
    sent: Instant,
    response: Sender<Answer>,
}

fn inspect(expected: Option<&Snapshot>, sent: Instant) -> Answer {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| UNAVAILABLE)?;
        let current = || {
            devices
                .GetDefaultAudioEndpoint(eCapture, eMultimedia)
                .map_err(|_| UNAVAILABLE)
        };
        let device = current()?;
        let id = crate::osd::device_id(&device)
            .filter(|s| !s.is_empty())
            .ok_or(UNAVAILABLE)?;
        let volume: IAudioEndpointVolume =
            device.Activate(CLSCTX_ALL, None).map_err(|_| UNAVAILABLE)?;
        let muted = || {
            volume
                .GetMute()
                .map(|m| m.as_bool())
                .map_err(|_| UNAVAILABLE)
        };
        let mut status = Snapshot {
            id,
            muted: muted()?,
        };
        if let Some(expected) = expected {
            let target = expected.wants(&status, sent.elapsed())?;
            // Never reopen a different endpoint to carry out an old request.
            volume.SetMute(target, null()).map_err(|_| FAILED)?;
            if crate::osd::device_id(&current()?).as_ref() != Some(&status.id) {
                return Err(CHANGED);
            }
            status.muted = muted()?;
            if status.muted != target {
                return Err(FAILED);
            }
        }
        Ok(status)
    }
}
fn spawn() -> Sender<Request> {
    let (tx, rx) = channel::<Request>();
    let _ = std::thread::Builder::new()
        .name("neon-input".into())
        .spawn(move || {
            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                return;
            }
            for r in rx {
                let _ = r.response.send(inspect(r.expected.as_ref(), r.sent));
            }
            unsafe { CoUninitialize() };
        });
    tx
}
#[derive(Default)]
pub(super) struct Mic {
    pressed: Option<(Snapshot, Instant)>,
    worker: Option<Sender<Request>>,
    pending: Option<(Receiver<Answer>, Instant, bool)>,
    state: Option<Snapshot>,
    checked: Option<Instant>,
    problem: Option<(&'static str, Instant)>,
}
impl Mic {
    #[cfg(test)]
    pub(super) fn demo() -> Self {
        Self {
            state: Some(Snapshot {
                id: "demo".into(),
                muted: true,
            }),
            checked: Some(Instant::now()),
            ..Default::default()
        }
    }
    pub(super) fn open(&mut self) {
        self.pressed = None;
        self.checked = None;
        self.state = None;
        self.problem = None;
        if !self.busy() {
            self.request(None);
        }
    }
    fn busy(&self) -> bool {
        matches!(self.pending, Some((_, _, true)))
    }
    fn request(&mut self, expected: Option<Snapshot>) {
        let sent = Instant::now();
        let switching = expected.is_some();
        let (response, rx) = channel();
        if self
            .worker
            .get_or_insert_with(spawn)
            .send(Request {
                expected,
                response,
                sent,
            })
            .is_err()
        {
            self.worker = None;
        }
        self.pending = Some((rx, sent, switching));
    }
    pub(super) fn press(&mut self, hit: bool) {
        self.pressed = None;
        if hit && !self.busy() && self.problem.is_none() {
            self.pressed = self.state.clone().zip(self.checked);
        }
    }
    pub(super) fn toggle(&mut self) {
        let Some((snapshot, when)) = self.pressed.take() else {
            return;
        };
        if self.busy() {
            return;
        }
        if self.state.as_ref() != Some(&snapshot) || when.elapsed() > Duration::from_secs(2) {
            self.open();
            self.problem = Some((CHANGED, Instant::now()));
            return;
        }
        self.problem = None;
        self.request(Some(snapshot));
    }
    pub(super) fn tick(&mut self) -> bool {
        let mut dirty = false;
        if self
            .problem
            .is_some_and(|(_, time)| time.elapsed() >= Duration::from_secs(4))
        {
            self.problem = None;
            dirty = true;
        }
        if let Some((rx, sent, changed)) = &self.pending {
            let response = match rx.try_recv() {
                _ if sent.elapsed() > Duration::from_secs(3) => Err(UNAVAILABLE),
                Ok(v) => v,
                Err(TryRecvError::Empty) => return dirty,
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    Err(UNAVAILABLE)
                }
            };
            let old = self.caption();
            if let Err(msg) = response {
                if *changed {
                    self.problem = Some((msg, Instant::now()));
                }
            }
            self.pending = None;
            self.checked = Some(Instant::now());
            self.state = response.ok();
            dirty |= old != self.caption() || self.problem.is_some();
        }
        if self
            .checked
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(850))
        {
            self.request(None);
        }
        dirty
    }
    pub(super) fn message(&self) -> Option<&'static str> {
        self.problem.map(|p| p.0)
    }
    pub(super) fn caption(&self) -> &'static str {
        if self.busy() {
            return "Микр. …";
        }
        match self.state.as_ref() {
            Some(s) if s.muted => "Микр. выкл.",
            Some(_) => "Микр. вкл.",
            None if self.checked.is_none() => "Микр. …",
            None => "Нет входа",
        }
    }
    pub(super) fn label(&self) -> &'static str {
        if self.busy() {
            return "Микрофон …";
        }
        match self.state.as_ref() {
            Some(s) if s.muted => "Микрофон выключен",
            Some(_) => "Микрофон включён",
            None if self.checked.is_none() => "Микрофон …",
            None => UNAVAILABLE,
        }
    }
    pub(super) fn on(&self) -> bool {
        self.state.as_ref().is_some_and(|s| !s.muted)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_without_press_does_not_issue_a_command() {
        let mut mic = Mic {
            state: Some(Snapshot {
                id: "A".into(),
                muted: true,
            }),
            checked: Some(Instant::now()),
            ..Default::default()
        };
        mic.toggle();
        assert!(mic.pending.is_none() && mic.worker.is_none());
    }
    #[test]
    fn no_action_after_endpoint_change_external_mute_or_sleep() {
        let old = Snapshot {
            id: "A".into(),
            muted: true,
        };
        assert_eq!(old.wants(&old, Duration::ZERO), Ok(false));
        assert_eq!(old.wants(&old, Duration::from_secs(10)), Err(CHANGED));
        let other = Snapshot {
            id: "B".into(),
            muted: true,
        };
        assert_eq!(old.wants(&other, Duration::ZERO), Err(CHANGED));
        assert_eq!(
            old.wants(
                &Snapshot {
                    id: "A".into(),
                    muted: false
                },
                Duration::ZERO
            ),
            Err(CHANGED)
        );
    }
    #[test]
    fn failed_switch_never_shows_a_guessed_result() {
        let (tx, rx) = channel();
        let mut mic = Mic {
            pending: Some((rx, Instant::now(), true)),
            ..Default::default()
        };
        tx.send(Err(CHANGED)).unwrap();
        assert!(mic.tick());
        assert_eq!(mic.message(), Some(CHANGED));
        assert!(!mic.on());
    }
}
