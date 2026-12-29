#[path = "dock_microphone.rs"]
mod microphone;
#[path = "dock_mixer.rs"]
pub mod mixer;
#[path = "dock_quick.rs"]
mod quick;
#[path = "dock_system.rs"]
mod system;
use super::*;
use crate::draw::{
    circle, edge, fill, gradient, line, round, solid, text, ICE, LILAC, PALE, PINK, WHITE,
};
use chrono::{Datelike, Months, NaiveDate};
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, *},
    System::Com::*,
};
const WIDTH: i32 = 356;
const T: Transform = Transform {
    sx: 1.,
    sy: 1.,
    kx: 0.,
    ky: 0.,
    tx: 0.,
    ty: 0.,
};

#[derive(Copy, Clone)]
enum Action {
    Read,
    Set(u8),
    Step(i8),
    Toggle,
}
type Level = Option<(u8, bool)>;
fn endpoint(action: Action, output: Option<&str>) -> windows::core::Result<(u8, bool)> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let device = if let Some(id) = output {
            enumerator.GetDevice(windows::core::PCWSTR(wide(id).as_ptr()))?
        } else {
            enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?
        };
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        let read = || {
            volume
                .GetMasterVolumeLevelScalar()
                .map(|v| (v * 100.).round() as u8)
        };
        let set = |n: u8| volume.SetMasterVolumeLevelScalar(n.min(100) as f32 / 100., null());
        match action {
            Action::Read => (),
            Action::Set(n) => set(n)?,
            Action::Step(n) => set(read()?.saturating_add_signed(n))?,
            Action::Toggle => volume.SetMute(!volume.GetMute()?.as_bool(), null())?,
        }
        Ok((read()?, volume.GetMute()?.as_bool()))
    }
}
fn volume_worker(output: Option<String>) -> (Sender<Action>, Receiver<Level>) {
    let (cmd, rx) = channel();
    let (tx, state) = channel();
    std::thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        while let Ok(action) = rx.recv() {
            if tx.send(endpoint(action, output.as_deref()).ok()).is_err() {
                break;
            }
        }
        CoUninitialize();
    });
    (cmd, state)
}

