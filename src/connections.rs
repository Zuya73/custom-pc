use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, Properties::*},
    Foundation::INVALID_HANDLE_VALUE,
    NetworkManagement::IpHelper::*,
};

// One sample on opening the connections popup. Never ping an external host.
pub(crate) fn gateway() -> Option<u32> {
    probe().and_then(|(_, ms)| ms)
}
// Distinguish an unavailable route from a sent packet with no reply.
pub(crate) fn probe() -> Option<(u32, Option<u32>)> {
    unsafe {
        let mut row: MIB_IPFORWARDROW = std::mem::zeroed();
        // Route lookup is local to the Windows routing table.
        if GetBestRoute(u32::from_ne_bytes([1, 1, 1, 1]), 0, &mut row) != 0 {
            return None;
        }
        let hop = row.dwForwardNextHop;
        if !std::net::Ipv4Addr::from(hop.to_ne_bytes()).is_private() {
            return None;
        }
        let handle = IcmpCreateFile();
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut buffer = [0u64; 32];
        let n = IcmpSendEcho(
            handle,
            hop,
            null(),
            0,
            null(),
            buffer.as_mut_ptr().cast(),
            std::mem::size_of_val(&buffer) as u32,
            400,
        );
        let failed = n == 0 && windows_sys::Win32::Foundation::GetLastError() != 11010; // IP_REQ_TIMED_OUT
        IcmpCloseHandle(handle);
        let response = &*buffer.as_ptr().cast::<ICMP_ECHO_REPLY>();
        if failed {
            return None;
        }
        Some((
            hop,
            (n != 0 && response.Status == 0).then_some(response.RoundTripTime),
        ))
    }
}
pub(crate) fn batteries() -> Vec<String> {
    const BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: windows_sys::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    let mut devices = Vec::new();
    unsafe {
        let list =
            SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
        if list == -1 {
            return devices;
        }
        let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        for index in 0..4096 {
            if SetupDiEnumDeviceInfo(list, index, &mut info) == 0 {
                break;
            }
            let mut ty = 0;
            let mut battery = 0;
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
            let mut name = [0u16; 256];
            let mut title = String::from("Bluetooth");
            for key in [DEVPKEY_Device_FriendlyName, DEVPKEY_Device_DeviceDesc] {
                if SetupDiGetDevicePropertyW(
                    list,
                    &info,
                    &key,
                    &mut ty,
                    name.as_mut_ptr().cast(),
                    512,
                    null_mut(),
                    0,
                ) != 0
                    && ty == DEVPROP_TYPE_STRING
                {
                    let n = name.iter().position(|v| *v == 0).unwrap_or(256);
                    title = String::from_utf16_lossy(&name[..n])
                        .chars()
                        .take(24)
                        .collect();
                    break;
                }
            }
            let label = format!("{title}  ·  {battery} %");
            if !devices.contains(&label) {
                devices.push(label)
            }
        }
        SetupDiDestroyDeviceInfoList(list);
    }
    devices
}
pub fn snapshot() -> Vec<String> {
    let latency = match gateway() {
        None => "нет ответа".to_string(),
        Some(0) => "<1 мс".to_string(),
        Some(v) => format!("{v} мс"),
    };
    let mut rows = vec![format!("Шлюз  ·  {latency}")];
    let batteries = batteries();
    if batteries.is_empty() {
        rows.push("Bluetooth  ·  нет данных о заряде".into())
    } else {
        rows.extend(batteries.into_iter().take(3))
    }
    rows
}
