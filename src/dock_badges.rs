//! Count existing toast notifications. Never read or persist message bodies.
//! Only a Windows-assigned, exactly matching AppUserModelID can receive a badge.
use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use windows::{
    core::GUID,
    Win32::{
        System::WinRT::*,
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY},
    },
    UI::Notifications::{
        Management::{UserNotificationListener, UserNotificationListenerAccessStatus},
        NotificationKinds,
    },
};
use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;

static ENABLED: AtomicBool = AtomicBool::new(false);
static EPOCH: AtomicUsize = AtomicUsize::new(0);
pub fn notifications_enabled(value: bool) {
    if ENABLED.load(Ordering::Acquire) != value {
        ENABLED.store(value, Ordering::Release);
        EPOCH.fetch_add(1, Ordering::AcqRel);
    }
}
pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

// Caller initializes a WinRT apartment. No RequestAccessAsync or mutations.
pub(crate) fn notification_counts(by_name: bool) -> Result<BTreeMap<String, u32>, &'static str> {
    let denied = "Доступ к уведомлениям не предоставлен";
    let unavailable = "Список уведомлений недоступен";
    let api = UserNotificationListener::Current().map_err(|_| unavailable)?;
    if api.GetAccessStatus().map_err(|_| denied)? != UserNotificationListenerAccessStatus::Allowed {
        return Err(denied);
    }
    let items = api
        .GetNotificationsAsync(NotificationKinds::Toast)
        .and_then(|a| a.get())
        .map_err(|_| unavailable)?;
    let mut counts = BTreeMap::new();
    for index in 0..items.Size().map_err(|_| unavailable)? {
        let Ok(item) = items.GetAt(index) else {
            continue;
        };
        let key = if by_name {
            item.AppInfo()
                .and_then(|info| info.DisplayInfo())
                .and_then(|v| v.DisplayName())
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "Windows".to_owned())
        } else {
            let Ok(aumid) = item.AppInfo().and_then(|info| info.AppUserModelId()) else {
                continue;
            };
            aumid.to_string()
        };
        if !key.is_empty() {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

#[derive(Hash, PartialEq, Eq, Clone)]
struct Identity {
    window: usize,
    pid: u32,
    link: Option<PathBuf>,
}
impl From<&App> for Identity {
    fn from(a: &App) -> Self {
        Self {
            window: a.window,
            pid: a.pid,
            link: a.link.clone(),
        }
    }
}

fn property(store: IPropertyStore) -> Option<String> {
    // PKEY_AppUserModel_ID. Empty VT_EMPTY values are not identities.
    const AUMID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };
    let value = unsafe { store.GetValue(&AUMID).ok()? }.to_string();
    (!value.is_empty()).then_some(value)
}
fn assigned_id(app: &Identity, matches: &impl Fn(&str) -> bool) -> Option<String> {
    unsafe {
        if app.window != 0 {
            if !belongs_to(app.window, app.pid) {
                return None;
            }
            let hwnd = windows::Win32::Foundation::HWND(app.window as HWND);
            if let Some(id) = SHGetPropertyStoreForWindow(hwnd)
                .ok()
                .and_then(property)
                .filter(|id| matches(id))
            {
                return Some(id);
            }
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, app.pid);
            if !h.is_null() {
                let mut buf = [0; 512];
                let mut len = buf.len() as u32;
                let result = GetApplicationUserModelId(h, &mut len, buf.as_mut_ptr());
                CloseHandle(h);
                if result == 0 && len > 1 && len <= buf.len() as u32 {
                    if let Ok(id) = String::from_utf16(&buf[..len as usize - 1]) {
                        if matches(&id) {
                            return Some(id);
                        }
                    }
                }
            }
        }
        let path = app.link.as_ref()?;
        if !path.extension()?.eq_ignore_ascii_case("lnk") {
            return None;
        }
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(wide_path(path).as_ptr()), STGM_READ)
            .ok()?;
        property(link.cast().ok()?).filter(|id| matches(id))
    }
}
type Counts = HashMap<Identity, u32>;
fn snapshot(apps: Vec<Identity>) -> Counts {
    unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
            return Counts::new();
        }
        let mut counts = notification_counts(false).unwrap_or_default();
        let mut result = Counts::new();
        for app in apps {
            if counts.is_empty() {
                break;
            }
            // Desktop apps can register separate shortcut, process and window IDs. Match only a published ID, never a title or a substring.
            if let Some(n) = assigned_id(&app, &|key| counts.contains_key(key))
                .and_then(|key| counts.remove(&key))
            {
                result.insert(app, n);
            }
        }
        RoUninitialize();
        result
    }
}
#[derive(Default)]
pub(super) struct Badges {
    epoch: usize,
    next: Option<Instant>,
    pending: Option<Receiver<Counts>>,
    counts: Counts,
}
impl Badges {
    pub(super) fn update(&mut self, apps: &mut [App]) {
        let epoch = EPOCH.load(Ordering::Acquire);
        if self.epoch != epoch {
            *self = Self {
                epoch,
                ..Default::default()
            };
        }
        if !enabled() {
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(counts) => {
                    self.counts = counts;
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.counts.clear();
                    self.pending = None;
                }
                _ => {}
            }
        }
        if !apps.is_empty()
            && self.pending.is_none()
            && self.next.is_none_or(|t| Instant::now() >= t)
        {
            let (tx, rx) = mpsc::channel();
            let ids = apps.iter().map(Identity::from).collect();
            self.pending = Some(rx);
            self.next = Some(Instant::now() + Duration::from_secs(6));
            std::thread::spawn(move || {
                if enabled() && epoch == EPOCH.load(Ordering::Acquire) {
                    let _ = tx.send(snapshot(ids));
                }
            });
        }
        if !self.counts.is_empty() {
            for app in apps {
                app.notifications = self
                    .counts
                    .get(&Identity::from(&*app))
                    .copied()
                    .unwrap_or_default();
            }
        }
    }
}

#[test]
#[ignore = "reads Windows toast counts and assigned AppUserModelIDs only"]
fn verified_badges() {
    let mut apps = Apps::new();
    for _ in 0..20 {
        apps.request(40);
        if apps.receive(40) && !apps.list().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let ids: Vec<_> = apps.list().iter().map(Identity::from).collect();
    let (keys, matched) = std::thread::spawn(move || unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        let keys = ids.iter().filter_map(|a| assigned_id(a, &|_| true)).count();
        RoUninitialize();
        (keys, snapshot(ids))
    })
    .join()
    .unwrap();
    println!(
        "{} buttons, {keys} explicit identities, {} matching app counts",
        apps.list().len(),
        matched.len()
    );
    assert!(matched.len() <= keys);
    assert!(matched.values().all(|n| *n > 0));
}