pub struct Flyout {
    pub effects: bool,
    layer: Layer,
    kind: usize,
    notices: Vec<(String, String)>,
    quick: quick::Quick,
    pressed_audio: Option<(u128, bool)>,
    speed: Option<(f64, f64)>,
    alpha: u8,
    volume: Level,
    panel: Option<system::Panel>,
    selected: Option<String>,
    mixer: Option<mixer::Mixer>,
    send: Sender<Action>,
    recv: Receiver<Level>,
    month: NaiveDate,
    opened: Instant,
    last_poll: Instant,
    dirty: bool,
    dragging: bool,
    last_value: Option<u8>,
    hover: Option<(i32, i32)>,
}
impl Flyout {
    pub fn new() -> Self {
        let (send, recv) = volume_worker(None);
        let layer = Layer::new("Neon · Управление", true);
        unsafe {
            SetWindowLongPtrW(layer.hwnd, GWLP_USERDATA, 1);
        }
        Self {
            effects: true,
            layer,
            kind: 0,
            notices: Vec::new(),
            quick: Default::default(),
            pressed_audio: None,
            speed: None,
            alpha: 0,
            volume: None,
            panel: None,
            selected: None,
            mixer: None,
            send,
            recv,
            month: draw::local().date(),
            opened: Instant::now(),
            last_poll: Instant::now(),
            dirty: false,
            dragging: false,
            last_value: None,
            hover: None,
        }
    }
    pub fn notify(&mut self, message: &str) {
        self.notices.insert(
            0,
            (
                draw::local().format("%H:%M").to_string(),
                message.chars().take(128).collect(),
            ),
        );
        self.notices.truncate(6);
        self.dirty = true;
    }
    pub fn owns(&self, h: HWND) -> bool {
        self.layer.hwnd == h
    }
    pub fn visible(&self) -> bool {
        self.kind != 0
    }
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
    pub fn hide(&mut self) {
        self.up();
        self.mixer = None;
        self.panel = None;
        self.quick.close();
        self.layer.hide();
        self.kind = 0;
    }
    fn rect(&self, bar: Rect) -> Rect {
        let height = match self.kind {
            6..=9 => self.panel.as_ref().map_or(187, system::Panel::height),
            5 => self.mixer.as_ref().map_or(182, mixer::Mixer::height),
            3 | 4 => 380,
            1 => self.quick.height(),
            2 => 210,
            _ => 160,
        };
        Rect::new(bar.right() - WIDTH - 8, bar.y - height - 8, WIDTH, height)
    }
    #[cfg(test)]
    pub(super) fn verify_output_panel(&mut self) {
        assert_eq!(self.kind, system::OUTPUT);
        let start = Instant::now();
        while !self.panel.as_mut().unwrap().tick() {
            assert!(start.elapsed() < std::time::Duration::from_secs(8));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let r = self.rect(Rect::new(0, 1080, 1920, 0));
        assert_eq!(r.bottom(), 1072);
        let pix = self.paint(&Fonts::load().unwrap(), r);
        assert_eq!(pix.height(), r.h as u32);
        assert!(!visible(self.layer.hwnd));
    }
    pub fn outputs(&mut self) {
        if self.kind != system::OUTPUT {
            self.toggle(system::OUTPUT);
        }
    }
    pub fn toggle(&mut self, k: usize) {
        if k == self.kind {
            self.hide();
            return;
        }
        self.up();
        self.mixer = (k == 5).then(mixer::Mixer::new);
        self.panel = (6..=9).contains(&k).then(|| system::Panel::new(k));
        if self.kind == 1 {
            self.quick.close()
        }
        self.kind = k;
        if k == 1 {
            self.quick.open()
        }
        self.opened = Instant::now();
        self.last_poll = self.opened;
        self.dirty = true;
        self.month = draw::local().date().with_day(1).unwrap();
        if k == 2 {
            self.quick.mic.open();
            self.default_output();
            let _ = self.send.send(Action::Read);
        }
    }
    pub fn speed(&mut self, speed: Option<(f64, f64)>) {
        if self.speed != speed {
            self.speed = speed;
            if self.kind == 1 {
                self.dirty = true
            }
        }
    }
    fn default_output(&mut self) {
        if self.selected.take().is_some() {
            (self.send, self.recv) = volume_worker(None);
            self.volume = None;
        }
    }
    pub fn ensure_volume(&mut self) {
        self.default_output();
        if self.kind != 2 {
            self.toggle(2);
        }
    }
    pub fn wheel(&mut self, up: bool) {
        if self.kind == 1 {
            self.dirty |= self.quick.scroll(up);
            return;
        }
        if let Some(panel) = self.panel.as_mut() {
            panel.scroll(up);
            self.dirty = true;
            return;
        }
        if let Some(mixer) = self.mixer.as_mut() {
            mixer.scroll(up);
            self.dirty = true;
        } else if self.kind == 4 {
            self.shift(!up);
        } else if self.kind == 2 {
            let _ = self.send.send(Action::Step(if up { 2 } else { -2 }));
        }
    }
    fn shift(&mut self, next: bool) {
        let month = if next {
            self.month.checked_add_months(Months::new(1))
        } else {
            self.month.checked_sub_months(Months::new(1))
        };
        if let Some(m) = month {
            self.month = m;
            self.dirty = true;
        }
    }
    pub fn down(&mut self, h: HWND, p: POINT) {
        self.pressed_audio = None;
        let mic_hit = self.owns(h)
            && bounds(h).is_some_and(|r| {
                let (x, y) = (p.x - r.x, p.y - r.y);
                self.pressed_audio = self.panel.as_ref().and_then(|panel| panel.audio_at(x, y));
                match self.kind {
                    1 => self.quick.microphone_at(x, y),
                    2 => (18..228).contains(&x) && (153..191).contains(&y),
                    _ => false,
                }
            });
        self.quick.mic.press(mic_hit);
        if self.owns(h) && self.kind == 5 {
            if let (Some(r), Some(mixer)) = (bounds(h), self.mixer.as_mut()) {
                if mixer.down(p.x - r.x, p.y - r.y) {
                    self.dragging = true;
                    unsafe {
                        SetCapture(h);
                    }
                    self.drag(p);
                }
            }
        }
        if self.owns(h) && self.kind == 2 {
            if let Some(r) = bounds(h) {
                if (52..=94).contains(&(p.y - r.y)) && self.volume.is_some() {
                    self.last_value = None;
                    self.dragging = true;
                    unsafe {
                        SetCapture(h);
                    }
                    self.drag(p);
                }
            }
        }
    }
    pub fn drag(&mut self, p: POINT) {
        if self.dragging {
            if let Some(r) = bounds(self.layer.hwnd) {
                if let Some(mixer) = self.mixer.as_mut() {
                    mixer.drag(p.x - r.x);
                    self.dirty = true;
                    return;
                }
                let value = ((p.x - r.x - 26).clamp(0, 304) * 100 + 152) / 304;
                let value = value as u8;
                if self.last_value != Some(value) {
                    self.last_value = Some(value);
                    let _ = self.send.send(Action::Set(value));
                }
            }
        }
    }
    pub fn up(&mut self) {
        self.pressed_audio = None;
        self.quick.mic.press(false);
        if let Some(mixer) = self.mixer.as_mut() {
            mixer.up();
        }
        if std::mem::take(&mut self.dragging) && unsafe { GetCapture() } == self.layer.hwnd {
            unsafe {
                ReleaseCapture();
            }
        }
    }
    pub fn click(&mut self, p: POINT) {
        let Some(r) = bounds(self.layer.hwnd) else {
            return;
        };
        let (x, y) = (p.x - r.x, p.y - r.y);
        if self.dragging {
            return;
        }
        if self.kind == 1 || self.panel.is_some() {
            let action = if self.kind == 1 {
                self.quick.click(x, y)
            } else {
                self.panel.as_mut().unwrap().click(x, y)
            };
            self.dirty = true;
            match action {
                system::Task::None => (),
                system::Task::AudioLink(id, connected) => {
                    if self.pressed_audio.take() != Some((id, connected)) {
                        return;
                    }
                    if let Some(panel) = self.panel.as_mut() {
                        panel.change_link(id, connected)
                    }
                }
                system::Task::Pair => {
                    self.hide();
                    quick::pair();
                }
                system::Task::Center => {
                    self.hide();
                    crate::ui::open_center()
                }
                system::Task::Back(k) => self.toggle(k),
                system::Task::Output(id, title) => {
                    self.toggle(2);
                    self.selected = Some(title);
                    self.volume = None;
                    (self.send, self.recv) = volume_worker(Some(id));
                    let _ = self.send.send(Action::Read);
                }
                system::Task::Layout(layout) => {
                    self.hide();
                    if !system::request_layout(layout) {
                        hotkey(&[VK_LWIN, VK_SPACE]);
                    }
                }
                system::Task::Url(url) => {
                    self.hide();
                    open(url);
                }
                system::Task::Shortcut(keys) => {
                    self.hide();
                    hotkey(keys);
                }
            }
            return;
        }
        if self.kind == 5 {
            if self.mixer.as_mut().is_some_and(|m| m.profile_click(x, y)) {
                self.dirty = true;
                return;
            }
            match (x, y) {
                (16..=58, 16..=52) => self.wheel(true),
                (298..=340, 16..=52) => self.wheel(false),
                (18..=131, _) if (r.h - 55..=r.h - 19).contains(&y) => self.toggle(2),
                (139..=338, _) if (r.h - 55..=r.h - 19).contains(&y) => {
                    self.hide();
                    open("ms-settings:apps-volume");
                }
                _ => {}
            }
            return;
        }
        if self.kind == 3 {
            match (x, y) {
                (19..=173, 325..=363) => {
                    self.notices.clear();
                    self.dirty = true;
                }
                (183..=337, 325..=363) => self.toggle(system::NOTICES),
                _ => {}
            }
            return;
        }
        if self.kind == 4 {
            match (x, y) {
                (12..=62, 10..=60) => self.shift(false),
                (294..=344, 10..=60) => self.shift(true),
                (20..=170, 322..=368) => {
                    self.month = draw::local().date().with_day(1).unwrap();
                    self.dirty = true;
                }
                (180..=338, 322..=368) => {
                    self.hide();
                    hotkey(&[VK_LWIN, VK_MENU, VK_D]);
                }
                _ => {}
            }
            return;
        }

        if self.kind == 2 && (104..142).contains(&y) {
            let column = match x {
                18..119 => 0,
                127..228 => 1,
                236..337 => 2,
                _ => return,
            };
            match column {
                0 if self.volume.is_none() => self.toggle(system::OUTPUT),
                0 => {
                    let _ = self.send.send(Action::Toggle);
                }
                1 if self.selected.is_some() => {
                    self.hide();
                    open("ms-settings:sound");
                }
                1 => self.toggle(5),
                _ => self.toggle(system::OUTPUT),
            }
        }
        if self.kind == 2 && (153..191).contains(&y) {
            if (18..228).contains(&x) {
                self.quick.mic.toggle();
                self.dirty = true;
            } else if (236..337).contains(&x) {
                self.hide();
                open("ms-settings:sound");
            }
        }
    }
    pub fn animate(&mut self, fonts: &Fonts, bar: Rect) -> bool {
        if !self.visible() {
            return false;
        }
        if self.kind == 1 {
            self.dirty |= self.quick.tick();
        } else if self.kind == 2 {
            self.dirty |= self.quick.mic.tick();
        }
        if let Some(panel) = self.panel.as_mut() {
            self.dirty |= panel.tick();
        }
        if let Some(mixer) = self.mixer.as_mut() {
            self.dirty |= mixer.tick();
        }
        let p = cursor();
        let t = if self.effects && crate::ui::animations_enabled() {
            crate::motion::fraction(self.opened.elapsed().as_secs_f32() / 0.16)
        } else {
            1.
        };
        let mut r = self.rect(bar);
        r.y += (8. * (1. - t)).round() as i32;
        let pos = (p.x - r.x, p.y - r.y);
        let hover = (pos.0 >= 0 && pos.0 < r.w && pos.1 >= 0 && pos.1 < r.h).then_some(pos);
        if !self.dragging
            && hover.is_none()
            && p.y < bar.y
            && unsafe {
                GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0
            }
        {
            self.hide();
            return false;
        }
        if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 } {
            self.hide();
            return false;
        }
        if self.hover != hover {
            self.hover = hover;
            self.dirty = true;
        }
        if self.kind == 2 && !self.dragging && self.last_poll.elapsed().as_millis() > 500 {
            self.last_poll = Instant::now();
            let _ = self.send.send(Action::Read);
        }

        while let Ok(value) = self.recv.try_recv() {
            if value != self.volume {
                self.volume = value;
                self.dirty = true;
            }
        }

        let alpha = (t * 255.).clamp(1., 255.) as u8;
        if self.dirty {
            let b = self.paint(fonts, r);
            self.layer.upload(r, &b, alpha);
        } else if self.alpha != alpha {
            self.layer.present(r, alpha);
        }
        self.alpha = alpha;
        self.layer.place(r, HWND_TOPMOST);
        self.dirty = false;
        t < 1. || self.dragging || (self.kind == 1 && self.quick.animating())
    }
    fn paint(&self, f: &Fonts, r: Rect) -> Pixmap {
        let mut b = Pixmap::new(WIDTH as u32, r.h as u32).unwrap();
        let body = round(2., 2., 352., r.h as f32 - 4., 20.);
        fill(
            &mut b,
            &body,
            &gradient(
                0.,
                0.,
                352.,
                r.h as f32,
                &[[45, 27, 64, 253], [26, 18, 44, 252], [17, 13, 31, 255]],
            ),
            T,
        );
        line(&mut b, &body, &edge(352., r.h as f32), 1.4, T);
        let button = |b: &mut Pixmap, s: &str, x: i32, y: i32, w: i32| {
            let hot = self
                .hover
                .is_some_and(|(a, c)| a >= x && a < x + w && c >= y && c < y + 38);
            fill(
                b,
                &round(x as f32, y as f32, w as f32, 38., 11.),
                &solid([171, 131, 229, if hot { 110 } else { 38 }]),
                T,
            );
            text(
                b,
                &f.semibold,
                s,
                ((x + w / 2) as f32, (y + 19) as f32),
                14.,
                0.,
                if hot { WHITE } else { PALE },
            );
        };
        match self.kind {
            6..=9 => {
                if let Some(panel) = self.panel.as_ref() {
                    panel.paint(&mut b, f, self.hover);
                }
            }
            5 => {
                if let Some(mixer) = self.mixer.as_ref() {
                    mixer.paint(&mut b, f, self.hover);
                }
            }
            2 => {
                let (volume, mute) = self.volume.unwrap_or_default();
                let title = if self.volume.is_none() {
                    "Нет данных о громкости".into()
                } else if mute {
                    format!("Без звука   ·   {volume}%")
                } else {
                    format!("Громкость   ·   {volume}%")
                };
                let ty = if let Some(name) = &self.selected {
                    crate::launcher::label(&mut b, f, name, (26, 46, 304), 13., LILAC);
                    23.
                } else {
                    32.
                };
                text(&mut b, &f.semibold, &title, (178., ty), 18., 0., WHITE);
                let length = volume as f32 * 3.04;
                fill(
                    &mut b,
                    &round(26., 69., 304., 8., 4.),
                    &solid([73, 54, 94, 255]),
                    T,
                );
                if length > 2. {
                    fill(
                        &mut b,
                        &round(26., 69., length, 8., 4.),
                        &gradient(26., 69., 304., 0., &[ICE, LILAC, PINK]),
                        T,
                    );
                }
                circle(
                    &mut b,
                    26. + length,
                    73.,
                    9.,
                    if mute { LILAC } else { WHITE },
                    T,
                );
                button(
                    &mut b,
                    if self.volume.is_none() {
                        "К выбору"
                    } else if mute {
                        "Включить"
                    } else {
                        "Без звука"
                    },
                    18,
                    104,
                    101,
                );
                button(
                    &mut b,
                    if self.selected.is_some() {
                        "Параметры"
                    } else {
                        "Микшер"
                    },
                    127,
                    104,
                    101,
                );
                button(&mut b, "Устройства", 236, 104, 101);
                button(&mut b, self.quick.mic.label(), 18, 153, 210);
                button(&mut b, "Ввод", 236, 153, 101);
                circle(
                    &mut b,
                    34.,
                    172.,
                    3.5,
                    if self.quick.mic.on() { ICE } else { PINK },
                    T,
                );
                if let Some(msg) = self.quick.mic.message() {
                    fill(
                        &mut b,
                        &round(18., 151., 211., 43., 11.),
                        &solid([53, 29, 59, 255]),
                        T,
                    );
                    crate::launcher::label(&mut b, f, msg, (25, 172, 196), 12., PINK);
                }
            }
            3 => {
                text(
                    &mut b,
                    &f.semibold,
                    "События Neon",
                    (178., 34.),
                    18.,
                    0.,
                    WHITE,
                );
                if self.notices.is_empty() {
                    text(
                        &mut b,
                        &f.semibold,
                        "Новых событий нет",
                        (178., 180.),
                        15.,
                        0.,
                        PALE,
                    );
                }
                for (i, (when, title)) in self.notices.iter().enumerate() {
                    let y = 76. + i as f32 * 42.;
                    circle(&mut b, 27., y, 3., if i == 0 { PINK } else { LILAC }, T);
                    text(&mut b, &f.semibold, when, (61., y), 13., 0., ICE);
                    crate::launcher::label(
                        &mut b,
                        f,
                        title,
                        (96, y as i32, 235),
                        14.,
                        if i == 0 { WHITE } else { PALE },
                    );
                    fill(
                        &mut b,
                        &round(22., y + 20., 310., 1., 0.5),
                        &solid([181, 151, 232, 42]),
                        T,
                    );
                }
                button(&mut b, "Очистить", 19, 325, 154);
                button(&mut b, "Уведомления Win", 183, 325, 154);
            }
            4 => {
                let months = [
                    "Январь",
                    "Февраль",
                    "Март",
                    "Апрель",
                    "Май",
                    "Июнь",
                    "Июль",
                    "Август",
                    "Сентябрь",
                    "Октябрь",
                    "Ноябрь",
                    "Декабрь",
                ];
                text(
                    &mut b,
                    &f.semibold,
                    &format!(
                        "{}  {}",
                        months[self.month.month0() as usize],
                        self.month.year()
                    ),
                    (178., 35.),
                    18.,
                    0.,
                    WHITE,
                );
                button(&mut b, "‹", 16, 16, 42);
                button(&mut b, "›", 298, 16, 42);
                for (i, s) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
                    .iter()
                    .enumerate()
                {
                    text(
                        &mut b,
                        &f.semibold,
                        s,
                        (43. + i as f32 * 45., 77.),
                        13.,
                        0.,
                        if i >= 5 { PINK } else { LILAC },
                    );
                }
                let today = draw::local().date();
                for day in 1..=31 {
                    let Some(date) = self.month.with_day(day) else {
                        break;
                    };
                    let i = day - 1 + self.month.weekday().num_days_from_monday();
                    let pos = (43. + (i % 7) as f32 * 45., 110. + (i / 7) as f32 * 36.);
                    if date == today {
                        circle(&mut b, pos.0, pos.1, 16., [176, 68, 162, 255], T);
                    }
                    text(
                        &mut b,
                        &f.semibold,
                        &day.to_string(),
                        pos,
                        15.,
                        0.,
                        if i % 7 >= 5 && date != today {
                            PINK
                        } else {
                            WHITE
                        },
                    );
                }
                button(&mut b, "Сегодня", 19, 325, 154);
                button(&mut b, "Календарь Win", 183, 325, 154);
            }
            _ => self.quick.paint(&mut b, f, self.hover, self.speed),
        }
        b
    }
}

