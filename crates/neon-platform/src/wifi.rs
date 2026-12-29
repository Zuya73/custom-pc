//! Windows WLAN AutoConfig owns discovery, profiles and authentication.
//! List and change run on a worker; no explicit scan or profile XML access.
use std::ptr::{addr_of, null, null_mut};
use windows_sys::{
    core::GUID,
    Win32::{Foundation::*, NetworkManagement::WiFi::*},
};

const STALE: &str = "Сеть изменилась. Обновите список";
const INVALID: &str = "Некорректный ответ WLAN";
const NEW: &str = "Откройте подключение в Windows";

#[derive(Clone)]
pub struct Network {
    pub name: String,
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    pub saved: bool,
    adapter: GUID,
    profile: Vec<u16>,
    ssid: Vec<u8>,
    kind: DOT11_BSS_TYPE,
    connectable: bool,
}

fn check(status: u32) -> Result<(), &'static str> {
    match status {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED => Err("Проверьте доступ к расположению в Windows"),
        ERROR_NDIS_DOT11_POWER_STATE_INVALID => Err("Wi-Fi выключен"),
        ERROR_SERVICE_NOT_ACTIVE => Err("Служба WLAN отключена"),
        ERROR_NOT_FOUND | ERROR_DEVICE_NOT_CONNECTED | ERROR_INVALID_STATE => Err(STALE),
        _ => Err("Ошибка службы Wi-Fi"),
    }
}

struct Client(HANDLE);
impl Drop for Client {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.0, null());
        }
    }
}
struct Owned<T>(*mut T);
impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        unsafe {
            WlanFreeMemory(self.0.cast());
        }
    }
}
impl<T> Owned<T> {
    fn checked(ptr: *mut T) -> Result<Self, &'static str> {
        if ptr.is_null() {
            Err(INVALID)
        } else {
            Ok(Self(ptr))
        }
    }
}

fn bytes(id: &DOT11_SSID) -> Option<&[u8]> {
    id.ucSSID.get(..id.uSSIDLength as usize)
}
fn wide(raw: &[u16]) -> Option<&[u16]> {
    raw.iter().position(|v| *v == 0).map(|i| &raw[..i])
}
fn display(ssid: &[u8]) -> String {
    let title: String = String::from_utf8_lossy(ssid)
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .collect();
    if title.trim().is_empty() {
        "Скрытая сеть".into()
    } else {
        title
    }
}

impl Network {
    #[cfg(any(test, feature = "test-support"))]
    pub fn demo(name: &str, signal: u32, connected: bool, saved: bool) -> Self {
        Self {
            name: name.into(),
            signal: signal.min(100),
            connected,
            saved,
            secured: true,
            adapter: GUID::from_u128(42),
            profile: if saved {
                format!("Demo {name}").encode_utf16().collect()
            } else {
                vec![]
            },
            ssid: name.as_bytes().to_vec(),
            kind: dot11_BSS_type_infrastructure,
            connectable: true,
        }
    }

    pub fn same(&self, other: &Self) -> bool {
        self.adapter.data1 == other.adapter.data1
            && self.adapter.data2 == other.adapter.data2
            && self.adapter.data3 == other.adapter.data3
            && self.adapter.data4 == other.adapter.data4
            && self.profile == other.profile
            && self.ssid == other.ssid
            && self.kind == other.kind
            && self.secured == other.secured
    }

    fn from_record(adapter: GUID, row: &WLAN_AVAILABLE_NETWORK) -> Option<Self> {
        let ssid = bytes(&row.dot11Ssid)?.to_vec();
        let profile = wide(&row.strProfileName)?.to_vec();
        Some(Self {
            adapter,
            name: display(&ssid),
            signal: row.wlanSignalQuality.min(100),
            secured: row.bSecurityEnabled != 0,
            connected: row.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
            saved: row.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && !profile.is_empty(),
            kind: row.dot11BssType,
            connectable: row.bNetworkConnectable != 0,
            profile,
            ssid,
        })
    }

    // Fresh rows are always requested for the originally selected interface.
    fn matches_saved(&self, other: &Self) -> bool {
        self.saved && other.saved && !self.profile.is_empty() && self.same(other)
    }

