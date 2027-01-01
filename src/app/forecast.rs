use super::*;
pub(super) fn weather_enabled(cfg: &Settings) -> bool {
    !cfg.hidden[2] || (cfg.panel_mode == PanelMode::Custom && cfg.show_weather)
}
#[test]
fn weather_only_polls_for_a_consumer() {
    let mut cfg = Settings::new(Rect::new(0, 0, 2560, 1392));
    cfg.hidden[2] = true;
    cfg.panel_mode = PanelMode::Stock;
    assert!(!weather_enabled(&cfg));
    cfg.panel_mode = PanelMode::Custom;
    cfg.show_weather = true;
    assert!(weather_enabled(&cfg));
    cfg.show_weather = false;
    assert!(!weather_enabled(&cfg));
    cfg.hidden[2] = false;
    assert!(weather_enabled(&cfg));
}

pub(super) struct Weather {
    choice: String,
    pub(super) value: Option<Forecast>,
    pending: Option<Receiver<Result<Forecast, Failure>>>,
    pub(super) error: Option<Failure>,
    manual: bool,
    deadline: Instant,
    pub(super) offline: bool,
    failures: usize,
}
impl Weather {
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn resume(&mut self) {
        // The pre-sleep worker may still be waiting on the old connection.
        // Disconnect its receiver so it cannot overwrite the new forecast.
        self.pending = None;
        self.manual = false;
        self.failures = 0;
        self.deadline = Instant::now();
    }
    pub(super) fn refresh(&mut self) {
        self.manual = self.pending();
        self.deadline = Instant::now();
    }
    pub(super) fn new(choice: &str) -> Self {
        Self {
            choice: choice.into(),
            value: crate::weather::for_city(choice),
            pending: None,
            deadline: Instant::now(),
            offline: true,
            error: None,
            manual: false,
            failures: 0,
        }
    }
    pub(super) fn select(&mut self, choice: &str) -> bool {
        if self.choice == choice {
            return false;
        }
        // Dropping the receiver also prevents an outstanding response replacing the new town.
        *self = Self::new(choice);
        true
    }
    pub(super) fn tick(&mut self) -> bool {
        let mut changed = false;
        if let Some(f) = &mut self.value {
            let local = crate::weather::local_now(f);
            if f.valid_at(local) {
                changed = f.trim_hours(local);
            } else {
                self.value = None;
                self.deadline = Instant::now();
                changed = true;
            }
        }
        if let Some(receiver) = &self.pending {
            let packet = match receiver.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return changed,
                Err(_) => Err(Failure::Format),
            };
            let refresh = packet.and_then(|mut f| {
                let local = crate::weather::local_now(&f);
                let seconds =
                    crate::weather::refresh_in_seconds(&f, local).ok_or(Failure::Format)?;
                f.trim_hours(local);
                self.value = Some(f);
                Ok(seconds)
            });
            self.error = refresh.err();
            self.offline = self.error.is_some();
            crate::health::record(crate::health::Event::Weather(!self.offline));
            if let Some(f) = &mut self.value {
                f.from_cache = self.offline;
            }
            self.pending = None;
            changed = true;
            let manual = std::mem::take(&mut self.manual);
            let delay = if let Ok(seconds) = refresh {
                self.failures = 0;
                seconds
            } else if manual {
                0
            } else if self.error.is_some_and(Failure::transient) {
                self.failures = 0;
                30
            } else {
                const BACKOFF: [u64; 4] = [30, 90, 300, 600];
                let seconds = BACKOFF[self.failures];
                self.failures = (self.failures + 1).min(BACKOFF.len() - 1);
                seconds
            };
            self.deadline = Instant::now() + Duration::from_secs(delay);
        }
        if Instant::now() >= self.deadline {
            let (tx, rx) = mpsc::sync_channel(0);
            self.pending = Some(rx);
            if self.value.is_none() {
                self.offline = false;
                changed = true;
            }
            let choice = self.choice.clone();
            // A spawn failure disconnects the channel and follows normal backoff.
            let _ = thread::Builder::new()
                .name("neon-weather".into())
                .spawn(move || {
                    let result = crate::weather::update(&choice);
                    publish(tx, result, crate::weather::persist);
                });
        }
        changed
    }
}

// Workers rendezvous with the selected city's receiver before writing. A
// buffered send could succeed while a city change discards the queued packet.
// Only workers take this lock; the UI still polls with try_recv.
fn publish(
    tx: mpsc::SyncSender<Result<Forecast, Failure>>,
    result: Result<Forecast, Failure>,
    persist: impl FnOnce(&Forecast),
) {
    let Ok(f) = result else {
        let _ = tx.send(result);
        return;
    };
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    if tx.send(Ok(f.clone())).is_ok() && crate::weather::valid(&f) {
        persist(&f);
    }
}

