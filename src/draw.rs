use crate::{
    config::Rect as BoxPx,
    weather::{Forecast, DAYS, MONTHS},
};
use chrono::{Datelike, Duration, NaiveDateTime, Timelike};
use fontdue::Font;
use std::{fs, path::PathBuf};
use tiny_skia::*;

mod pages;
mod primitives;
mod raster;
#[cfg(test)]
mod tests;
pub(crate) use primitives::*;
pub(crate) use raster::{advance, card_background, text};
pub fn local() -> NaiveDateTime {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    chrono::NaiveDate::from_ymd_opt(t.wYear as i32, t.wMonth as u32, t.wDay as u32)
        .unwrap()
        .and_hms_opt(t.wHour as u32, t.wMinute as u32, 0)
        .unwrap()
}
mod clock;
mod feedback;
mod sky;
pub(crate) use feedback::{alpha, bass, user_font};
#[derive(Clone, Copy, Default)]
struct CardOptions {
    clock_12h: bool,
    clock_style: u8,
    short_date: bool,
    relative_days: bool,
    gauge: bool,
    metric_order: u8,
}
impl CardOptions {
    fn relative_day(self, index: usize) -> Option<&'static str> {
        match (self.relative_days, index) {
            (true, 0) => Some("Сегодня"),
            (true, 1) => Some("Завтра"),
            _ => None,
        }
    }
    fn clock_hour(self, now: NaiveDateTime) -> (u32, Option<&'static str>) {
        if self.clock_12h {
            let (pm, hour) = now.hour12();
            (hour, Some(if pm { "PM" } else { "AM" }))
        } else {
            (now.hour(), None)
        }
    }
}
pub struct Fonts {
    options: CardOptions,
    pub(crate) light: std::sync::Arc<Font>,
    pub(crate) semibold: std::sync::Arc<Font>,
}
impl Fonts {
    pub fn load() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
        let get = |name: &str| {
            Font::from_bytes(
                fs::read(dir.join(name))
                    .or_else(|_| fs::read(dir.join("segoeui.ttf")))
                    .ok()?,
                Default::default(),
            )
            .ok()
        };
        std::thread::scope(|s| {
            let light = s.spawn(|| get("segoeuil.ttf"));
            let semibold = get("seguisb.ttf")?;
            Some(Self {
                options: CardOptions::default(),
                light: light.join().ok()??.into(),
                semibold: semibold.into(),
            })
        })
    }
    pub fn card(
        &self,
        i: usize,
        r: BoxPx,
        stats: crate::metrics::Snapshot,
        data: Option<&Forecast>,
        offline: bool,
    ) -> Pixmap {
        let mut b = self.card_base(i, r, stats, data, offline);
        if i == 1 && card_page(1) == 0 {
            self.sample_bars(&mut b, &stats);
        }
        b
    }
    pub(crate) fn card_base(
        &self,
        i: usize,
        r: BoxPx,
        stats: crate::metrics::Snapshot,
        data: Option<&Forecast>,
        offline: bool,
    ) -> Pixmap {
        self.card_frame(i, r, stats, data, offline, None)
    }
    // A settings preview must never show a live calendar, event or alternate page.
    pub(crate) fn card_frame(
        &self,
        i: usize,
        r: BoxPx,
        stats: crate::metrics::Snapshot,
        data: Option<&Forecast>,
        offline: bool,
        preview: Option<NaiveDateTime>,
    ) -> Pixmap {
        if i >= 3 {
            return Pixmap::new(r.w as u32, r.h as u32).unwrap();
        }
        let mut b = card_background(r);
        let s = r.w as f32 / 412.;
        let t = Transform::from_scale(s, r.h as f32 / 154.);
        let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c: Ink| {
            let font = if size > 80. {
                &self.light
            } else {
                &self.semibold
            };
            let spacing = if size > 80. {
                5.
            } else if i == 0 {
                4.
            } else {
                0.
            };
            text(b, font, txt, (x * s, y * s), size * s, spacing * s, c);
        };
        if i == 1 && preview.is_none() {
            let mut pages = CARD_PAGES.get();
            pages[1] = available_monitor_page(&stats, pages[1]);
            CARD_PAGES.set(pages);
        }
        let page = if preview.is_some() { 0 } else { card_page(i) };
        if page > 0 {
            self.extra_card(&mut b, i, page, stats, data, offline);
            return b;
        }
        match i {
            0 => {
                let now = preview.unwrap_or_else(local);
                if self.options.clock_style != 0 {
                    clock::face(self, &mut b, t, now);
                    return b;
                }
                let (hour, suffix) = self.options.clock_hour(now);
                let shift = if suffix.is_some() { 20. } else { 0. };
                label(&mut b, &format!("{hour:02}"), 125. - shift, 59., 94., WHITE);
                label(
                    &mut b,
                    &format!("{:02}", now.minute()),
                    287. - shift,
                    59.,
                    94.,
                    WHITE,
                );
                for y in [47., 74.] {
                    circle(&mut b, 206. - shift, y, 4., PINK, t)
                }
                if let Some(period) = suffix {
                    fill(
                        &mut b,
                        &round(332., 47., 49., 26., 9.),
                        &solid([176, 129, 244, 48]),
                        t,
                    );
                    label(&mut b, period, 356.5, 60., 14., LILAC);
                }
                let date = if self.options.short_date {
                    now.format("%d.%m.%Y").to_string()
                } else {
                    format!(
                        "{}  /  {:02} {}",
                        DAYS[now.weekday().num_days_from_monday() as usize],
                        now.day(),
                        MONTHS[now.month0() as usize].to_uppercase()
                    )
                };
                label(&mut b, &date, 206., 113., 20., PALE);
                fill(
                    &mut b,
                    &round(154., 134., 104., 3., 1.5),
                    &edge(412., 0.),
                    t,
                );
            }
            1 => trends::overview(self, &mut b, &stats),
            _ => {
                if let Some(f) = data {
                    let c = f.condition.to_lowercase();
                    let frame = if preview.is_some() {
                        0
                    } else {
                        WEATHER_FRAME.get()
                    };
                    let phase = frame as f32 * std::f32::consts::TAU / 16.;
                    let shift = phase.sin() * 2.;
                    let clear = c.contains("ясно") || c.contains("малообл");
                    if clear {
                        circle(&mut b, 43., 33., 12., PALE, t);
                        if f.night {
                            circle(&mut b, 48. + shift, 28., 10., [40, 22, 57, 255], t);
                        } else {
                            for i in 0..8 {
                                let a = i as f32 * std::f32::consts::FRAC_PI_4 + phase / 8.;
                                circle(
                                    &mut b,
                                    43. + 16. * a.cos(),
                                    33. + 16. * a.sin(),
                                    1.7,
                                    LILAC,
                                    t,
                                )
                            }
                        }
                    } else {
                        let mut cloud = PathBuilder::new();
                        cloud.move_to(32., 42.);
                        cloud.cubic_to(20., 42., 22., 30., 32., 29.);
                        cloud.cubic_to(36., 15., 49., 18., 53., 29.);
                        cloud.cubic_to(64., 29., 64., 42., 54., 42.);
                        cloud.close();
                        line(
                            &mut b,
                            &cloud.finish().unwrap(),
                            &solid(LILAC),
                            2.4,
                            t.pre_translate(shift, 0.),
                        );
                        if c.contains("дожд") || c.contains("снег") {
                            for (i, x) in [35., 43., 51.].into_iter().enumerate() {
                                let p =
                                    (phase * 0.5 / std::f32::consts::PI + i as f32 / 3.).fract();
                                let y = 45. + 9. * p;
                                let intensity = (std::f32::consts::PI * p).sin();
                                let ink = [ICE[0], ICE[1], ICE[2], (100. + intensity * 155.) as u8];
                                if c.contains("дожд") {
                                    let mut drop = PathBuilder::new();
                                    drop.move_to(x + 1., y - 1.5);
                                    drop.line_to(x - 1., y + 1.5);
                                    line(&mut b, &drop.finish().unwrap(), &solid(ink), 1.6, t);
                                } else {
                                    circle(&mut b, x + shift, y, 1. + intensity, ink, t);
                                }
                            }
                        }
                    }
                    let desc = if offline {
                        format!("кэш {}", f.at.format("%H:%M"))
                    } else if c.contains("проясн") {
                        "Облачно".into()
                    } else {
                        f.condition.clone()
                    };
                    let city = city_name(f);
                    let ink = if offline { PINK } else { PALE };
                    // Keep the icon and current temperature fixed when the title needs a second row.
                    if weather_width(&self.semibold, city, 21. * s) <= 108. * s
                        && weather_width(&self.semibold, &desc, 14. * s) <= 104. * s
                    {
                        label(&mut b, city, 125., 33., 21., WHITE);
                        label(&mut b, &desc, 240., 34., 14., ink);
                    } else {
                        self.weather_label(&mut b, city, (181., 22.), 216., 18., WHITE);
                        self.weather_label(&mut b, &desc, (181., 44.), 216., 13., ink);
                    }
                    self.weather_label(
                        &mut b,
                        &format!("{}C", temp(f.temp)),
                        (345., 32.),
                        93.,
                        29.,
                        PINK,
                    );
                    for (x, y, w, h) in [
                        (25., 59., 362., 1.),
                        (145., 72., 1., 60.),
                        (267., 72., 1., 60.),
                    ] {
                        b.fill_rect(
                            Rect::from_xywh(x, y, w, h).unwrap(),
                            &solid([191, 145, 235, 68]),
                            t,
                            None,
                        );
                    }
                    for (j, d) in f.days.iter().enumerate() {
                        let a = f.at + Duration::days(j as i64);
                        let x = 84. + 122. * j as f32;
                        label(
                            &mut b,
                            &self.options.relative_day(j).map_or_else(
                                || {
                                    format!(
                                        "{} {}",
                                        DAYS[a.weekday().num_days_from_monday() as usize],
                                        a.format("%d.%m")
                                    )
                                },
                                str::to_owned,
                            ),
                            x,
                            78.,
                            15.,
                            LILAC,
                        );
                        self.weather_label(
                            &mut b,
                            &format!("{} / {}", temp(d.low), temp(d.high)),
                            (x, 103.),
                            113.,
                            19.,
                            WHITE,
                        );
                        self.weather_label(
                            &mut b,
                            d.wet(),
                            (x, 129.),
                            113.,
                            14.,
                            if d.wet() == "Сухо" { PALE } else { ICE },
                        );
                    }
                } else {
                    self.weather_notice(&mut b, offline);
                }
            }
        }
        b
    }
}
fn city_name(data: &Forecast) -> &str {
    let city = data.city.trim();
    if city.is_empty() {
        "Яндекс Погода"
    } else {
        city
    }
}
fn weather_width(font: &Font, value: &str, px: f32) -> f32 {
    value.chars().map(|ch| advance(font, ch, px)).sum()
}
impl Fonts {
    fn weather_label(
        &self,
        b: &mut Pixmap,
        txt: &str,
        center: (f32, f32),
        width: f32,
        size: f32,
        ink: Ink,
    ) {
        let s = b.width() as f32 / 412.;
        let font = &self.semibold;
        let limit = width * s;
        let mut px = size * s;
        let measured = weather_width(font, txt, px);
        let point = (center.0 * s, center.1 * s);
        if measured > limit {
            px = (px * (limit - 1.) / measured).max(12. * s);
            if weather_width(font, txt, px) > limit {
                let mut room = limit - advance(font, '…', px);
                for (offset, ch) in txt.char_indices() {
                    room -= advance(font, ch, px);
                    if room < 0. {
                        text(
                            b,
                            font,
                            &format!("{}…", txt[..offset].trim_end()),
                            point,
                            px,
                            0.,
                            ink,
                        );
                        return;
                    }
                }
            }
        }
        text(b, font, txt, point, px, 0., ink);
    }
    fn weather_notice(&self, b: &mut Pixmap, offline: bool) {
        self.weather_label(b, "Яндекс Погода", (206., 39.), 350., 22., WHITE);
        self.weather_label(
            b,
            if offline {
                "Прогноз временно недоступен"
            } else {
                "Обновление прогноза…"
            },
            (206., 77.),
            350.,
            16.,
            PALE,
        );
        self.weather_label(
            b,
            "Выбрать город  ·  ПКМ по виджету",
            (206., 114.),
            350.,
            15.,
            LILAC,
        );
    }
}
fn temp(n: i32) -> String {
    if n == 0 {
        "0°".to_string()
    } else {
        format!("{n:+}°").replace('-', "−")
    }
}

