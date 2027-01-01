//! Transient input indicators. No global input hooks.
use crate::{
    config::{PanelMode, Rect, Settings},
    draw::{self, Fonts},
    layer::{self, Layer},
};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Default)]
pub struct Indicators {
    previous: Option<(bool, u32)>,
    badge: Option<Layer>,
    at: Option<(Instant, Rect)>,
    alpha: u8,
}
fn card(w: i32, h: i32) -> Pixmap {
    let mut b = Pixmap::new(w as _, h as _).unwrap();
    let (w, h) = (w as f32, h as f32);
    let r = draw::round(1., 1., w - 2., h - 2., 18.);
    draw::fill(
        &mut b,
        &r,
        &draw::gradient(0., 0., w, h, &[[43, 26, 63, 254], [16, 12, 30, 255]]),
        Transform::identity(),
    );
    draw::line(&mut b, &r, &draw::edge(w, h), 1.4, Transform::identity());
    b
}
fn inside(r: Rect, p: POINT) -> bool {
    p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < r.bottom()
}
fn language_position(
    c: &Settings,
    full: Rect,
    caret: impl FnOnce() -> Option<Rect>,
) -> Option<Rect> {
    // Some applications do not expose a system caret. Only fall back to the
    // full badge if its own setting is enabled.
    c.caret_osd
        .then(caret)
        .flatten()
        .or_else(|| c.language_osd.then_some(full))
}
#[test]
fn caret_only_never_opens_the_disabled_language_banner() {
    let full = Rect::new(0, 0, 252, 52);
    let small = Rect::new(50, 50, 60, 34);
    let mut c = Settings::new(Rect::new(0, 0, 1920, 1080));
    c.language_osd = false;
    c.caret_osd = false;
    assert_eq!(
        language_position(&c, full, || panic!("caret disabled")),
        None
    );
    c.caret_osd = true;
    assert_eq!(language_position(&c, full, || None), None);
    assert_eq!(language_position(&c, full, || Some(small)), Some(small));
    c.language_osd = true;
    assert_eq!(language_position(&c, full, || None), Some(full));
}
impl Indicators {
    pub fn tick(&mut self, c: &Settings, f: &Fonts, paused: bool) {
        if paused || c.panel_mode != PanelMode::Custom {
            self.previous = None;
            self.at = None;
            if let Some(l) = &mut self.badge {
                l.hide();
            }
            return;
        }
        if c.caps_osd || c.language_osd || c.caret_osd {
            self.input(c, f);
        } else {
            self.previous = None;
        }
    }
    fn input(&mut self, c: &Settings, f: &Fonts) {
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_null() {
            return;
        }
        let thread = unsafe { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
        let locale = unsafe { GetKeyboardLayout(thread) } as usize as u32 & 0xffff;
        let caps = unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0;
        let Some((old, lang)) = self.previous.replace((caps, locale)) else {
            return;
        };
        let caps_changed = caps != old && c.caps_osd;
        let (key, title) = if caps_changed {
            (
                "Aa".to_owned(),
                if caps {
                    "Caps Lock включён"
                } else {
                    "Caps Lock выключен"
                },
            )
        } else if lang != locale && (c.language_osd || c.caret_osd) {
            let mut buf = [0; 85];
            let n = unsafe {
                windows_sys::Win32::Globalization::LCIDToLocaleName(locale, buf.as_mut_ptr(), 85, 0)
            };
            if n < 3 {
                return;
            }
            (
                String::from_utf16_lossy(&buf[..2]).to_uppercase(),
                "Язык ввода",
            )
        } else {
            return;
        };
        let a = layer::work_for(layer::bounds(fg).unwrap_or_default());
        let full = Rect::new(a.x + (a.w - 252) / 2, a.y + 110, 252, 52).fit(a);
        let r = if caps_changed {
            full
        } else if let Some(at) = language_position(c, full, || caret_rect(thread, a)) {
            at
        } else {
            return;
        };
        let mut b = card(r.w, r.h);
        if r == full {
            draw::fill(
                &mut b,
                &draw::round(12., 9., 48., 34., 10.),
                &draw::solid([123, 91, 177, 106]),
                Transform::identity(),
            );
            draw::text(&mut b, &f.semibold, &key, (36., 25.), 16., 0., draw::LILAC);
            draw::text(
                &mut b,
                &f.semibold,
                title,
                (149., 25.),
                15.,
                0.,
                draw::WHITE,
            );
        } else {
            draw::text(&mut b, &f.semibold, &key, (30., 16.), 15., 0., draw::LILAC);
        }
        let l = self
            .badge
            .get_or_insert_with(|| Layer::new("Neon · Ввод", false));
        self.alpha = if c.animations { 2 } else { 255 };
        if l.upload(r, &b, self.alpha) {
            l.place(r, HWND_TOPMOST);
            self.at = Some((Instant::now(), r));
        }
    }
    pub fn animate(&mut self) -> bool {
        if let (Some((t, r)), Some(l)) = (self.at, &mut self.badge) {
            let x = t.elapsed().as_secs_f32();
            if x >= 1.15 {
                l.hide();
                self.at = None;
            } else {
                let u = if crate::motion::animations_enabled() {
                    (x.min(1.15 - x) / 0.14).clamp(0., 1.)
                } else {
                    1.
                };
                let alpha = (255. * u) as u8;
                if alpha != self.alpha {
                    self.alpha = alpha;
                    l.present(
                        Rect {
                            y: r.y + ((1. - u) * 6.) as i32,
                            ..r
                        },
                        alpha,
                    );
                }
                return u < 1.;
            }
        }
        false
    }
}

fn caret_rect(thread: u32, work: Rect) -> Option<Rect> {
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        if GetGUIThreadInfo(thread, &mut info) == 0 || info.hwndCaret.is_null() {
            return None;
        }
        let mut p = POINT {
            x: info.rcCaret.right,
            y: info.rcCaret.bottom,
        };
        if windows_sys::Win32::Graphics::Gdi::ClientToScreen(info.hwndCaret, &mut p) == 0
            || !inside(work, p)
        {
            return None;
        }
        Some(
            Rect::new(
                p.x + 9,
                if p.y + 40 <= work.bottom() {
                    p.y + 5
                } else {
                    p.y - 43 - (info.rcCaret.bottom - info.rcCaret.top).clamp(0, 200)
                },
                60,
                34,
            )
            .fit(work),
        )
    }
}
// Probe only after a device notification. Keep counts, never device identifiers.
fn usb_count() -> Option<usize> {
    use windows_sys::Win32::Devices::{
        DeviceAndDriverInstallation::*, Usb::GUID_DEVINTERFACE_USB_DEVICE,
    };
    let guid = GUID_DEVINTERFACE_USB_DEVICE;
    let mut n = 0;
    unsafe {
        if CM_Get_Device_Interface_List_SizeW(
            &mut n,
            &guid,
            std::ptr::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
            || !(1..=1048576).contains(&n)
        {
            return None;
        }
        let mut ids = vec![0u16; n as usize];
        if CM_Get_Device_Interface_ListW(
            &guid,
            std::ptr::null(),
            ids.as_mut_ptr(),
            n,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return None;
        }
        Some(ids.split(|&v| v == 0).filter(|v| !v.is_empty()).count())
    }
}
#[derive(Default)]
pub(crate) struct Usb {
    count: Option<usize>,
    due: Option<Instant>,
    rx: Option<std::sync::mpsc::Receiver<Option<usize>>>,
}
impl Usb {
    pub fn changed(&mut self) {
        self.due = Some(Instant::now() + Duration::from_millis(380))
    }
    pub fn poll(&mut self, enabled: bool) -> Option<&'static str> {
        if !enabled {
            *self = Self::default();
            return None;
        }
        if let Some(rx) = &self.rx {
            let result = match rx.try_recv() {
                Ok(n) => n,
                Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                _ => None,
            };
            self.rx = None;
            if let Some(v) = result {
                if let Some(old) = self.count.replace(v) {
                    return match old.cmp(&v) {
                        std::cmp::Ordering::Less => Some("USB · Устройство подключено"),
                        std::cmp::Ordering::Greater => Some("USB · Устройство отключено"),
                        _ => None,
                    };
                }
            } else {
                self.due = Some(Instant::now() + Duration::from_secs(30));
            }
        } else if self
            .due
            .map_or(self.count.is_none(), |t| t <= Instant::now())
        {
            let (tx, rx) = std::sync::mpsc::channel();
            self.due = None;
            if std::thread::Builder::new()
                .name("neon-usb".to_string())
                .spawn(move || {
                    let _ = tx.send(usb_count());
                })
                .is_ok()
            {
                self.rx = Some(rx)
            } else {
                self.changed()
            }
        }
        None
    }
}
#[test]
fn usb_changes_are_coalesced() {
    let mut u = Usb::default();
    for (v, want) in [(0, false), (1, true), (1, false), (0, true)] {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Some(v)).unwrap();
        u.rx = Some(rx);
        assert_eq!(u.poll(true).is_some(), want);
    }
    u.changed();
    assert!(u.poll(false).is_none() && u.count.is_none() && u.due.is_none());
}
