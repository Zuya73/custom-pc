//! Read-only snapshots for the system flyout. Windows handles pairing, default
//! device selection, notification permissions, and input method management.
use super::*;
use windows::Win32::System::WinRT::*;
use windows_sys::Win32::{
    Devices::Bluetooth::*,
    Globalization::{GetLocaleInfoW, LOCALE_SLOCALIZEDDISPLAYNAME},
};

pub const LANGUAGE: usize = 6;
pub const OUTPUT: usize = 7;
pub const BLUETOOTH: usize = 8;
pub const NOTICES: usize = 9;
const PAGE: usize = 5;
const ROW: i32 = 55;

#[derive(Clone)]
pub enum Task {
    None,
    Back(usize),
    Output(String, String),
    Layout(isize),
    Url(&'static str),
    Shortcut(&'static [u16]),
}
struct Item {
    title: String,
    detail: String,
    volume: Option<(u8, bool)>,
    selected: bool,
    task: Task,
}
type Items = Result<Vec<Item>, &'static str>;

fn layouts() -> Items {
    unsafe {
        let mut handles = vec![null_mut(); GetKeyboardLayoutList(0, null_mut()).max(0) as usize];
        if handles.is_empty() {
            return Err("Нет установленных раскладок");
        }
        let n = GetKeyboardLayoutList(handles.len() as i32, handles.as_mut_ptr());
        let target = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let current = GetKeyboardLayout(target);
        let mut rows = Vec::new();
        for layout in handles.into_iter().take(n.max(0) as usize) {
            let code = layout as usize as u32;
            let mut name = [0u16; 128];
            let m = GetLocaleInfoW(
                code & 0xffff,
                LOCALE_SLOCALIZEDDISPLAYNAME,
                name.as_mut_ptr(),
                name.len() as i32,
            );
            let title = if m > 1 {
                String::from_utf16_lossy(&name[..m as usize - 1])
            } else {
                format!("Раскладка {code:08X}")
            };
            rows.push(Item {
                volume: None,
                title,
                detail: if current == layout {
                    "Текущая".into()
                } else {
                    "Выбрать".into()
                },
                selected: layout == current,
                task: Task::Layout(layout as isize),
            });
        }
        // Some layouts share the same locale even when their HKLs differ.
        for i in 0..rows.len() {
            let name = rows[i].title.clone();
            if rows.iter().filter(|r| r.title == name).count() > 1 {
                for r in rows.iter_mut().filter(|r| r.title == name) {
                    if let Task::Layout(handle) = r.task {
                        r.title.push_str(&format!("  ·  {:08X}", handle as u32));
                    }
                }
            }
        }
        Ok(rows)
    }
}
pub fn request_layout(layout: isize) -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() {
            return false;
        }
        let thread = GetWindowThreadProcessId(foreground, null_mut());
        let mut gui: GUITHREADINFO = std::mem::zeroed();
        gui.cbSize = std::mem::size_of_val(&gui) as u32;
        let target =
            if thread != 0 && GetGUIThreadInfo(thread, &mut gui) != 0 && !gui.hwndFocus.is_null() {
                gui.hwndFocus
            } else {
                foreground
            };
        PostMessageW(target, WM_INPUTLANGCHANGEREQUEST, 0, layout) != 0
    }
}

use crate::osd::{device_id, device_name};
fn outputs() -> windows::core::Result<Vec<Item>> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let current = devices
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()
            .as_ref()
            .and_then(device_id);
        let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut rows = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(device) = list.Item(i) else { continue };
            let Some(id) = device_id(&device) else {
                continue;
            };
            let title = device_name(&device).unwrap_or_else(|| format!("Устройство {}", i + 1));
            let selected = current.as_ref() == Some(&id);
            let volume = device
                .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                .ok()
                .and_then(|v| {
                    let level = (v.GetMasterVolumeLevelScalar().ok()? * 100.).round() as u8;
                    Some((level.min(100), v.GetMute().ok()?.as_bool()))
                });
            let level = volume.map(|(level, mute)| {
                let suffix = if mute { " · без звука" } else { "" };
                format!("{level}%{suffix}")
            });
            let task = if level.is_some() {
                Task::Output(id, title.clone())
            } else {
                Task::Url("ms-settings:sound")
            };
            let detail = match (selected, level) {
                (true, Some(level)) => format!("По умолчанию  ·  {level}"),
                (false, Some(level)) => format!("Громкость  ·  {level}"),
                (_, None) => "Открыть настройки звука".into(),
            };
            rows.push(Item {
                volume,
                title,
                detail,
                selected,
                task,
            });
        }
        rows.sort_by_key(|r| !r.selected);
        Ok(rows)
    }
}

