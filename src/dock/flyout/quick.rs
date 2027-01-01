//! Split radio switches and network selection. No network identifiers are
//! requested until the user actually opens the Wi-Fi page.
use super::system::Task;
use super::*;
use crate::{
    launcher::label,
    radios::{self, State},
    wifi::{self, Network},
};
use std::sync::mpsc::TryRecvError;

const PAGE: usize = 4;
const ROW: i32 = 57;
const WIFI: &str = "ms-settings:network-wifi";
const BT: &str = "ms-settings:bluetooth";
const NETWORKS: &str = "ms-availablenetworks:";
type Networks = Result<Vec<Network>, &'static str>;
type Change = Receiver<Result<(), &'static str>>;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Link {
    ethernet: Option<u64>,
    gateway: Option<Option<u32>>,
}
impl Link {
    fn caption(self) -> String {
        let link = match self.ethernet {
            Some(0) => "Кабель отключён".into(),
            Some(1) => "Ethernet".into(),
            Some(n) => format!("Ethernet  {n} Мбит/с"),
            None => "Сеть".into(),
        };
        match self.gateway {
            None => link,
            Some(None) => format!("{link}  ·  Шлюз без ответа"),
            Some(Some(0)) => format!("{link}  ·  Шлюз <1 мс"),
            Some(Some(ms)) => format!("{link}  ·  Шлюз {ms} мс"),
        }
    }
}

