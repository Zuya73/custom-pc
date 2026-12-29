//! WinRT radio controls for worker threads. Index 0 is Wi-Fi, 1 Bluetooth.
//! Enumeration does not request control privileges or query device names.
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver},
    },
    time::{Duration, Instant},
};
use windows::{
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Foundation::{AsyncStatus, IAsyncOperation},
    Win32::System::WinRT::{
        RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    Disabled,
    Missing,
    Unknown,
}

type Result<T> = std::result::Result<T, &'static str>;
const UNAVAILABLE: &str = "Радиомодули Windows недоступны";

struct Apartment;
impl Apartment {
    fn enter() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| UNAVAILABLE)?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn wait<T: windows::core::RuntimeType + 'static>(
    op: IAsyncOperation<T>,
    seconds: u64,
) -> Result<T> {
    let start = Instant::now();
    while op.Status().map_err(|_| UNAVAILABLE)? == AsyncStatus::Started {
        if start.elapsed() >= Duration::from_secs(seconds) {
            let _ = op.Cancel();
            return Err("Windows не ответила вовремя");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    op.GetResults().map_err(|_| UNAVAILABLE)
}

fn slot(kind: RadioKind) -> Option<usize> {
    match kind {
        RadioKind::WiFi => Some(0),
        RadioKind::Bluetooth => Some(1),
        _ => None,
    }
}
fn state(raw: RadioState) -> State {
    match raw {
        RadioState::On => State::On,
        RadioState::Off => State::Off,
        RadioState::Disabled => State::Disabled,
        _ => State::Unknown,
    }
}
// A transport is active when any matching adapter is on. An unreadable
// adapter prevents reporting a definitive off state.
fn merge(a: State, b: State) -> State {
    use State::*;
    match (a, b) {
        (On, _) | (_, On) => On,
        (Unknown, _) | (_, Unknown) => Unknown,
        (Off, _) | (_, Off) => Off,
        (Disabled, _) | (_, Disabled) => Disabled,
        _ => Missing,
    }
}

fn enumerate() -> Result<Vec<(usize, Radio, State)>> {
    let list = wait(Radio::GetRadiosAsync().map_err(|_| UNAVAILABLE)?, 5)?;
    let mut radios = Vec::new();
    for i in 0..list.Size().map_err(|_| UNAVAILABLE)? {
        let radio = list.GetAt(i).map_err(|_| UNAVAILABLE)?;
        if let Some(index) = slot(radio.Kind().map_err(|_| UNAVAILABLE)?) {
            let status = radio.State().map(state).unwrap_or(State::Unknown);
            radios.push((index, radio, status));
        }
    }
    Ok(radios)
}

// WinRT activation factories can outlive a snapshot. Keep the same MTA
// alive for as long as these process-wide factories are in use. The worker
// sleeps on its channel and does not poll while the flyout is closed.
pub fn read_async() -> Receiver<[State; 2]> {
    type Sink = std::sync::mpsc::Sender<[State; 2]>;
    static QUEUE: std::sync::OnceLock<std::sync::mpsc::Sender<Sink>> = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = channel::<Sink>();
        let _ = std::thread::Builder::new()
            .name("neon-radios".into())
            .spawn(move || {
                let apartment = Apartment::enter();
                for reply in rx {
                    let _ = reply.send(if apartment.is_ok() {
                        read()
                    } else {
                        [State::Unknown; 2]
                    });
                }
            });
        tx
    });
    let (tx, rx) = channel();
    let _ = queue.send(tx);
    rx
}
fn read() -> [State; 2] {
    let Ok(radios) = enumerate() else {
        return [State::Unknown; 2];
    };
    let mut states = [State::Missing; 2];
    for (index, _, status) in radios {
        states[index] = merge(states[index], status);
    }
    states
}
fn permission(value: RadioAccessStatus) -> Result<()> {
    match value {
        RadioAccessStatus::Allowed => Ok(()),
        RadioAccessStatus::DeniedByUser => Err("Доступ к радиомодулям запрещён пользователем"),
        RadioAccessStatus::DeniedBySystem => Err("Windows запрещает управление радиомодулями"),
        _ => Err("Нет разрешения на переключение"),
    }
}