    fn matches_current(&self, current: &WLAN_CONNECTION_ATTRIBUTES) -> bool {
        let assoc = &current.wlanAssociationAttributes;
        current.isState == wlan_interface_state_connected
            && (!self.ssid.is_empty() || !self.profile.is_empty())
            && bytes(&assoc.dot11Ssid) == Some(self.ssid.as_slice())
            && wide(&current.strProfileName) == Some(self.profile.as_slice())
            && self.kind == assoc.dot11BssType
            && self.secured == (current.wlanSecurityAttributes.bSecurityEnabled != 0)
    }
}

impl Client {
    fn open() -> Result<Self, &'static str> {
        let mut h = null_mut();
        let mut negotiated = 0;
        check(unsafe { WlanOpenHandle(2, null(), &mut negotiated, &mut h) })?;
        if h.is_null() {
            return Err(INVALID);
        }
        Ok(Self(h))
    }

    fn available(&self, adapter: GUID) -> Result<Vec<Network>, &'static str> {
        let mut ptr = null_mut();
        unsafe {
            check(WlanGetAvailableNetworkList(
                self.0,
                &adapter,
                0,
                null(),
                &mut ptr,
            ))?;
            let list = Owned::checked(ptr)?;
            // WLAN allocates an inline variable-length tail. Don't form a reference
            // to the placeholder [T;1] when the returned count is zero.
            let count = (*list.0).dwNumberOfItems as usize;
            if count == 0 {
                return Ok(vec![]);
            }
            if count > 65536 {
                return Err(INVALID);
            }
            let rows = std::slice::from_raw_parts(
                addr_of!((*list.0).Network).cast::<WLAN_AVAILABLE_NETWORK>(),
                count,
            );
            Ok(rows
                .iter()
                .filter_map(|row| Network::from_record(adapter, row))
                .collect())
        }
    }

    fn current(&self, n: &Network) -> Result<bool, &'static str> {
        let mut size = 0;
        let mut ptr = null_mut();
        unsafe {
            let rc = WlanQueryInterface(
                self.0,
                &n.adapter,
                wlan_intf_opcode_current_connection,
                null(),
                &mut size,
                &mut ptr,
                null_mut(),
            );
            // AutoConfig has no current connection when the adapter is idle.
            if rc == ERROR_INVALID_STATE {
                return Ok(false);
            }
            check(rc)?;
            let info = Owned::checked(ptr.cast::<WLAN_CONNECTION_ATTRIBUTES>())?;
            if (size as usize) < std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                return Err(INVALID);
            }
            Ok(n.matches_current(&*info.0))
        }
    }
    fn disconnect(&self, n: &Network) -> Result<(), &'static str> {
        if !n.connected || !self.current(n)? {
            return Err(STALE);
        }
        check(unsafe { WlanDisconnect(self.0, &n.adapter, null()) })
    }
}

/// Verify against the chosen adapter. An absent row in the combined list
/// may simply mean this adapter failed to enumerate after resume.
pub fn changed(n: &Network) -> Result<bool, &'static str> {
    let client = Client::open()?;
    Ok(client.current(n)? != n.connected)
}

pub fn list() -> Result<Vec<Network>, &'static str> {
    let client = Client::open()?;
    let mut ptr = null_mut();
    let mut result = Vec::new();
    let mut error = None;
    unsafe {
        check(WlanEnumInterfaces(client.0, null(), &mut ptr))?;
        let list = Owned::checked(ptr)?;
        let count = (*list.0).dwNumberOfItems as usize;
        if count == 0 {
            return Err("Нет адаптера Wi-Fi");
        }
        if count > 1024 {
            return Err(INVALID);
        }
        let adapters = std::slice::from_raw_parts(
            addr_of!((*list.0).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>(),
            count,
        );
        for adapter in adapters {
            match client.available(adapter.InterfaceGuid) {
                Ok(rows) => result.extend(rows),
                Err(message) => error = error.or(Some(message)),
            }
        }
    }
    if result.is_empty() {
        if let Some(message) = error {
            return Err(message);
        }
    }
    result.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(result)
}