pub(super) fn pair() {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0u16; 512];
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        open(BT);
        return;
    }
    let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]))
        .join("DevicePairingWizard.exe");
    if !path.is_file()
        || unsafe {
            ShellExecuteW(
                null_mut(),
                w!("open"),
                wide(&path.to_string_lossy()).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        } as isize
            <= 32
    {
        open(BT)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Switch(usize),
    Details(usize),
    Shortcut(usize),
    Back,
    Refresh,
    Prev,
    Next,
    Network(usize),
    Apply,
    Windows,
    Settings,
}
fn hit(wifi: bool, x: i32, y: i32) -> Option<Hit> {
    if !(18..338).contains(&x) {
        return None;
    }
    if wifi {
        return match (x, y) {
            (18..100, 14..51) => Some(Hit::Back),
            (256..338, 14..51) => Some(Hit::Refresh),
            (_, 67..295) if (y - 67) % ROW < 51 => Some(Hit::Network(((y - 67) / ROW) as usize)),
            (18..59, 300..331) => Some(Hit::Prev),
            (297..338, 300..331) => Some(Hit::Next),
            (_, 345..387) => Some(Hit::Apply),
            (18..174, 395..433) => Some(Hit::Windows),
            (182..338, 395..433) => Some(Hit::Settings),
            _ => None,
        };
    }
    if (50..182).contains(&y) && (y - 50) % 66 < 59 {
        let i = ((y - 50) / 66) as usize;
        return Some(if x >= 266 {
            Hit::Switch(i)
        } else {
            Hit::Details(i)
        });
    }
    if (190..320).contains(&y) && (y - 190) % 46 < 38 && (x - 18) % 109 < 102 {
        return Some(Hit::Shortcut(
            ((x - 18) / 109 + 3 * ((y - 190) / 46)) as usize,
        ));
    }
    None
}

#[derive(Default)]
pub(super) struct Quick {
    pub(super) mic: microphone::Mic,
    radios: Option<[State; 2]>,
    reading: Option<Receiver<[State; 2]>>,
    next: Option<Instant>,
    link: Option<Receiver<Link>>,
    status: Link,
    power: Option<(usize, bool, Change)>,
    motion: Option<(usize, bool, Instant)>,
    message: Option<(&'static str, Instant)>,
    wifi: bool,
    rows: Vec<Network>,
    page: usize,
    selected: Option<usize>,
    fetching: Option<Receiver<Networks>>,
    changing: Option<Receiver<Networks>>,
    error: Option<&'static str>,
}

fn confirmed(n: &Network, rows: &[Network]) -> bool {
    if n.connected {
        !rows.iter().any(|other| n.same(other) && other.connected)
    } else {
        rows.iter().any(|other| n.same(other) && other.connected)
    }
}
fn change(n: Network) -> Networks {
    wifi::change(&n)?;
    // WLAN accepts commands asynchronously. Report only an observed transition.
    for _ in 0..18 {
        std::thread::sleep(Duration::from_millis(650));
        if !wifi::changed(&n)? {
            continue;
        }
        let list = wifi::list()?;
        if confirmed(&n, &list) {
            return Ok(list);
        }
    }
    Err("Проверьте подключение в Windows")
}
fn worker<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new()
        .name("neon-connections".into())
        .spawn(move || {
            let _ = tx.send(f());
        });
    rx
}
fn reply<T>(pending: &mut Option<Receiver<T>>, fallback: impl FnOnce() -> T) -> Option<T> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(v) => v,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => fallback(),
    };
    *pending = None;
    Some(result)
}
impl Quick {
    pub(super) fn microphone_at(&self, x: i32, y: i32) -> bool {
        hit(self.wifi, x, y) == Some(Hit::Shortcut(6))
    }
    pub(super) fn open(&mut self) {
        self.close();
        self.mic.open();
        self.reading = None;
        self.radios = None;
        self.next = None;
        self.refresh();
    }
    pub(super) fn close(&mut self) {
        self.mic.press(false);
        self.link = None;
        self.status = Link::default();
        self.wifi = false;
        self.rows.clear();
        self.page = 0;
        self.selected = None;
        self.fetching = None;
        self.error = None;
        self.motion = None;
        self.message = None;
    }
    pub(super) fn height(&self) -> i32 {
        if self.wifi {
            451
        } else {
            391
        }
    }
    #[cfg(test)]
    pub(super) fn ready(&self) -> bool {
        self.radios.is_some() && self.link.is_none()
    }
    fn refresh(&mut self) {
        if self.reading.is_none() && self.power.is_none() {
            self.reading = Some(radios::read_async());
        }
        if !self.wifi && self.link.is_none() {
            self.link = Some(worker(|| Link {
                ethernet: crate::connections::ethernet(),
                gateway: crate::connections::probe().map(|(_, ms)| ms),
            }));
        }
        self.next = Some(Instant::now() + Duration::from_secs(4));
    }
    fn state(&self, i: usize) -> State {
        self.radios.map_or(State::Unknown, |a| a[i])
    }
    fn blocked(&self) -> bool {
        self.power.is_some() || self.changing.is_some()
    }
    fn notice(&mut self, text: &'static str) {
        self.message = Some((text, Instant::now()))
    }
    fn fetch(&mut self, list: fn() -> Networks) {
        if self.radios.is_none() || self.fetching.is_some() || self.blocked() {
            return;
        }
        self.selected = None;
        self.error = None;
        if matches!(self.state(0), State::Off | State::Disabled | State::Missing) {
            self.rows.clear();
            self.next = None;
            return;
        }
        self.fetching = Some(worker(list));
    }
    fn switch(&mut self, i: usize) -> Task {
        if self.blocked() {
            return Task::None;
        }
        match self.state(i) {
            State::On | State::Off => {
                let on = self.state(i) == State::Off;
                self.reading = None;
                self.message = None;
                self.error = None;
                self.power = Some((i, on, radios::start(i, on)));
                Task::None
            }
            _ if self.radios.is_none() => Task::None,
            _ => Task::Url([WIFI, BT][i]),
        }
    }
    fn result(&mut self, out: Networks) {
        self.selected = None;
        match out {
            Ok(rows) => {
                self.rows = rows;
                self.error = None;
            }
            Err(e) => {
                self.rows.clear();
                self.error = Some(e);
            }
        }
        self.page = self.page.min(self.pages() - 1);
    }
    pub(super) fn tick(&mut self) -> bool {
        self.tick_with(wifi::list)
    }
    fn tick_with(&mut self, list: fn() -> Networks) -> bool {
        let mut dirty = !self.wifi && self.mic.tick();
        // After sleep discard stale network rows, even if the radio is still on.
        if self.next.is_some_and(|due| {
            Instant::now().saturating_duration_since(due) > Duration::from_secs(12)
        }) && !self.blocked()
        {
            self.rows.clear();
            self.selected = None;
            self.fetching = None;
            self.reading = None;
            self.radios = None;
            self.link = None;
            self.status = Link::default();
            self.page = 0;
            self.error = None;
            dirty = true;
        }
        if self
            .message
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(6))
        {
            self.message = None;
            dirty = true
        }
        if self.next.is_none_or(|t| t <= Instant::now()) {
            self.refresh()
        }
        if let Some(states) = reply(&mut self.reading, || [State::Unknown; 2]) {
            let old = self.radios.replace(states);
            dirty |= old != Some(states);
            if self.wifi && old.map(|a| a[0]) != Some(states[0]) {
                if matches!(states[0], State::On | State::Unknown) {
                    self.fetch(list)
                } else {
                    self.fetching = None;
                    self.rows.clear();
                    self.selected = None;
                    self.page = 0;
                    self.error = None
                }
            }
        }
        if let Some(status) = reply(&mut self.link, Link::default) {
            dirty |= self.status != status;
            self.status = status;
        }
        if let Some((i, on, rx)) = &self.power {
            let (i, on) = (*i, *on);
            let result = rx.try_recv();
            if !matches!(result, Err(TryRecvError::Empty)) {
                self.power = None;
                self.next = None;
                match result {
                    Ok(Ok(())) => {
                        self.radios.get_or_insert([State::Unknown; 2])[i] =
                            if on { State::On } else { State::Off };
                        if crate::motion::animations_enabled() {
                            self.motion = Some((i, on, Instant::now()))
                        }
                    }
                    Ok(Err(e)) => self.notice(e),
                    _ => self.notice("Не удалось переключить радио"),
                }
                // Opening Wi-Fi while a switch is pending defers discovery.
                // A Bluetooth change or denied toggle won't change Wi-Fi's
                // reported state, so waiting for a state edge would stall.
                if self.wifi {
                    self.fetch(list);
                }
                dirty = true;
            }
        }
        if let Some(out) = reply(&mut self.fetching, || Err("Список сетей недоступен"))
        {
            self.result(out);
            dirty = true
        }
        if let Some(out) = reply(&mut self.changing, || Err("Ошибка подключения"))
        {
            let msg = out
                .as_ref()
                .map_or_else(|e| *e, |_| "Состояние сети обновлено");
            if self.wifi && !matches!(self.state(0), State::Off | State::Disabled | State::Missing)
            {
                // A failed command is not a failure to enumerate networks.
                // When returning to a reopened page the reply may also be
                // from an earlier visit. Request current rows in both cases.
                if out.is_err() || self.selected.is_none() {
                    self.fetch(list);
                } else {
                    self.result(out)
                }
            }
            self.notice(msg);
            dirty = true;
        }
        if let Some((_, _, at)) = self.motion {
            dirty = true;
            if at.elapsed() >= Duration::from_millis(175) {
                self.motion = None
            }
        }
        dirty
    }
    pub(super) fn animating(&self) -> bool {
        self.motion.is_some()
    }
    fn pages(&self) -> usize {
        self.rows.len().div_ceil(PAGE).max(1)
    }
    pub(super) fn scroll(&mut self, up: bool) -> bool {
        if !self.wifi || self.changing.is_some() {
            return false;
        }
        let n = if up {
            self.page.saturating_sub(1)
        } else {
            (self.page + 1).min(self.pages() - 1)
        };
        if n == self.page {
            return false;
        }
        self.page = n;
        self.selected = None;
        true
    }
    pub(super) fn click(&mut self, x: i32, y: i32) -> Task {
        match hit(self.wifi, x, y) {
            Some(Hit::Switch(i)) => return self.switch(i),
            Some(Hit::Details(0)) => {
                self.selected = None;
                self.wifi = true;
                self.message = None;
                if self.radios.is_some() && self.power.is_none() {
                    self.fetch(wifi::list)
                }
            }
            Some(Hit::Details(1)) => return Task::Back(system::BLUETOOTH),
            Some(Hit::Shortcut(i)) => {
                return match i {
                    0 => Task::Url("ms-settings:network-ethernet"),
                    1 => Task::Url("ms-settings:network-vpn"),
                    2 => Task::Url("ms-settings:network-status"),
                    3 => Task::Back(5),
                    4 => Task::Url("ms-settings:display"),
                    5 => Task::Center,
                    6 => {
                        self.mic.toggle();
                        Task::None
                    }
                    7 => Task::Back(2),
                    _ => Task::Shortcut(&[VK_LWIN, VK_A]),
                }
            }
            Some(Hit::Back) => {
                self.close();
                self.next = None;
            }
            Some(Hit::Windows) => return Task::Url(NETWORKS),
            Some(Hit::Settings) => return Task::Url(WIFI),
            Some(Hit::Refresh) => {
                self.next = None;
                self.message = None;
                self.fetch(wifi::list)
            }
            Some(Hit::Prev) => {
                self.scroll(true);
            }
            Some(Hit::Next) => {
                self.scroll(false);
            }
            Some(Hit::Network(i)) if self.fetching.is_none() && !self.blocked() => {
                let id = i + self.page * PAGE;
                if id < self.rows.len() {
                    self.selected = Some(id);
                    self.message = None
                }
            }
            Some(Hit::Apply)
                if self.radios.is_some() && self.fetching.is_none() && !self.blocked() =>
            {
                if matches!(self.state(0), State::Missing | State::Disabled) {
                    return Task::Url(WIFI);
                }
                if self.state(0) == State::Off {
                    return self.switch(0);
                }
                if let Some(n) = self.selected.and_then(|id| self.rows.get(id)).cloned() {
                    if !n.connected && !n.saved {
                        return Task::Url(NETWORKS);
                    }
                    self.message = None;
                    self.changing = Some(worker(move || change(n)));
                } else if self.rows.is_empty() {
                    return Task::Url(NETWORKS);
                }
            }
            _ => {}
        }
        Task::None
    }
}