// Retain the UI apartment on its own thread for the lifetime of the consent
// dialog. If another component already chose MTA, join that apartment instead.
thread_local! {
 static UI:Result<Apartment>=unsafe{RoInitialize(RO_INIT_SINGLETHREADED)}
    .map(|_|Apartment).or_else(|_|Apartment::enter());
}
static ALLOWED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
struct Ticket;
impl Drop for Ticket {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// Only call on the UI thread after an explicit toggle action. The one WinRT
/// operation that can raise a consent dialog starts here, never in read().
pub fn start(index: usize, enabled: bool) -> Receiver<Result<()>> {
    let (tx, rx) = channel();
    if index > 1 {
        let _ = tx.send(Err("Неизвестный тип радиомодуля"));
        return rx;
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        let _ = tx.send(Err("Переключение уже выполняется"));
        return rx;
    }
    let ticket = Ticket;
    let request = if ALLOWED.load(Ordering::Acquire) {
        None
    } else {
        match UI.with(|ui| {
            ui.as_ref().map_err(|e| *e).and_then(|_| {
                Radio::RequestAccessAsync().map_err(|_| "Windows не разрешила запрос доступа")
            })
        }) {
            Ok(op) => Some(op),
            Err(e) => {
                drop(ticket);
                let _ = tx.send(Err(e));
                return rx;
            }
        }
    };
    let fail = tx.clone();
    if std::thread::Builder::new()
        .spawn(move || {
            let result = apply(index, enabled, request);
            drop(ticket);
            let _ = tx.send(result);
        })
        .is_err()
    {
        let _ = fail.send(Err(UNAVAILABLE));
    }
    rx
}
fn apply(
    index: usize,
    enabled: bool,
    request: Option<IAsyncOperation<RadioAccessStatus>>,
) -> Result<()> {
    let _apartment = Apartment::enter()?;
    if let Some(op) = request {
        permission(wait(op, 45)?)?;
        ALLOWED.store(true, Ordering::Release);
    }
    let radios = enumerate()?;
    let mut pending = Vec::new();
    let mut status = State::Missing;
    let target = if enabled {
        RadioState::On
    } else {
        RadioState::Off
    };
    for (kind, radio, current) in radios {
        if kind != index {
            continue;
        }
        status = merge(status, current);
        if current == State::Unknown {
            return Err("Не удалось прочитать состояние");
        }
        if current != State::Disabled && current != state(target) {
            pending.push(radio);
        }
    }
    match status {
        State::Missing => return Err("Радиомодуль не найден"),
        State::Disabled => return Err("Радиомодуль отключён аппаратно или системой"),
        _ if pending.is_empty() => return Ok(()),
        _ => {}
    }
    for radio in &pending {
        let operation = radio
            .SetStateAsync(target)
            .map_err(|_| "Не удалось переключить радиомодуль")?;
        let status = wait(operation, 8)?;
        if status != RadioAccessStatus::Allowed {
            ALLOWED.store(false, Ordering::Release);
        }
        permission(status)?;
    }
    // Acceptance of the request and application of the new state are distinct.
    let start = Instant::now();
    while pending.iter().any(|r| r.State().ok() != Some(target)) {
        if start.elapsed() >= Duration::from_secs(2) {
            return Err("Смена состояния не подтверждена");
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordering_and_combined_states() {
        use State::*;
        assert_eq!(slot(RadioKind::WiFi), Some(0));
        assert_eq!(slot(RadioKind::Bluetooth), Some(1));
        assert_eq!(slot(RadioKind::MobileBroadband), None);
        assert_eq!(slot(RadioKind::FM), None);
        assert_eq!(state(RadioState::Unknown), Unknown);
        assert_eq!(state(RadioState::Disabled), Disabled);
        assert_eq!(merge(Missing, Disabled), Disabled);
        assert_eq!(merge(Off, Disabled), Off);
        assert_eq!(merge(Unknown, Off), Unknown);
        assert_eq!(merge(Off, On), On);
        assert_eq!(merge(On, Unknown), On);
        assert!(permission(RadioAccessStatus::Allowed).is_ok());
        assert!(permission(RadioAccessStatus::DeniedByUser).is_err());
        assert!(permission(RadioAccessStatus::DeniedBySystem).is_err());
    }
    #[test]
    #[ignore = "read-only WinRT snapshot on a Windows desktop"]
    fn live_read_only() {
        let [wifi, bluetooth] = read_async().recv_timeout(Duration::from_secs(8)).unwrap();
        for _ in 0..6 {
            let states = read_async().recv_timeout(Duration::from_secs(8)).unwrap();
            assert_ne!(states, [State::Unknown; 2]);
        }
        println!("Wi-Fi: {wifi:?}; Bluetooth: {bluetooth:?}");
        assert_ne!([wifi, bluetooth], [State::Unknown; 2]);
    }
}
