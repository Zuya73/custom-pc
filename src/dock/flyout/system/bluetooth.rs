//! Saved endpoints only. No inquiry, GATT connections or pairing changes.
//! Windows owns pairing and controls devices without an audio endpoint.
pub(super) mod audio;
use super::*;
use windows::{
    core::{Interface, GUID, HSTRING},
    Devices::{
        Bluetooth::{BluetoothDevice, BluetoothLEDevice},
        Enumeration::{DeviceInformation, DeviceInformationKind},
    },
    Foundation::{Collections::IIterable, IPropertyValue},
};
use windows_sys::Win32::Devices::{Bluetooth::*, DeviceAndDriverInstallation::*, Properties::*};
const SETTINGS: &str = "ms-settings:bluetooth";
const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const CONTAINER: &str = "System.Devices.Aep.ContainerId";
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: windows_sys::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};

#[derive(Default)]
struct Saved {
    title: String,
    container: Option<u128>,
    connected: Option<bool>,
    battery: Option<u8>,
}
fn valid_container(id: u128) -> bool {
    !matches!(id, 0 | u128::MAX) && id != u64::MAX as u128
}
fn add(rows: &mut Vec<Saved>, new: Saved) {
    if let Some(old) = rows
        .iter_mut()
        .find(|r| new.container.is_some() && new.container == r.container)
    {
        // Dual-mode headsets may advertise an audio and a LE endpoint.
        old.connected = match (old.connected, new.connected) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        };
        if old.title.is_empty() {
            old.title = new.title
        }
        old.battery = old.battery.or(new.battery);
    } else {
        rows.push(new)
    }
}
fn endpoints(selector: &HSTRING) -> windows::core::Result<Vec<Saved>> {
    let properties =
        IIterable::<HSTRING>::try_from(vec![HSTRING::from(CONNECTED), HSTRING::from(CONTAINER)])?;
    let request = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        selector,
        &properties,
        DeviceInformationKind::AssociationEndpoint,
    )?;
    let start = Instant::now();
    while request.Status()? == windows::Foundation::AsyncStatus::Started {
        if start.elapsed().as_secs() >= 3 {
            let _ = request.Cancel();
            return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                0x800705B4u32 as i32,
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let devices = request.GetResults()?;
    let mut list = Vec::new();
    for i in 0..devices.Size()?.min(1024) {
        let Ok(device) = devices.GetAt(i) else {
            continue;
        };
        let props = device.Properties().ok();
        let prop = |key: &str| {
            props
                .as_ref()?
                .Lookup(&HSTRING::from(key))
                .ok()?
                .cast::<IPropertyValue>()
                .ok()
        };
        let connected = prop(CONNECTED).and_then(|v| v.GetBoolean().ok());
        let container = prop(CONTAINER)
            .and_then(|v| v.GetGuid().ok())
            .map(|g| g.to_u128())
            .filter(|&id| valid_container(id));
        list.push(Saved {
            title: device
                .Name()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default(),
            container,
            connected,
            battery: None,
        });
    }
    Ok(list)
}
// Read a driver-supplied battery only for the very same hardware container.
// Names are not unique, and a present PnP node does not imply a connection.
fn battery_levels(rows: &mut [Saved]) {
    if !rows.iter().any(|r| r.container.is_some()) {
        return;
    }
    unsafe {
        for bus in [w!("BTHLE"), w!("BTHLEDEVICE"), w!("BTHENUM")] {
            let list =
                SetupDiGetClassDevsW(null(), bus, null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
            if list == -1 {
                continue;
            }
            let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
            info.cbSize = std::mem::size_of_val(&info) as u32;
            for i in 0..4096 {
                if SetupDiEnumDeviceInfo(list, i, &mut info) == 0 {
                    break;
                }
                let mut ty = 0;
                let mut battery = 0u8;
                if SetupDiGetDevicePropertyW(
                    list,
                    &info,
                    &BATTERY,
                    &mut ty,
                    &mut battery,
                    1,
                    null_mut(),
                    0,
                ) == 0
                    || ty != DEVPROP_TYPE_BYTE
                    || battery > 100
                {
                    continue;
                }
                let mut id = GUID::zeroed();
                if SetupDiGetDevicePropertyW(
                    list,
                    &info,
                    &DEVPKEY_Device_ContainerId,
                    &mut ty,
                    (&mut id as *mut GUID).cast(),
                    16,
                    null_mut(),
                    0,
                ) == 0
                    || ty != DEVPROP_TYPE_GUID
                {
                    continue;
                }
                if let Some(r) = rows.iter_mut().find(|r| r.container == Some(id.to_u128())) {
                    r.battery = Some(battery);
                }
            }
            SetupDiDestroyDeviceInfoList(list);
        }
    }
}
fn classic_fallback() -> Vec<Saved> {
    let mut rows = Vec::new();
    unsafe {
        let mut query: BLUETOOTH_DEVICE_SEARCH_PARAMS = std::mem::zeroed();
        query.dwSize = std::mem::size_of_val(&query) as u32;
        query.fReturnAuthenticated = 1;
        query.fReturnConnected = 1;
        let mut item: BLUETOOTH_DEVICE_INFO = std::mem::zeroed();
        item.dwSize = std::mem::size_of_val(&item) as u32;
        let h = BluetoothFindFirstDevice(&query, &mut item);
        if h.is_null() {
            return rows;
        }
        loop {
            let len = item
                .szName
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(item.szName.len());
            rows.push(Saved {
                title: String::from_utf16_lossy(&item.szName[..len]),
                connected: Some(item.fConnected != 0),
                ..Default::default()
            });
            if BluetoothFindNextDevice(h, &mut item) == 0 {
                break;
            }
        }
        BluetoothFindDeviceClose(h);
    }
    rows
}
#[cfg(test)]
fn display(rows: Vec<Saved>) -> Vec<Item> {
    display_with_audio(rows, &[])
}
fn display_with_audio(mut rows: Vec<Saved>, links: &[(u128, bool)]) -> Vec<Item> {
    // A headset may stay connected over LE while its audio profile is idle.
    // Count and sort physical devices independently of the audio action.
    for row in &mut rows {
        if links
            .iter()
            .any(|&(id, on)| on && Some(id) == row.container)
        {
            row.connected = Some(true);
        }
    }
    rows.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.container.cmp(&b.container))
    });
    rows.into_iter()
        .map(|r| {
            let name = r.title.trim();
            let audio = r
                .container
                .filter(|id| links.iter().any(|(key, _)| key == id))
                .map(|id| (id, links.iter().any(|(key, on)| *key == id && *on)));
            Item {
                title: if name.is_empty() {
                    "Устройство Bluetooth".into()
                } else {
                    name.into()
                },
                detail: match audio {
                    Some((_, true)) => "Аудио · Отключить",
                    Some((_, false)) => "Аудио · Подключить",
                    None => match r.connected {
                        Some(true) => "Подключено",
                        Some(false) => "Не подключено",
                        None => "Статус неизвестен",
                    },
                }
                .into(),
                // A disconnected PnP node can still contain the last charge.
                battery: r.battery.filter(|v| *v <= 100 && r.connected == Some(true)),
                volume: None,
                selected: r.connected == Some(true),
                task: audio.map_or(Task::Url(SETTINGS), |(id, on)| Task::AudioLink(id, on)),
            }
        })
        .collect()
}
pub(super) fn devices() -> Items {
    let classic =
        BluetoothDevice::GetDeviceSelectorFromPairingState(true).and_then(|v| endpoints(&v));
    let le = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).and_then(|v| endpoints(&v));
    let failed = classic.is_err() || le.is_err();
    let mut rows = Vec::new();
    for d in classic
        .unwrap_or_else(|_| classic_fallback())
        .into_iter()
        .chain(le.unwrap_or_default())
    {
        add(&mut rows, d)
    }
    if failed && rows.is_empty() {
        return Err("Проверьте Bluetooth в Windows");
    }
    battery_levels(&mut rows);
    let links = audio::available(&rows);
    Ok(display_with_audio(rows, &links))
}