fn glyph(b: &mut Pixmap, i: usize, x: f32, y: f32, ink: draw::Ink) {
    let mut p = tiny_skia::PathBuilder::new();
    if i == 0 {
        for r in [5., 9., 13.] {
            p.move_to(x - r, y + 5. - r * 0.52);
            p.quad_to(x, y + 5. - r * 1.72, x + r, y + 5. - r * 0.52);
        }
        circle(b, x, y + 7., 1.9, ink, T)
    } else {
        p.move_to(x - 7., y - 6.);
        for (u, v) in [(6., 5.), (0., 10.), (0., -10.), (6., -5.), (-7., 6.)] {
            p.line_to(x + u, y + v)
        }
    }
    line(b, &p.finish().unwrap(), &solid(ink), 2., T)
}
fn button(
    b: &mut Pixmap,
    f: &Fonts,
    s: &str,
    rect: (i32, i32, i32, i32),
    hot: bool,
    primary: bool,
) {
    let (x, y, w, h) = rect;
    let path = round(x as f32, y as f32, w as f32, h as f32, 11.);
    let paint = if primary {
        gradient(x as f32, y as f32, w as f32, 0., &[ICE, LILAC, PINK])
    } else {
        solid([171, 131, 229, if hot { 85 } else { 35 }])
    };
    fill(b, &path, &paint, T);
    if hot {
        line(b, &path, &solid(LILAC), 1., T)
    }
    text(
        b,
        &f.semibold,
        s,
        ((x + w / 2) as f32, (y + h / 2) as f32),
        if primary { 14.5 } else { 13.5 },
        0.,
        if primary {
            [18, 12, 30, 255]
        } else if hot {
            WHITE
        } else {
            PALE
        },
    );
}
fn state_label(state: State) -> &'static str {
    match state {
        State::On => "Вкл.",
        State::Off => "Выкл.",
        State::Unknown => "Нет данных",
        State::Missing => "Нет адаптера",
        State::Disabled => "Заблокировано",
    }
}
impl Quick {
    pub(super) fn paint(
        &self,
        b: &mut Pixmap,
        f: &Fonts,
        hover: Option<(i32, i32)>,
        speed: Option<(f64, f64)>,
    ) {
        let hot = hover.and_then(|(x, y)| hit(self.wifi, x, y));
        if self.wifi {
            self.paint_wifi(b, f, hot);
            return;
        }
        text(
            b,
            &f.semibold,
            "Быстрые настройки",
            (178., 26.),
            18.,
            0.,
            WHITE,
        );
        for (i, title) in ["Wi-Fi", "Bluetooth"].into_iter().enumerate() {
            let y = 50 + 66 * i as i32;
            let state = self.state(i);
            let on = state == State::On;
            let bank = round(18., y as f32, 320., 59., 14.);
            let active = hot == Some(Hit::Details(i));
            let over = hot == Some(Hit::Switch(i));
            fill(
                b,
                &bank,
                &solid([
                    169,
                    124,
                    236,
                    if active {
                        62
                    } else if on {
                        44
                    } else {
                        26
                    },
                ]),
                T,
            );
            if active || over {
                line(b, &bank, &solid([179, 142, 255, 158]), 1., T)
            }
            let cy = y as f32 + 29.5;
            circle(
                b,
                48.,
                cy,
                19.,
                if on { LILAC } else { [153, 127, 201, 60] },
                T,
            );
            glyph(b, i, 48., cy, if on { [25, 14, 39, 255] } else { PALE });
            label(b, f, title, (79, y + 18, 143), 16., WHITE);
            let busy = self.power.as_ref().is_some_and(|p| p.0 == i);
            let desc = if busy {
                "Переключение…".to_string()
            } else if self.radios.is_none() {
                "Проверка…".to_string()
            } else {
                format!(
                    "{}  ·  {}",
                    state_label(state),
                    if i == 0 {
                        "Сети"
                    } else {
                        "Устройства"
                    }
                )
            };
            label(
                b,
                f,
                &desc,
                (79, y + 40, 158),
                12.5,
                if on { ICE } else { PALE },
            );
            text(
                b,
                &f.semibold,
                "›",
                (246., cy - 1.),
                22.,
                0.,
                if active { WHITE } else { LILAC },
            );
            fill(
                b,
                &round(265., cy - 16., 1., 32., 0.),
                &solid([180, 144, 234, 64]),
                T,
            );
            if matches!(state, State::On | State::Off) {
                let mut k = if on { 1. } else { 0. };
                if let Some((id, direction, start)) = self.motion.filter(|m| m.0 == i) {
                    let t = crate::motion::fraction(start.elapsed().as_secs_f32() / 0.175);
                    k = if direction { t } else { 1. - t };
                    debug_assert_eq!(id, i);
                }
                let switch = round(278., cy - 12., 46., 24., 12.);
                let paint = if busy {
                    solid(ICE)
                } else if on {
                    gradient(278., cy, 46., 0., &[LILAC, PINK])
                } else {
                    solid([117, 98, 148, if over { 255 } else { 188 }])
                };
                fill(b, &switch, &paint, T);
                if over {
                    line(b, &switch, &solid(WHITE), 1., T)
                }
                circle(
                    b,
                    290. + 22. * k,
                    cy,
                    if over { 9.5 } else { 8.5 },
                    if on { [25, 13, 39, 255] } else { WHITE },
                    T,
                );
            } else {
                text(
                    b,
                    &f.semibold,
                    if self.radios.is_some() {
                        "Открыть"
                    } else {
                        "…"
                    },
                    (302., cy),
                    12.,
                    0.,
                    if over { WHITE } else { ICE },
                );
            }
        }
        for (i, s) in [
            "Ethernet",
            "VPN",
            "Сеть",
            "Микшер",
            "Экран",
            "Neon",
            self.mic.caption(),
            "Звук",
            "Панель Win",
        ]
        .into_iter()
        .enumerate()
        {
            button(
                b,
                f,
                s,
                (
                    18 + (i % 3) as i32 * 109,
                    190 + (i / 3) as i32 * 46,
                    102,
                    38,
                ),
                hot == Some(Hit::Shortcut(i)),
                i == 6 && self.mic.on(),
            );
        }
        let rates = speed.map_or_else(
            || "Статистика сети".into(),
            |(a, z)| format!("↓ {a:.1}    ↑ {z:.1}  КБ/с").replace('.', ","),
        );
        text(b, &f.semibold, &rates, (178., 341.), 14., 0., ICE);
        if let Some(msg) = self.mic.message().or_else(|| self.message.map(|p| p.0)) {
            label(b, f, msg, (19, 366, 318), 12.5, PINK);
        } else {
            let msg = self.status.caption();
            text(b, &f.semibold, &msg, (178., 365.), 12.5, 0., PALE)
        }
    }
    fn paint_wifi(&self, b: &mut Pixmap, f: &Fonts, hot: Option<Hit>) {
        text(b, &f.semibold, "Сети Wi-Fi", (178., 30.), 18., 0., WHITE);
        button(
            b,
            f,
            "Назад",
            (18, 14, 82, 37),
            hot == Some(Hit::Back),
            false,
        );
        button(
            b,
            f,
            "Обновить",
            (256, 14, 82, 37),
            hot == Some(Hit::Refresh),
            false,
        );
        let busy = self.blocked() || self.fetching.is_some();
        let start = PAGE * self.page;
        let selected = self.selected.and_then(|i| self.rows.get(i));
        for (row, n) in self.rows.iter().skip(start).take(PAGE).enumerate() {
            let y = 67 + row as i32 * ROW;
            let active = self.selected == Some(start + row);
            let over = !busy && hot == Some(Hit::Network(row));
            let path = round(18., y as f32, 320., 51., 12.);
            fill(
                b,
                &path,
                &solid([
                    168,
                    125,
                    236,
                    if active {
                        88
                    } else if over {
                        60
                    } else {
                        29
                    },
                ]),
                T,
            );
            if active {
                line(b, &path, &edge(356., 451.), 1.2, T)
            }
            for j in 0..4 {
                let h = 5. + 4. * j as f32;
                fill(
                    b,
                    &round(31. + 6. * j as f32, y as f32 + 34. - h, 4., h, 1.8),
                    &solid(if n.signal > 25 * j {
                        if n.connected {
                            PINK
                        } else {
                            ICE
                        }
                    } else {
                        [144, 130, 179, 93]
                    }),
                    T,
                );
            }
            label(b, f, &n.name, (67, y + 16, 207), 15., WHITE);
            let security = if n.secured {
                "Защищённая"
            } else {
                "Открытая"
            };
            let note = if n.connected {
                "Подключено"
            } else if n.saved {
                "Сохранена"
            } else {
                "Новая"
            };
            label(
                b,
                f,
                &format!("{note}  ·  {security}"),
                (67, y + 35, 220),
                12.,
                if n.connected { PINK } else { PALE },
            );
            text(
                b,
                &f.semibold,
                &format!("{}%", n.signal),
                (304., y as f32 + 25.),
                13.,
                0.,
                if active { WHITE } else { LILAC },
            );
        }
        if self.rows.is_empty() {
            circle(b, 178., 137., 26., [182, 140, 246, 39], T);
            glyph(b, 0, 178., 137., LILAC);
            let title = if self.power.as_ref().is_some_and(|p| p.0 == 1) {
                "Переключение Bluetooth…"
            } else if self.power.is_some() {
                "Переключение Wi-Fi…"
            } else if self.changing.is_some() {
                "Проверяю подключение…"
            } else if self.fetching.is_some() || self.radios.is_none() {
                "Получаю список сетей…"
            } else if self.error.is_some() {
                "Список сетей недоступен"
            } else {
                match self.state(0) {
                    State::Off => "Wi-Fi выключен",
                    State::Missing => "Нет адаптера Wi-Fi",
                    State::Disabled => "Wi-Fi заблокирован",
                    _ => "Сети не найдены",
                }
            };
            text(b, &f.semibold, title, (178., 193.), 16., 0., WHITE);
            if let Some(msg) = self.error {
                label(b, f, msg, (26, 221, 304), 12., PALE)
            }
        }
        if self.pages() > 1 {
            button(b, f, "‹", (18, 300, 41, 31), hot == Some(Hit::Prev), false);
            button(b, f, "›", (297, 300, 41, 31), hot == Some(Hit::Next), false);
        }
        if let Some((msg, _)) = self.message {
            label(
                b,
                f,
                msg,
                (
                    if self.pages() > 1 { 65 } else { 20 },
                    316,
                    if self.pages() > 1 { 226 } else { 316 },
                ),
                12.5,
                ICE,
            );
        } else {
            let info = if self.pages() > 1 {
                format!("{} / {}", self.page + 1, self.pages())
            } else if selected.is_some_and(|n| !n.connected && !n.saved) {
                "Выберите эту сеть в окне Windows".into()
            } else if self.rows.is_empty() {
                String::new()
            } else {
                "Выберите сеть".into()
            };
            text(b, &f.semibold, &info, (178., 316.), 13., 0., PALE);
        }
        let title = if self.changing.is_some() {
            if selected.is_some_and(|n| n.connected) {
                "Отключение…"
            } else {
                "Подключение…"
            }
        } else if busy || self.radios.is_none() {
            "Подождите…"
        } else if self.state(0) == State::Off {
            "Включить Wi-Fi"
        } else if matches!(self.state(0), State::Missing | State::Disabled) {
            "Открыть параметры Wi-Fi"
        } else if let Some(n) = selected {
            if n.connected {
                "Отключиться"
            } else if n.saved {
                "Подключиться"
            } else {
                "Подключить через Windows"
            }
        } else if self.rows.is_empty() {
            "Открыть список Windows"
        } else {
            "Выберите сеть из списка"
        };
        let actionable =
            !busy && self.radios.is_some() && (selected.is_some() || self.rows.is_empty());
        button(
            b,
            f,
            title,
            (18, 345, 320, 42),
            actionable && hot == Some(Hit::Apply),
            actionable,
        );
        button(
            b,
            f,
            "Сети Windows",
            (18, 395, 156, 38),
            hot == Some(Hit::Windows),
            false,
        );
        button(
            b,
            f,
            "Параметры Wi-Fi",
            (182, 395, 156, 38),
            hot == Some(Hit::Settings),
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> Quick {
        Quick {
            radios: Some([State::On, State::Off]),
            next: Some(Instant::now() + Duration::from_secs(60)),
            status: Link {
                ethernet: Some(2500),
                gateway: Some(Some(2)),
            },
            ..Default::default()
        }
    }
    fn networks() -> Vec<Network> {
        vec![
            Network::demo("Tokyo 5G", 98, true, true),
            Network::demo("Домашняя сеть", 79, false, true),
            Network::demo("Neon · Guest", 56, false, false),
            Network::demo("Studio West — длинное название сети", 37, false, false),
            Network::demo("Другая сеть", 11, false, false),
        ]
    }
    #[test]
    fn gateway_timeout_differs_from_missing_route_and_closed_page_resets_it() {
        let mut q = demo();
        assert!(q.status.caption().contains("2 мс"));
        q.status.gateway = Some(Some(0));
        assert!(q.status.caption().contains("<1 мс"));
        q.status.gateway = Some(None);
        assert!(q.status.caption().contains("без ответа"));
        q.close();
        assert_eq!(q.status.caption(), "Сеть");
    }

    fn fresh_networks() -> Networks {
        Ok(vec![Network::demo("Fresh", 70, true, true)])
    }

    #[test]
    fn deferred_wifi_discovery_survives_bluetooth_and_denied_switch() {
        for (index, result) in [(1, Ok(())), (0, Err("Доступ запрещён"))] {
            let mut q = demo();
            let (tx, rx) = channel();
            q.power = Some((index, index == 1, rx));
            assert!(matches!(q.click(80, 72), Task::None));
            assert!(q.wifi && q.fetching.is_none());
            tx.send(result).unwrap();
            assert!(q.tick_with(fresh_networks));
            assert!(q.fetching.is_some() || q.rows.first().is_some_and(|n| n.name == "Fresh"));
            assert_eq!(q.state(0), State::On);
            assert_eq!(q.message.map(|m| m.0), result.err());
        }
    }

    #[test]
    fn failed_connection_does_not_replace_list_with_access_error() {
        let mut q = demo();
        q.wifi = true;
        q.result(Ok(networks()));
        q.selected = Some(1);
        let (tx, rx) = channel();
        q.changing = Some(rx);
        tx.send(Err("Сеть недоступна")).unwrap();
        assert!(q.tick_with(fresh_networks));
        assert_eq!(q.message.unwrap().0, "Сеть недоступна");
        assert!(q.error.is_none() && q.selected.is_none());
        let start = Instant::now();
        while q.fetching.is_some() {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::yield_now();
            q.tick_with(fresh_networks);
        }
        assert_eq!(q.rows.len(), 1);
        assert_eq!(q.rows[0].name, "Fresh");
    }

    #[test]
    fn lost_adapter_resets_wifi_page_and_drops_inflight_scan() {
        let mut q = demo();
        q.wifi = true;
        q.result(Ok(networks()));
        q.scroll(false);
        q.selected = Some(4);
        let (scan, rx) = channel();
        q.fetching = Some(rx);
        let (tx, rx) = channel();
        q.reading = Some(rx);
        tx.send([State::Missing, State::On]).unwrap();
        assert!(q.tick_with(fresh_networks));
        assert_eq!(q.page, 0);
        assert!(q.rows.is_empty() && q.selected.is_none());
        assert!(scan.send(Ok(networks())).is_err());
    }

    #[test]
    fn switches_separate_from_lists_and_shortcuts() {
        for i in 0..2 {
            let y = 79 + i as i32 * 66;
            assert_eq!(hit(false, 255, y), Some(Hit::Details(i)));
            assert_eq!(hit(false, 280, y), Some(Hit::Switch(i)));
            assert_eq!(hit(false, 325, y), Some(Hit::Switch(i)));
            assert!(hit(false, 330, y + 31).is_none());
        }
        let mut q = demo();
        assert!(matches!(q.click(173, 138), Task::Back(system::BLUETOOTH)));
        assert!(matches!(
            q.click(46, 205),
            Task::Url("ms-settings:network-ethernet")
        ));
        assert!(matches!(
            q.click(145, 207),
            Task::Url("ms-settings:network-vpn")
        ));
        assert_eq!(hit(false, 50, 291), Some(Hit::Shortcut(6)));
        assert!(matches!(q.click(191, 308), Task::Back(2)));
        q.wifi = true;
        assert!(matches!(q.click(248, 412), Task::Url(WIFI)));
        q.wifi = false;
        assert!(matches!(q.click(120, 226), Task::None));
        assert!(q.power.is_none());
    }
    #[test]
    fn network_selection_has_no_side_effect_and_is_reset_on_navigation() {
        let mut q = demo();
        q.wifi = true;
        q.result(Ok(networks()));
        assert!(matches!(q.click(113, 81), Task::None));
        assert_eq!(q.selected, Some(0));
        assert!(q.changing.is_none());
        assert!(q.scroll(false));
        assert_eq!(q.selected, None);
        assert!(matches!(q.click(63, 80), Task::None));
        assert_eq!(q.selected, Some(4));
        assert!(matches!(q.click(234, 359), Task::Url(NETWORKS)));
        assert!(q.changing.is_none());
        q.result(Err("Нет доступа"));
        assert!(q.rows.is_empty() && q.selected.is_none() && q.page == 0);
        assert!(matches!(q.click(40, 31), Task::None));
        assert!(!q.wifi);
    }
    #[test]
    fn loading_networks_cannot_trigger_windows_or_a_connection() {
        let mut q = Quick {
            wifi: true,
            ..Default::default()
        };
        assert!(matches!(q.click(77, 359), Task::None));
        assert!(matches!(q.click(259, 19), Task::None));
        assert!(q.fetching.is_none() && q.changing.is_none() && q.power.is_none());
    }
    #[test]
    fn missing_adapter_offers_settings_not_connection() {
        let mut q = demo();
        q.wifi = true;
        q.radios = Some([State::Missing, State::Off]);
        assert!(matches!(q.click(27, 362), Task::Url(WIFI)));
        assert!(q.power.is_none() && q.changing.is_none());
    }
    #[test]
    fn confirmed_connection_needs_matching_profile() {
        let n = Network::demo("Office", 70, false, true);
        let current = Network::demo("Office", 62, true, true);
        assert!(!confirmed(&n, &networks()));
        assert!(confirmed(&n, std::slice::from_ref(&current)));
        assert!(!confirmed(&current, std::slice::from_ref(&current)));
        assert!(confirmed(&current, &[n]));
    }
    #[test]
    fn power_denial_and_success_without_hardware() {
        let mut q = demo();
        let (tx, rx) = channel();
        q.power = Some((1, true, rx));
        assert!(matches!(q.click(308, 142), Task::None));
        tx.send(Err("Доступ запрещён")).unwrap();
        assert!(q.tick());
        assert_eq!(q.state(1), State::Off);
        assert!(q.message.is_some());
        q.next = Some(Instant::now() + Duration::from_secs(60));
        let (tx, rx) = channel();
        q.power = Some((1, true, rx));
        tx.send(Ok(())).unwrap();
        assert!(q.tick());
        assert_eq!(q.state(1), State::On);
    }
    #[test]
    #[ignore = "render synthetic radio cards with installed Windows fonts"]
    fn quick_examples() {
        let f = Fonts::load().unwrap();
        let _ = register(Some(DefWindowProcW));
        let mut popup = Flyout::new();
        popup.kind = 1;
        popup.speed = Some((255., 13.4));
        let bar = Rect::new(0, 720, 1366, 48);
        for id in ["main", "networks", "off", "denied"] {
            let mut q = demo();
            q.mic = microphone::Mic::demo();
            q.wifi = id != "main";
            match id {
                "networks" => {
                    q.result(Ok(networks()));
                    q.selected = Some(1);
                }
                "off" => q.radios = Some([State::Off; 2]),
                "denied" => q.result(Err("Проверьте доступ к расположению в Windows")),
                _ => {}
            }
            popup.quick = q;
            let r = popup.rect(bar);
            let image = popup.paint(&f, r);
            assert_eq!(image.width(), 356);
            if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
                image
                    .save_png(std::path::PathBuf::from(dir).join(format!("quick-{id}.png")))
                    .unwrap();
            }
        }
    }
}
