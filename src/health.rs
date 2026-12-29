//! Session-only diagnostics. There is deliberately no field for paths, titles,
//! captured text, account details, process names, URLs or server responses.
use crate::{
    config::PanelMode,
    layer::{bounds, find, monitor_rect, visible, CLASS},
};
use std::{collections::VecDeque, sync::Mutex, time::Instant};
use windows_sys::{
    core::w,
    Win32::{System::SystemInformation::GetLocalTime, UI::WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Started,
    ExplorerRestarted,
    Weather(bool),
    Player(bool),
    SaveFailed,
    Slow(u32),
    Stall(u32),
    Explorer(Explorer),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Explorer {
    Missing,
    Hung,
    Hidden,
    Geometry,
    Misaligned,
    Behind,
    Inactive,
    Ready,
}
impl Explorer {
    pub fn warning(self) -> bool {
        !matches!(self, Self::Ready | Self::Hidden | Self::Inactive)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Missing => "Панель Windows не найдена",
            Self::Hung => "Проводник не отвечает",
            Self::Hidden => "Панель Windows скрыта",
            Self::Geometry => "Нестандартный размер панели",
            Self::Misaligned => "Границы панелей расходятся",
            Self::Behind => "Windows перекрывает панель Neon",
            Self::Inactive => "Панель Neon не видна",
            Self::Ready => "Конфликтов не обнаружено",
        }
    }
}
impl Event {
    pub fn warning(self) -> bool {
        match self {
            Self::Explorer(x) => x.warning(),
            Self::Weather(false) | Self::SaveFailed | Self::Slow(_) | Self::Stall(_) => true,
            _ => false,
        }
    }
    pub fn title(self) -> String {
        match self {
            Self::Started => "Запуск Neon Tokyo",
            Self::ExplorerRestarted => "Перезапуск Проводника",
            Self::Weather(true) => "Данные погоды получены",
            Self::Weather(false) => "Нет свежих данных погоды",
            Self::Player(true) => "Плеер передаёт управление",
            Self::Player(false) => "Нет активных кнопок плеера",
            Self::SaveFailed => "Ошибка записи настроек",
            Self::Explorer(x) => x.name(),
            Self::Slow(n) => return format!("Долгий кадр · {n} мс"),
            Self::Stall(n) => return format!("Пауза кадров · {n} мс"),
        }
        .into()
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub event: Event,
    pub count: u32,
    pub clock: [u16; 3],
    at: Instant,
}
const LIMIT: usize = 64;
struct Log {
    list: VecDeque<Item>,
    weather: Option<bool>,
    player: Option<bool>,
}
impl Log {
    const fn new() -> Self {
        Self {
            list: VecDeque::new(),
            weather: None,
            player: None,
        }
    }
    fn append(&mut self, event: Event, at: Instant) {
        match event {
            Event::Weather(x) if self.weather.replace(x) == Some(x) => return,
            Event::Player(x) if self.player.replace(x) == Some(x) => return,
            _ => {}
        }
        let mut time = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut time) };
        let clock = [time.wHour, time.wMinute, time.wSecond];
        if let Some(last) = self
            .list
            .front_mut()
            .filter(|x| at.saturating_duration_since(x.at).as_secs() < 5)
        {
            let merged = match (event, last.event) {
                (Event::Slow(a), Event::Slow(b)) => Some(Event::Slow(a.max(b))),
                (Event::Stall(a), Event::Stall(b)) => Some(Event::Stall(a.max(b))),
                _ if event == last.event => Some(event),
                _ => None,
            };
            if let Some(peak) = merged {
                last.event = peak;
                last.count = last.count.saturating_add(1);
                last.at = at;
                last.clock = clock;
                return;
            }
        }
        if self.list.len() == LIMIT {
            self.list.pop_back();
        }
        self.list.push_front(Item {
            event,
            count: 1,
            clock,
            at,
        });
    }
}
static LOG: Mutex<Log> = Mutex::new(Log::new());
pub fn record(event: Event) {
    if let Ok(mut log) = LOG.lock() {
        log.append(event, Instant::now())
    }
}
pub fn clear() {
    if let Ok(mut log) = LOG.lock() {
        *log = Log::new();
    }
}
pub fn snapshot() -> Vec<Item> {
    LOG.lock()
        .map(|log| log.list.iter().copied().collect())
        .unwrap_or_default()
}
fn delay(ms: f32, fps: u32) -> Option<Event> {
    if !ms.is_finite() || ms < (2500. / fps.max(1) as f32).max(35.) {
        return None;
    }
    let n = ms.round() as u32;
    Some(if ms >= 150. {
        Event::Stall(n)
    } else {
        Event::Slow(n)
    })
}
pub fn frame(elapsed_ms: f32, target_fps: u32) {
    if let Some(e) = delay(elapsed_ms, target_fps) {
        record(e)
    }
}

// Read-only, on-demand comparison of primary taskbar geometry and Z order.
pub fn check(mode: PanelMode) -> Explorer {
    let shell = find("Shell_TrayWnd");
    let Some(bar) = bounds(shell) else {
        return Explorer::Missing;
    };
    if unsafe { IsHungAppWindow(shell) } != 0 {
        return Explorer::Hung;
    }
    if !visible(shell) {
        return Explorer::Hidden;
    }
    if mode != PanelMode::Custom {
        return Explorer::Ready;
    }
    let monitor = monitor_rect(bar, true);
    if bar.y >= monitor.bottom() - 3 {
        return Explorer::Hidden;
    }
    if bar.bottom() != monitor.bottom()
        || bar.x != monitor.x
        || bar.w != monitor.w
        || !matches!(bar.h, 48 | 60 | 72 | 84 | 96)
        || (bar.w * 48 + bar.h / 2) / bar.h < 800
    {
        return Explorer::Geometry;
    }
    unsafe {
        let dock = FindWindowW(CLASS, w!("Neon · Док"));
        if !visible(dock) {
            return Explorer::Inactive;
        }
        if bounds(dock) != Some(bar) {
            return Explorer::Misaligned;
        }
        let mut z = dock;
        for _ in 0..256 {
            z = GetWindow(z, GW_HWNDPREV);
            if z.is_null() {
                break;
            }
            if z == shell {
                return Explorer::Behind;
            }
        }
    }
    Explorer::Ready
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delays_coalesce_and_history_stays_bounded() {
        assert_eq!(delay(40., 30), None);
        assert_eq!(delay(40., 144), Some(Event::Slow(40)));
        assert_eq!(delay(175., 60), Some(Event::Stall(175)));
        assert_eq!(delay(f32::NAN, 60), None);
        let mut log = Log::new();
        let now = Instant::now();
        for _ in 0..200 {
            log.append(Event::Weather(false), now);
        }
        assert_eq!(log.list.len(), 1);
        assert_eq!(log.list[0].count, 1);
        for n in 40..100 {
            log.append(Event::Slow(n), now);
        }
        assert_eq!(log.list.len(), 2);
        assert_eq!(log.list[0].event, Event::Slow(99));
        assert_eq!(log.list[0].count, 60);
        for i in 0..200 {
            log.append(Event::Weather(i % 2 == 0), now);
        }
        assert_eq!(log.list.len(), LIMIT);
    }
}