pub(super) fn paint_row(b: &mut Pixmap, f: &Fonts, item: &Item, y: i32, active: bool) {
    let cy = y as f32 + 24.;
    let accent = if item.selected { PINK } else { ICE };
    circle(b, 39., cy, 15., [153, 116, 227, 48], T);
    let mut path = tiny_skia::PathBuilder::new();
    path.move_to(33., cy - 5.);
    path.line_to(44., cy + 5.);
    path.line_to(38., cy + 10.);
    path.line_to(38., cy - 10.);
    path.line_to(44., cy - 5.);
    path.line_to(33., cy + 5.);
    line(b, &path.finish().unwrap(), &solid(accent), 1.6, T);
    let width = if item.battery.is_some() { 177 } else { 245 };
    crate::launcher::label(b, f, &item.title, (63, y + 15, width), 14., WHITE);
    crate::launcher::label(
        b,
        f,
        &item.detail,
        (63, y + 34, width),
        12.,
        if item.selected { PINK } else { PALE },
    );
    if let Some(percent) = item.battery {
        let color = if percent < 20 { PINK } else { ICE };
        text(
            b,
            &f.semibold,
            &format!("{percent}%"),
            (277., cy - 5.),
            13.,
            0.,
            color,
        );
        fill(
            b,
            &round(255., cy + 7., 44., 4., 2.),
            &solid([181, 151, 226, 75]),
            T,
        );
        if percent > 0 {
            fill(
                b,
                &round(255., cy + 7., (percent as f32 * 0.44).max(4.), 4., 2.),
                &solid(color),
                T,
            );
        }
    }
    text(
        b,
        &f.semibold,
        "›",
        (321., cy - 1.),
        21.,
        0.,
        if active { WHITE } else { LILAC },
    );
}
const BUTTONS: [(i32, i32, &str); 3] = [
    (18, 72, "Назад"),
    (97, 111, "+ Добавить"),
    (215, 123, "Устройства"),
];
pub(super) fn button_task(x: i32) -> Task {
    match BUTTONS
        .iter()
        .position(|&(left, w, _)| (left..left + w).contains(&x))
    {
        Some(0) => Task::Back(1),
        Some(1) => Task::Pair,
        Some(2) => Task::Url(SETTINGS),
        _ => Task::None,
    }
}
pub(super) fn footer(
    b: &mut Pixmap,
    f: &Fonts,
    height: i32,
    hover: Option<(i32, i32)>,
    button: impl Fn(&mut Pixmap, &str, i32, i32, i32),
    info: Option<&str>,
) {
    let y = height - 55;
    let hint = match hover
        .filter(|&(_, v)| (y..y + 36).contains(&v))
        .map(|(x, _)| button_task(x))
    {
        Some(Task::Back(_)) => "Вернуться в быстрые настройки",
        Some(Task::Pair) => "Открыть мастер сопряжения Windows",
        Some(Task::Url(_)) => "Открыть параметры Bluetooth в Windows",
        _ if hover.is_some_and(|(x, v)| (16..340).contains(&x) && v >= 70 && v < y - 32) => {
            "Подключение по строке или в «Устройствах»"
        }
        _ => "Выберите устройство для управления",
    };
    text(
        b,
        &f.semibold,
        info.unwrap_or(hint),
        (178., (y - 20) as f32),
        13.,
        0.,
        PALE,
    );
    for (left, w, name) in BUTTONS {
        button(b, name, left, y, w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Read-only Bluetooth inventory. No windows, device IDs, pairing or changes."]
    fn live_read_only() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        let classic =
            BluetoothDevice::GetDeviceSelectorFromPairingState(true).and_then(|v| endpoints(&v));
        let le =
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).and_then(|v| endpoints(&v));
        unsafe {
            RoUninitialize();
        }
        let mut devices = Vec::new();
        let classic = classic.unwrap();
        let le = le.unwrap();
        println!("classic {} BLE {}", classic.len(), le.len());
        for v in classic.into_iter().chain(le) {
            add(&mut devices, v)
        }
        battery_levels(&mut devices);
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        println!(
            "containers {} audio candidates: {}",
            devices.iter().filter(|v| v.container.is_some()).count(),
            audio::available(&devices).len()
        );
        unsafe {
            RoUninitialize();
        }
        println!(
            "unique {} known state {} driver battery {}",
            devices.len(),
            devices.iter().filter(|v| v.connected.is_some()).count(),
            devices.iter().filter(|v| v.battery.is_some()).count()
        );
        assert!(devices.iter().all(|v| v.battery.is_none_or(|b| b <= 100)));
    }
    fn sample(title: &str, container: u128, connected: Option<bool>, battery: Option<u8>) -> Saved {
        Saved {
            title: title.into(),
            container: Some(container),
            connected,
            battery,
        }
    }
    #[test]
    fn paired_device_identity_is_not_the_name() {
        let mut v = vec![];
        add(&mut v, sample("Наушники", 1, Some(false), None));
        add(&mut v, sample("Гарнитура", 1, Some(true), Some(78)));
        add(&mut v, sample("Наушники", 2, Some(false), Some(120)));
        add(&mut v, Saved::default());
        add(&mut v, Saved::default());
        let audio = display_with_audio(
            vec![
                sample("Гарнитура", 1, Some(true), None),
                sample("Гарнитура", 2, Some(false), None),
            ],
            &[(1, true)],
        );
        assert!(matches!(audio[0].task, Task::AudioLink(1, true)));
        assert!(matches!(audio[1].task, Task::Url(SETTINGS)));
        let items = display(v);
        assert_eq!(items.len(), 4);
        assert!(items[0].selected);
        assert_eq!(items[0].battery, Some(78));
        assert_eq!(items[1].battery, None);
        assert!(!items[1].selected);
        assert_eq!(items[2].detail, "Статус неизвестен");
    }
    #[test]
    fn dual_mode_connection_is_independent_of_audio_and_stale_charge() {
        let rows = display_with_audio(
            vec![
                sample("A", 1, Some(false), Some(94)),
                sample("B", 2, Some(true), Some(70)),
                sample("C", 3, Some(false), Some(60)),
            ],
            &[(2, false), (3, true)],
        );
        assert_eq!(rows[0].title, "B");
        assert!(rows[0].selected && matches!(rows[0].task, Task::AudioLink(2, false)));
        assert_eq!(rows[0].battery, Some(70));
        assert_eq!(rows[1].title, "C");
        assert!(rows[1].selected && matches!(rows[1].task, Task::AudioLink(3, true)));
        assert!(!rows[2].selected);
        assert_eq!(rows[2].battery, None);
    }
    #[test]
    fn bluetooth_page_without_system_actions() {
        let mut panel = Panel {
            kind: BLUETOOTH,
            rows: Vec::new(),
            page: 0,
            pending: None,
            audio_request: None,
            feedback: None,
            refreshed: Instant::now(),
            status: "Нет сохранённых устройств",
        };
        let h = panel.height();
        assert!(matches!(panel.click(39, h - 35), Task::Back(1)));
        assert!(matches!(panel.click(145, h - 35), Task::Pair));
        assert!(matches!(panel.click(220, h - 35), Task::Url(SETTINGS)));
        assert!(matches!(panel.click(212, h - 35), Task::None));
        assert!(matches!(panel.click(155, h - 19), Task::None));
        assert!(matches!(panel.click(138, 89), Task::None));
        let (tx, rx) = channel();
        panel.pending = Some(rx);
        tx.send(Ok(display(vec![
            sample(
                "Беспроводные наушники с длинным именем",
                1,
                Some(true),
                Some(78),
            ),
            sample("Клавиатура", 2, Some(true), Some(14)),
            sample("Геймпад", 3, Some(false), None),
            sample("Мышь", 4, None, None),
            sample("Планшет", 5, Some(false), None),
            sample("Динамик", 6, Some(false), None),
        ])))
        .unwrap();
        assert!(panel.tick());
        assert_eq!(panel.pages(), 2);
        assert!(matches!(panel.click(72, 89), Task::Url(SETTINGS)));
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            let mut b = Pixmap::new(356, panel.height() as u32).unwrap();
            let body = round(2., 2., 352., panel.height() as f32 - 4., 20.);
            fill(
                &mut b,
                &body,
                &gradient(
                    0.,
                    0.,
                    352.,
                    panel.height() as f32,
                    &[[45, 27, 64, 253], [26, 18, 44, 252], [17, 13, 31, 255]],
                ),
                T,
            );
            line(&mut b, &body, &edge(352., panel.height() as f32), 1.4, T);
            panel.paint(&mut b, &Fonts::load().unwrap(), Some((72, 89)));
            b.save_png(std::path::PathBuf::from(dir).join("bluetooth.png"))
                .unwrap();
        }
        panel.scroll(false);
        assert_eq!(panel.page, 1);
        let (tx, rx) = channel();
        panel.pending = Some(rx);
        tx.send(Ok(Vec::new())).unwrap();
        assert!(panel.tick());
        assert_eq!(panel.page, 0);
        assert_eq!(panel.height(), h);
        assert!(matches!(panel.click(72, 89), Task::None));
    }
}