pub(crate) fn meters(
    b: &mut Pixmap,
    values: [f32; 3],
    cfg: &crate::config::Settings,
    vram: Option<crate::metrics::Memory>,
) {
    crate::palette::with_card(cfg, 1, false, || {
        if card_page(1) == 4 {
            trends::thermal_head(b);
            return;
        }
        if card_page(1) != 0 {
            return;
        }
        let [a, c, d] = values;
        trends::bars(
            b,
            [
                a,
                c,
                d,
                crate::metrics::memory_usage(vram).unwrap_or_default() as f32,
            ],
            cfg.metric_order,
            cfg.gauge,
        )
    })
}
impl Fonts {
    pub(crate) fn sample_bars(&self, b: &mut Pixmap, s: &crate::metrics::Snapshot) {
        trends::bars(
            b,
            s.loads().map(|n| n.unwrap_or_default() as f32),
            self.options.metric_order,
            self.options.gauge,
        )
    }
}

thread_local! {
    static CARD_PAGES: std::cell::Cell<[usize;3]>=const{std::cell::Cell::new([0;3])};
}
fn card_page(i: usize) -> usize {
    CARD_PAGES.get().get(i).copied().unwrap_or_default()
}
pub(crate) mod events;
mod trends;
pub(crate) fn clock_click(x: i32, y: i32) {
    if card_page(0) == 1 && events::month_click(x, y) {
        return;
    }
    if card_page(0) == 2 && (208..=390).contains(&x) && (107..=142).contains(&y) {
        events::toggle_timer();
    } else {
        cycle_card(0);
    }
}
fn available_monitor_page(s: &crate::metrics::Snapshot, mut page: usize) -> usize {
    // Page IDs stay stable even when a provider disappears between two updates.
    loop {
        let visible = match page {
            1 => {
                s.loads().iter().any(Option::is_some)
                    || s.history.iter().flatten().any(Option::is_some)
            }
            2 => {
                s.power.iter().any(Option::is_some)
                    || s.board.is_some()
                    || s.dimms.iter().chain(&s.drives).any(Option::is_some)
                    || s.fans.iter().any(Option::is_some)
            }
            3 => s.volumes.iter().any(Option::is_some) || s.network.is_some(),
            4 => {
                s.thermal.0.iter().flatten().any(|v| *v != 0)
                    || [s.cpu_c, s.gpu_c, s.ram_c].iter().any(Option::is_some)
            }
            _ => true,
        };
        if visible {
            return page;
        }
        page = (page + 1) % 5;
    }
}
#[test]
fn monitor_skips_absent_sources() {
    let mut s = crate::metrics::Snapshot::default();
    assert_eq!(available_monitor_page(&s, 1), 0);
    s.usage[0] = Some(0);
    assert_eq!(available_monitor_page(&s, 1), 1);
    s.volumes[0] = Some(('C', 0, 50));
    assert_eq!(available_monitor_page(&s, 2), 3);
    s.power[1] = Some(75);
    assert_eq!(available_monitor_page(&s, 2), 2);
    s.thermal.0[1][1] = 100;
    assert_eq!(available_monitor_page(&s, 4), 4);
}
pub(crate) fn cycle_card(i: usize) {
    let mut pages = CARD_PAGES.get();
    if let Some(page) = pages.get_mut(i) {
        *page = (*page + 1) % [3, 5, 2][i];
        CARD_PAGES.set(pages)
    }
}
thread_local! {
    static WEATHER_FRAME:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};
    static WEATHER_NEXT:std::cell::Cell<Option<std::time::Instant>>=const{std::cell::Cell::new(None)};
}