#[test]
fn rejected_weather_never_replaces_cache() {
    let day = serde_json::json!({"low":-4,"high":0,"rain":false,"snow":true,"storm":false});
    let forecast: Forecast = serde_json::from_value(serde_json::json!({
        "city":"Казань","at":crate::weather::now(),"temp":-1,"condition":"Snow",
        "night":false,"days":[day,day,day]
    }))
    .unwrap();
    for selected in [false, true] {
        let (tx, rx) = mpsc::sync_channel(0);
        let f = forecast.clone();
        let worker = thread::spawn(move || {
            let mut written = false;
            publish(tx, Ok(f), |_| written = true);
            written
        });
        if selected {
            assert!(rx.recv_timeout(Duration::from_secs(3)).unwrap().is_ok());
        }
        drop(rx);
        assert_eq!(worker.join().unwrap(), selected);
    }
}

#[test]
fn resume_rejects_weather_from_before_sleep_and_resets_the_retry_delay() {
    let mut state = Weather::new("Казань");
    let (tx, rx) = mpsc::channel();
    state.pending = Some(rx);
    state.failures = 3;
    state.refresh();
    assert!(state.pending() && state.manual);
    state.resume();
    assert!(tx.send(Err(Failure::Format)).is_err());
    assert!(!state.pending() && !state.manual);
    assert_eq!(state.failures, 0);
    assert!(state.deadline <= Instant::now());
}

#[test]
fn weather_selection_drops_late_responses() {
    let mut state = Weather::new("Казань");
    let (tx, rx) = mpsc::channel();
    state.pending = Some(rx);
    assert!(!state.select("Казань"));
    assert!(state.pending.is_some());
    state.error = Some(Failure::Format);
    state.manual = true;
    state.failures = 2;
    assert!(state.select("Владивосток"));
    assert!(tx.send(Err(Failure::Format)).is_err());
    assert!(state.pending.is_none() && state.error.is_none());
    assert!(!state.manual && state.failures == 0 && state.deadline <= Instant::now());
    assert!(state.value.as_ref().is_none_or(|f| f.city == "Владивосток"));
    assert!(state.select(""));
}

#[test]
fn weather_dns_recovers_without_long_backoff() {
    let mut state = Weather::new("");
    state.value = None;
    for _ in 0..6 {
        let (tx, rx) = mpsc::channel();
        tx.send(Err(Failure::Network(
            windows_sys::Win32::Networking::WinHttp::ERROR_WINHTTP_NAME_NOT_RESOLVED,
        )))
        .unwrap();
        state.pending = Some(rx);
        let start = Instant::now();
        assert!(state.tick());
        assert!(state.offline);
        assert!(state.error.unwrap().label().contains("DNS"));
        assert!(state.deadline >= start + Duration::from_secs(30));
        assert!(state.deadline <= Instant::now() + Duration::from_secs(30));
    }
}
#[test]
fn delayed_forecast_only_waits_for_the_rest_of_its_refresh_interval() {
    use chrono::Timelike;
    let utc = crate::weather::now();
    // Keep the synthetic city at noon so the test never crosses its midnight.
    let offset = (12 - utc.hour() as i32) * 3600;
    let at = utc + chrono::Duration::seconds(i64::from(offset) - 840);
    let day = serde_json::json!({"low":-4,"high":0,"rain":false,"snow":true,"storm":false});
    let f: Forecast = serde_json::from_value(serde_json::json!({
        "city":"Тест","at":at,"offset":offset,"temp":-1,"condition":"Снег",
        "night":false,"days":[day,day,day]
    }))
    .unwrap();
    let mut state = Weather::new("");
    let (tx, rx) = mpsc::channel();
    tx.send(Ok(f)).unwrap();
    state.pending = Some(rx);
    assert!(state.tick());
    assert!(!state.offline && !state.pending());
    assert!(state.deadline <= Instant::now() + Duration::from_secs(60));
}
#[test]
fn weather_backoff_keeps_last_reading() {
    let mut state = Weather::new("");
    let day = serde_json::json!({"low":-4,"high":0,"rain":false,"snow":true,"storm":false});
    let forecast:Forecast=serde_json::from_value(serde_json::json!({"city":"Казань","at":crate::weather::now(),"temp":-1,"condition":"Snow","night":false,"days":[day,day,day]})).unwrap();
    state.value = Some(forecast.clone());
    let mut expected = -1;
    for secs in [30u64, 90, 300, 600, 600, 900, 30] {
        let (tx, rx) = mpsc::channel();
        let success = secs == 900;
        tx.send(if success {
            let mut f = forecast.clone();
            f.at = crate::weather::now();
            f.temp = 0;
            expected = 0;
            Ok(f)
        } else {
            Err(Failure::Format)
        })
        .unwrap();
        state.pending = Some(rx);
        let start = Instant::now();
        assert!(state.tick());
        assert_eq!(state.offline, !success);
        assert_eq!(state.value.as_ref().unwrap().temp, expected);
        assert_eq!(state.value.as_ref().unwrap().from_cache, !success);
        assert_eq!(state.error.is_none(), success);
        assert!(
            state.deadline >= start + Duration::from_secs(secs)
                && state.deadline <= Instant::now() + Duration::from_secs(secs)
        );
    }
}