#[test]
#[ignore = "uses the default Windows playback endpoint and native fonts"]
fn flyout_render_test() {
    let _ = register(Some(DefWindowProcW));
    let f = Fonts::load().unwrap();
    let mut popup = Flyout::new();
    let bar = Rect::new(0, 720, 1366, 48);
    for kind in 1..=4 {
        popup.toggle(kind);
        if kind == 1 {
            let start = Instant::now();
            while !popup.quick.ready() {
                assert!(start.elapsed() < Duration::from_secs(8));
                popup.quick.tick();
                std::thread::sleep(Duration::from_millis(12));
            }
        }
        if kind == 2 {
            let value = popup
                .recv
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap();
            assert!(value.0 <= 100);
            popup.volume = Some(value);
        }
        if kind == 3 {
            for i in 1..=7 {
                popup.notify(&format!("Тестовое событие {i}"));
            }
            assert_eq!(popup.notices.len(), 6);
            assert!(popup.notices[0].1.ends_with("7"));
        }
        if kind == 4 {
            popup.month = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
            popup.wheel(false);
            assert_eq!(popup.month.month(), 2);
            assert!(popup.month.with_day(29).is_some());
        }
        if kind == 1 || kind == 2 {
            let start = Instant::now();
            while popup.quick.mic.label() == "Микрофон …" {
                assert!(start.elapsed() < Duration::from_secs(5));
                popup.quick.mic.tick();
                std::thread::sleep(Duration::from_millis(12));
            }
        }
        let r = popup.rect(bar);
        assert!(r.bottom() < bar.y && r.right() <= bar.right());
        let img = popup.paint(&f, r);
        assert!(img.data()[3] == 0);
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            img.save_png(std::path::PathBuf::from(dir).join(format!("popup-{kind}.png")))
                .unwrap();
        }
        popup.toggle(kind);
        assert!(!popup.visible());
    }
}