/// Only called on explicit selection. Success means WLAN accepted the request;
/// the caller refreshes the list separately to report actual connection state.
pub fn change(n: &Network) -> Result<(), &'static str> {
    if n.connected {
        return Client::open()?.disconnect(n);
    }
    if !n.saved || n.profile.is_empty() {
        return Err(NEW);
    }
    let client = Client::open()?;
    let fresh = client
        .available(n.adapter)?
        .into_iter()
        .find(|row| n.matches_saved(row))
        .ok_or(STALE)?;
    if fresh.connected {
        return Err(STALE);
    }
    if !fresh.connectable {
        return Err("Сеть недоступна для подключения");
    }
    let mut profile = fresh.profile;
    profile.push(0);
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: profile.as_ptr(),
        pDot11Ssid: null_mut(),
        pDesiredBssidList: null_mut(),
        dot11BssType: n.kind,
        dwFlags: 0,
    };
    check(unsafe { WlanConnect(client.0, &n.adapter, &params, null()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> WLAN_AVAILABLE_NETWORK {
        let mut row: WLAN_AVAILABLE_NETWORK = unsafe { std::mem::zeroed() };
        row.dwFlags = WLAN_AVAILABLE_NETWORK_HAS_PROFILE;
        row.strProfileName[..5].copy_from_slice(&[80, 114, 111, 32, 49]);
        row.dot11Ssid.ucSSID[..4].copy_from_slice(b"Test");
        row.dot11Ssid.uSSIDLength = 4;
        row.dot11BssType = dot11_BSS_type_infrastructure;
        row.bSecurityEnabled = 1;
        row.wlanSignalQuality = 105;
        row
    }
    fn network(row: &WLAN_AVAILABLE_NETWORK) -> Network {
        Network::from_record(GUID::from_u128(42), row).unwrap()
    }
    #[test]
    fn refresh_tracks_status_changes_but_not_other_adapters() {
        let a = Network::demo("Wi-Fi", 80, false, true);
        let mut b = Network::demo("Wi-Fi", 57, true, true);
        assert!(a.same(&b));
        b.adapter = GUID::from_u128(43);
        assert!(!a.same(&b));
        assert!(!a.matches_saved(&b));
    }
    #[test]
    fn identity_is_not_the_display_name() {
        let mut row = fixture();
        let n = network(&row);
        assert!(n.saved && !n.connected && n.secured);
        assert_eq!(n.name, "Test");
        assert_eq!(n.signal, 100);
        assert_eq!(String::from_utf16(&n.profile).unwrap(), "Pro 1");
        assert!(n.matches_saved(&network(&row)));
        row.strProfileName[4] += 1;
        assert!(!n.matches_saved(&network(&row)));
        row.strProfileName[0] = 0;
        assert!(!network(&row).saved);
        row.dot11Ssid.uSSIDLength = 0;
        assert_eq!(network(&row).name, "Скрытая сеть");
        row.dot11Ssid.uSSIDLength = 33;
        assert!(Network::from_record(GUID::from_u128(0), &row).is_none());
    }
    #[test]
    fn stale_disconnect_rejected() {
        let mut row = fixture();
        row.dwFlags |= WLAN_AVAILABLE_NETWORK_CONNECTED;
        let n = network(&row);
        let mut cur: WLAN_CONNECTION_ATTRIBUTES = unsafe { std::mem::zeroed() };
        cur.isState = wlan_interface_state_connected;
        cur.strProfileName = row.strProfileName;
        cur.wlanAssociationAttributes.dot11Ssid = row.dot11Ssid;
        cur.wlanAssociationAttributes.dot11BssType = row.dot11BssType;
        cur.wlanSecurityAttributes.bSecurityEnabled = 1;
        assert!(n.matches_current(&cur));
        cur.strProfileName[0] += 1;
        assert!(!n.matches_current(&cur));
        cur.strProfileName = row.strProfileName;
        cur.wlanAssociationAttributes.dot11Ssid.ucSSID[0] = 0;
        assert!(!n.matches_current(&cur));
    }
    #[test]
    fn privacy_and_raw_ssids() {
        assert!(check(ERROR_ACCESS_DENIED)
            .unwrap_err()
            .contains("расположению"));
        let mut row = fixture();
        row.dot11Ssid.ucSSID[..4].copy_from_slice(b"A\xffB\0");
        let a = network(&row);
        row.dot11Ssid.ucSSID[1] = 0xfe;
        let b = network(&row);
        assert_eq!(a.name, b.name);
        assert!(!a.matches_saved(&b));
    }
}