pub(crate) fn weather_animate(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    if !matches!(card_page(2), 0 | 5 | 7) {
        return false;
    }
    let now = std::time::Instant::now();
    if WEATHER_NEXT.get().is_some_and(|at| now < at) {
        return false;
    }
    WEATHER_NEXT.set(Some(now + std::time::Duration::from_millis(240)));
    let pos = crate::layer::cursor();
    let inside = crate::layer::bounds(hwnd)
        .is_some_and(|r| pos.x >= r.x && pos.x < r.right() && pos.y >= r.y && pos.y < r.bottom());
    if !inside
        || unsafe { windows_sys::Win32::UI::WindowsAndMessaging::WindowFromPoint(pos) } != hwnd
        || !crate::motion::animations_enabled()
    {
        return false;
    }
    WEATHER_FRAME.set((WEATHER_FRAME.get() + 1) % 16);
    true
}

thread_local! {static HOUR_START:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
fn hour_start(hours: &[(u8, i32, Option<u8>)]) -> usize {
    let first = HOUR_START.get();
    if first < hours.len() {
        first
    } else {
        0
    }
}
pub(crate) fn weather_click(x: i32, y: i32, forecast: Option<&Forecast>) {
    let Some(f) = forecast else { return };
    let mut pages = CARD_PAGES.get();
    if pages[2] == 0 {
        HOUR_START.set(0);
    }
    pages[2] = if pages[2] == 1 && x >= 232 && y < 60 {
        7
    } else if pages[2] == 7 {
        1
    } else if pages[2] == 1 && y >= 60 && f.details.hours.len() > 6 {
        let next = hour_start(&f.details.hours) + 6;
        HOUR_START.set(if next >= f.details.hours.len() {
            0
        } else {
            next
        });
        1
    } else if pages[2] == 1 {
        6
    } else if pages[2] == 6 {
        5
    } else if pages[2] != 0 {
        0
    } else if (60..144).contains(&y) && (22..390).contains(&x) {
        let n = if x < 145 {
            0
        } else if x < 267 {
            1
        } else {
            2
        };
        if f.details.periods[n].len() == 4 {
            2 + n
        } else {
            1
        }
    } else {
        1
    };
    CARD_PAGES.set(pages)
}

pub(super) fn card_overlay(b: &Pixmap) -> Transform {
    let z = if crate::palette::isolated() {
        1.
    } else {
        crate::palette::zoom()
    };
    let (w, h) = (b.width() as f32, b.height() as f32);
    Transform::from_scale(z * w / 412., z * h / 154.)
        .post_translate(w * (1. - z) * 0.5, h * (1. - z) * 0.5)
}