// The classic Bluetooth API omits LE peripherals. Read the local Windows
// Bluetooth LE device inventory, with battery only where a driver publishes it.
fn low_energy_devices() -> Vec<Item> {
    use windows_sys::Win32::Devices::{DeviceAndDriverInstallation::*, Properties::*};
    const BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: windows_sys::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    let mut rows = Vec::new();
    unsafe {
        let list = SetupDiGetClassDevsW(
            null(),
            w!("BTHLE"),
            null_mut(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        );
        if list == -1 {
            return rows;
        }
        let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        for i in 0..4096 {
            if SetupDiEnumDeviceInfo(list, i, &mut info) == 0 {
                break;
            }
            let mut ty = 0;
            let mut name = [0u16; 256];
            if SetupDiGetDevicePropertyW(
                list,
                &info,
                &DEVPKEY_Device_FriendlyName,
                &mut ty,
                name.as_mut_ptr().cast(),
                512,
                null_mut(),
                0,
            ) == 0
                || ty != DEVPROP_TYPE_STRING
            {
                continue;
            }
            let title = String::from_utf16_lossy(
                &name[..name.iter().position(|v| *v == 0).unwrap_or(name.len())],
            );
            if title.trim().is_empty() {
                continue;
            }
            let mut level = 0u8;
            let detail = if SetupDiGetDevicePropertyW(
                list,
                &info,
                &BATTERY,
                &mut ty,
                &mut level,
                1,
                null_mut(),
                0,
            ) != 0
                && ty == DEVPROP_TYPE_BYTE
                && level <= 100
            {
                format!("Bluetooth LE  ·  Заряд {level}%")
            } else {
                "Bluetooth LE".to_owned()
            };
            rows.push(Item {
                volume: None,
                title,
                detail,
                selected: false,
                task: Task::Url("ms-settings:bluetooth"),
            });
        }
        SetupDiDestroyDeviceInfoList(list);
    }
    rows
}
fn bluetooth() -> Items {
    // Enumerate only remembered and connected classic devices. No active inquiry.
    unsafe {
        let mut query: BLUETOOTH_DEVICE_SEARCH_PARAMS = std::mem::zeroed();
        query.dwSize = std::mem::size_of_val(&query) as u32;
        query.fReturnAuthenticated = 1;
        query.fReturnRemembered = 1;
        query.fReturnConnected = 1;
        let mut item: BLUETOOTH_DEVICE_INFO = std::mem::zeroed();
        item.dwSize = std::mem::size_of_val(&item) as u32;
        let handle = BluetoothFindFirstDevice(&query, &mut item);
        let mut rows = low_energy_devices();
        if handle.is_null() {
            return Ok(rows);
        }
        loop {
            let len = item
                .szName
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(item.szName.len());
            let name = if len == 0 {
                "Bluetooth".to_string()
            } else {
                String::from_utf16_lossy(&item.szName[..len])
            };
            let selected = item.fConnected != 0;
            rows.push(Item {
                volume: None,
                title: name,
                detail: if selected {
                    "Подключено".into()
                } else {
                    "Сопряжено".into()
                },
                selected,
                task: Task::Url("ms-settings:bluetooth"),
            });
            if BluetoothFindNextDevice(handle, &mut item) == 0 {
                break;
            }
        }
        BluetoothFindDeviceClose(handle);
        rows.sort_by_key(|r| !r.selected);
        Ok(rows)
    }
}

fn notifications() -> Items {
    let counts = crate::dock_apps::notification_counts(true)?;
    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    Ok(ranked
        .into_iter()
        .map(|(title, n)| Item {
            volume: None,
            title,
            detail: format!("Уведомлений  ·  {n}"),
            selected: true,
            task: Task::Shortcut(&[VK_LWIN, VK_N]),
        })
        .collect())
}

fn snapshot(kind: usize) -> Items {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).map_err(|_| "Служба Windows недоступна")?;
        let rows = match kind {
            LANGUAGE => layouts(),
            OUTPUT => outputs().map_err(|_| "Устройства недоступны"),
            BLUETOOTH => bluetooth(),
            NOTICES => notifications(),
            _ => Err("Недоступно"),
        };
        RoUninitialize();
        rows
    }
}

pub struct Panel {
    kind: usize,
    rows: Vec<Item>,
    page: usize,
    pending: Option<Receiver<Items>>,
    refreshed: Instant,
    status: &'static str,
}

