//! Bluetooth audio only. Match by physical container ID rather than display
//! name. No changes to pairing, default devices, services or installed drivers.
use super::*;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_ContainerId, Media::KernelStreaming::*,
    System::Com::StructuredStorage::PropVariantToGUID,
};

fn endpoints() -> Vec<(u128, IMMDevice, bool)> {
    let mut found = Vec::new();
    unsafe {
        let Ok(mm): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
        else {
            return found;
        };
        let Ok(list) = mm.EnumAudioEndpoints(
            eRender,
            DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0),
        ) else {
            return found;
        };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(device) = list.Item(i) else { continue };
            let Ok(value) = device
                .OpenPropertyStore(STGM_READ)
                .and_then(|store| store.GetValue(&PKEY_Device_ContainerId))
            else {
                continue;
            };
            let Ok(container) = PropVariantToGUID(&value) else {
                continue;
            };
            let id = container.to_u128();
            let Ok(state) = device.GetState() else {
                continue;
            };
            if valid_container(id) && matches!(state, DEVICE_STATE_ACTIVE | DEVICE_STATE_UNPLUGGED)
            {
                found.push((id, device, state == DEVICE_STATE_ACTIVE));
            }
        }
    }
    found
}

fn control(device: &IMMDevice) -> windows::core::Result<IKsControl> {
    unsafe {
        // Resolve the adapter filter behind the audio endpoint connector.
        let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None)?;
        let id = topology.GetConnector(0)?.GetDeviceIdConnectedTo()?;
        let mm: windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER);
        let adapter = mm.and_then(|m| m.GetDevice(windows::core::PCWSTR(id.0)));
        CoTaskMemFree(Some(id.0.cast()));
        adapter?.Activate(CLSCTX_ALL, None)
    }
}

pub(super) fn available(devices: &[Saved]) -> Vec<(u128, bool)> {
    let mut out = Vec::new();
    for (id, dev, connected) in endpoints() {
        if devices.iter().any(|d| d.container == Some(id)) && control(&dev).is_ok() {
            out.push((id, connected));
        }
    }
    out
}
fn op(connected: bool) -> KSIDENTIFIER {
    let id = if connected {
        KSPROPERTY_ONESHOT_DISCONNECT
    } else {
        KSPROPERTY_ONESHOT_RECONNECT
    };
    KSIDENTIFIER {
        Anonymous: KSIDENTIFIER_0 {
            Anonymous: KSIDENTIFIER_0_0 {
                Set: KSPROPSETID_BtAudio,
                Id: id.0 as u32,
                Flags: KSPROPERTY_TYPE_GET,
            },
        },
    }
}

const MANUAL: &str = "Откройте «Устройства» для подключения";
fn request(id: u128, connected: bool) -> Result<(), &'static str> {
    let matches: Vec<_> = endpoints()
        .into_iter()
        .filter(|(key, _, _)| *key == id)
        .collect();
    if matches.is_empty() || matches.iter().any(|(_, _, on)| *on) != connected {
        return Err("Статус изменился. Обновляю список");
    }
    let Some(driver) = matches
        .iter()
        .filter(|(_, _, active)| *active == connected)
        .find_map(|(_, dev, _)| control(dev).ok())
    else {
        return Err(MANUAL);
    };
    let property = op(connected);
    let mut bytes = 0;
    unsafe {
        driver.KsProperty(
            &property,
            std::mem::size_of_val(&property) as u32,
            null_mut(),
            0,
            &mut bytes,
        )
    }
    .map_err(|_| MANUAL)?;
    // Driver success only means the request was accepted.
    for _ in 0..15 {
        std::thread::sleep(Duration::from_millis(500));
        let current = endpoints();
        if current.iter().any(|(key, _, _)| *key == id)
            && current.iter().any(|(key, _, on)| *key == id && *on) != connected
        {
            return Ok(());
        }
    }
    Err("Проверьте связь в разделе «Устройства»")
}
pub(crate) fn change(id: u128, connected: bool) -> &'static str {
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return MANUAL;
    }
    let result = request(id, connected);
    unsafe { RoUninitialize() };
    match result {
        Ok(()) if connected => "Аудиоустройство отключено",
        Ok(()) => "Аудиоустройство подключено",
        Err(msg) => msg,
    }
}
#[test]
fn command_is_explicit_and_never_toggles_pairing() {
    unsafe {
        assert_eq!(
            op(false).Anonymous.Anonymous.Id,
            KSPROPERTY_ONESHOT_RECONNECT.0 as u32
        );
        assert_eq!(
            op(true).Anonymous.Anonymous.Id,
            KSPROPERTY_ONESHOT_DISCONNECT.0 as u32
        );
        assert_eq!(op(false).Anonymous.Anonymous.Set, KSPROPSETID_BtAudio);
    }
}