impl Panel {
    pub fn new(kind: usize) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(snapshot(kind));
        });
        Self {
            kind,
            rows: Vec::new(),
            page: 0,
            pending: Some(rx),
            refreshed: Instant::now(),
            status: "Загрузка…",
        }
    }
    pub fn tick(&mut self) -> bool {
        let Some(pending) = &self.pending else {
            let refresh = match self.kind {
                NOTICES => 4,
                OUTPUT => 2,
                _ => return false,
            };
            if self.refreshed.elapsed().as_secs() >= refresh {
                let kind = self.kind;
                let (tx, rx) = channel();
                self.pending = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(snapshot(kind));
                });
            }
            return false;
        };
        match pending.try_recv() {
            Ok(Ok(rows)) => {
                self.rows = rows;
                self.status = if self.kind == NOTICES {
                    "Новых уведомлений нет"
                } else if self.kind == BLUETOOTH {
                    "Нет сохранённых устройств"
                } else {
                    "Нет доступных устройств"
                };
            }
            Ok(Err(message)) => {
                self.rows.clear();
                self.status = message;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.status = "Данные недоступны",
            _ => return false,
        }
        self.refreshed = Instant::now();
        self.page = self.page.min(self.pages() - 1);
        self.pending = None;
        true
    }
    fn pages(&self) -> usize {
        self.rows.len().div_ceil(PAGE).max(1)
    }
    pub fn scroll(&mut self, up: bool) {
        self.page = if up {
            self.page.saturating_sub(1)
        } else {
            (self.page + 1).min(self.pages() - 1)
        };
    }
    pub fn height(&self) -> i32 {
        132 + ROW * self.rows.len().clamp(1, PAGE) as i32
    }
    fn actions(&self) -> [(&'static str, Task); 2] {
        match self.kind {
            LANGUAGE => [
                ("Языки", Task::Url("ms-settings:regionlanguage")),
                ("Панель Windows", Task::Shortcut(&[VK_LWIN, VK_SPACE])),
            ],
            OUTPUT => [
                ("Назад", Task::Back(2)),
                (
                    "Сменить выход",
                    Task::Shortcut(&[VK_LWIN, VK_CONTROL, VK_V]),
                ),
            ],
            BLUETOOTH => [
                ("Назад", Task::Back(1)),
                ("Настройки Bluetooth", Task::Url("ms-settings:bluetooth")),
            ],
            _ => [
                ("Назад", Task::Back(3)),
                ("Открыть в Windows", Task::Shortcut(&[VK_LWIN, VK_N])),
            ],
        }
    }
    pub fn click(&mut self, x: i32, y: i32) -> Task {
        if (16..=52).contains(&y) {
            if (16..=58).contains(&x) {
                self.scroll(true);
            }
            if (298..=340).contains(&x) {
                self.scroll(false);
            }
        }
        if (self.height() - 55..=self.height() - 19).contains(&y) {
            if (18..=131).contains(&x) {
                return self.actions()[0].1.clone();
            }
            if (139..=338).contains(&x) {
                return self.actions()[1].1.clone();
            }
        }
        if (16..340).contains(&x) && y >= 70 && (y - 70) < PAGE as i32 * ROW && (y - 70) % ROW < 49
        {
            if let Some(item) = self.rows.get(self.page * PAGE + ((y - 70) / ROW) as usize) {
                return item.task.clone();
            }
        }
        Task::None
    }
    pub fn paint(&self, b: &mut Pixmap, f: &Fonts, hover: Option<(i32, i32)>) {
        let (title, details) = match self.kind {
            LANGUAGE => ("Язык ввода", "Для активного окна"),
            OUTPUT => ("Вывод звука", "Устройство · настройка громкости"),
            BLUETOOTH => ("Bluetooth", "Сопряжённые устройства"),
            _ => ("Уведомления", "По приложениям"),
        };
        let pages = self.pages();
        let info = if pages > 1 {
            format!("{details}   ·   {} / {pages}", self.page + 1)
        } else {
            details.into()
        };
        text(b, &f.semibold, title, (178., 25.), 18., 0., WHITE);
        text(b, &f.semibold, &info, (178., 48.), 13., 0., LILAC);
        let hot = |x: i32, y: i32, w: i32, h: i32| {
            hover.is_some_and(|(a, c)| a >= x && a < x + w && c >= y && c < y + h)
        };
        let button = |b: &mut Pixmap, label: &str, x: i32, y: i32, w: i32| {
            fill(
                b,
                &round(x as f32, y as f32, w as f32, 36., 10.),
                &solid([171, 131, 229, if hot(x, y, w, 36) { 105 } else { 44 }]),
                T,
            );
            text(
                b,
                &f.semibold,
                label,
                ((x + w / 2) as f32, (y + 18) as f32),
                14.,
                0.,
                PALE,
            );
        };
        if pages > 1 {
            button(b, "‹", 16, 16, 42);
            button(b, "›", 298, 16, 42);
        }
        for (i, item) in self
            .rows
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let y = 70 + i as i32 * ROW;
            let active = hot(16, y, 324, 49);
            let color = if item.selected {
                [177, 76, 167, if active { 110 } else { 65 }]
            } else {
                [129, 102, 181, if active { 110 } else { 43 }]
            };
            fill(b, &round(16., y as f32, 324., 49., 11.), &solid(color), T);
            circle(
                b,
                32.,
                (y + 24) as f32,
                3.,
                if item.selected { PINK } else { ICE },
                T,
            );
            crate::launcher::label(b, f, &item.title, (46, y + 15, 280), 15., WHITE);
            let label_width = if let Some((v, mute)) = item.volume {
                let track_y = (y + 32) as f32;
                fill(
                    b,
                    &round(248., track_y, 76., 4., 2.),
                    &solid([183, 151, 232, 63]),
                    T,
                );
                if v > 0 {
                    fill(
                        b,
                        &round(248., track_y, (v as f32 * 0.76).max(4.), 4., 2.),
                        &solid(if mute {
                            PALE
                        } else if item.selected {
                            PINK
                        } else {
                            ICE
                        }),
                        T,
                    );
                }
                196
            } else {
                280
            };
            crate::launcher::label(b, f, &item.detail, (46, y + 34, label_width), 13., PALE);
        }
        if self.rows.is_empty() {
            text(b, &f.semibold, self.status, (178., 94.), 14., 0., PALE);
        }
        let actions = self.actions();
        button(b, actions[0].0, 18, self.height() - 55, 113);
        button(b, actions[1].0, 139, self.height() - 55, 199);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_navigation() {
        let mut p = Panel {
            kind: LANGUAGE,
            rows: (0..7)
                .map(|i| Item {
                    volume: None,
                    title: i.to_string(),
                    detail: String::new(),
                    selected: false,
                    task: Task::Layout(i),
                })
                .collect(),
            page: 0,
            pending: None,
            refreshed: Instant::now(),
            status: "",
        };
        assert_eq!(p.height(), 407);
        assert!(matches!(p.click(44, 78), Task::Layout(0)));
        assert!(matches!(p.click(44, 121), Task::None));
        let _ = p.click(309, 33);
        assert!(matches!(p.click(44, 78), Task::Layout(5)));
        assert!(matches!(p.click(44, 194), Task::None));
        assert!(matches!(p.click(56, p.height() - 27), Task::Url(_)));
        p.scroll(true);
        assert_eq!(p.page, 0);
    }
    #[test]
    #[ignore = "read-only Windows system flyout snapshots and fonts"]
    fn system_flyouts_read_only() {
        let _ = register(Some(DefWindowProcW));
        let f = Fonts::load().unwrap();
        let mut popup = Flyout::new();
        let bar = Rect::new(0, 720, 1366, 48);
        for kind in LANGUAGE..=NOTICES {
            popup.toggle(kind);
            let panel = popup.panel.as_mut().unwrap();
            let start = Instant::now();
            while !panel.tick() && start.elapsed() < Duration::from_secs(8) {
                std::thread::sleep(Duration::from_millis(25));
            }
            assert!(panel.pending.is_none());
            println!(
                "panel {kind} entries {} state {}",
                panel.rows.len(),
                if panel.rows.is_empty() {
                    panel.status
                } else {
                    "ready"
                }
            );
            if kind == LANGUAGE {
                assert!(!panel.rows.is_empty());
            }
            if kind == OUTPUT {
                for row in &panel.rows {
                    if let Task::Output(id, _) = &row.task {
                        let (tx, rx) = volume_worker(Some(id.clone()));
                        tx.send(Action::Read).unwrap();
                        let level = rx.recv_timeout(Duration::from_secs(3)).unwrap();
                        assert!(level.is_none_or(|(level, _)| level <= 100));
                    }
                }
            }
            let r = popup.rect(bar);
            let img = popup.paint(&f, r);
            assert_eq!(img.height(), r.h as u32);
            if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
                img.save_png(std::path::PathBuf::from(dir).join(format!("popup-{kind}.png")))
                    .unwrap();
            }
            popup.hide();
        }
    }
}
