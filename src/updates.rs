//! Opt-in updates. Metadata comes from a fixed HTTPS endpoint; local files
//! never determine the URL, version or expected digest of an update.
use crate::layer::wide;
use serde::Deserialize;
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Networking::WinHttp::*,
        Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE},
        Storage::FileSystem::FILE_SHARE_READ,
        System::Threading::*,
        UI::WindowsAndMessaging::*,
    },
};

const EXE: &str = "neon-tokyo.exe";
const PENDING: &str = "neon-tokyo.pending";
const BACKUP: &str = "neon-tokyo.previous.exe";
const LIMIT: usize = 64 * 1024 * 1024;
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

struct Http(*mut c_void);
impl Http {
    fn new(raw: *mut c_void) -> Option<Self> {
        if raw.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }
}
impl Drop for Http {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn fetch(asset: Option<&ReleaseInfo>) -> Option<Vec<u8>> {
    let (host, path, redirect, max) = if let Some(asset) = asset {
        (
            w!("github.com"),
            format!("/Zuya73/custom-pc/releases/download/{}/{EXE}", asset.tag),
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
            asset.size,
        )
    } else {
        (
            w!("api.github.com"),
            "/repos/Zuya73/custom-pc/releases/latest".into(),
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            1024 * 1024,
        )
    };
    unsafe {
        let session = Http::new(WinHttpOpen(
            w!("NeonTokyo-Updater"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 3500, 3500, 5000, 8000) == 0 {
            return None;
        }
        let connection = Http::new(WinHttpConnect(session.0, host, 443, 0))?;
        let req = Http::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            wide(&path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&redirect as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ) == 0
            || status != 200
        {
            return None;
        }
        let mut result = Vec::new();
        let mut buffer = [0u8; 16384];
        let start = Instant::now();
        while start.elapsed()
            < if asset.is_some() {
                Duration::from_secs(180)
            } else {
                Duration::from_secs(8)
            }
        {
            let mut n = 0;
            if WinHttpReadData(
                req.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut n,
            ) == 0
            {
                return None;
            }
            if n == 0 {
                return Some(result);
            }
            if result.len() + n as usize > max {
                return None;
            }
            result.extend_from_slice(&buffer[..n as usize]);
        }
        None
    }
}
fn digest(data: &[u8]) -> Option<[u8; 32]> {
    let mut sha = [0u8; 32];
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            data.as_ptr(),
            u32::try_from(data.len()).ok()?,
            sha.as_mut_ptr(),
            32,
        )
    };
    (status == 0).then_some(sha)
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    digest: Option<String>,
}
struct ReleaseInfo {
    tag: String,
    size: usize,
    sha: [u8; 32],
}
fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        if !part.bytes().all(|c| c.is_ascii_digit()) || part.len() > 9 {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}
impl ReleaseInfo {
    fn parse(data: &[u8]) -> Option<Self> {
        let release: Release = serde_json::from_slice(data).ok()?;
        if release.draft || release.prerelease || version(&release.tag_name)? <= version(CURRENT)? {
            return None;
        }
        let mut candidates = release.assets.into_iter().filter(|a| a.name == EXE);
        let file = candidates.next()?;
        if candidates.next().is_some() || !(2..=LIMIT).contains(&file.size) {
            return None;
        }
        let hex = file.digest.as_ref()?.strip_prefix("sha256:")?;
        if hex.len() != 64 || !hex.bytes().all(|v| v.is_ascii_hexdigit()) {
            return None;
        }
        let mut sha = [0; 32];
        for (i, pair) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            sha[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
        }
        Some(Self {
            tag: release.tag_name,
            size: file.size,
            sha,
        })
    }
    fn verified(&self, data: &[u8]) -> bool {
        data.len() == self.size && data.starts_with(b"MZ") && digest(data) == Some(self.sha)
    }
    fn locked(&self, path: &Path) -> Option<File> {
        let mut f = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)
            .ok()?;
        if f.metadata().ok()?.len() != self.size as u64 {
            return None;
        }
        let mut data = Vec::with_capacity(self.size);
        f.read_to_end(&mut data).ok()?;
        self.verified(&data).then_some(f)
    }
}
fn latest() -> Option<ReleaseInfo> {
    ReleaseInfo::parse(&fetch(None)?)
}
fn installed() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?;
    (path.file_name()?.eq_ignore_ascii_case(EXE)
        && path.parent()?.canonicalize().ok()? == crate::config::folder().canonicalize().ok()?)
    .then_some(path)
}
fn stage() -> Option<String> {
    let current = installed()?;
    let info = latest()?;
    let pending = current.with_file_name(PENDING);
    if info.locked(&pending).is_some() {
        return None;
    }
    let data = fetch(Some(&info))?;
    if !info.verified(&data) {
        return None;
    }
    let tmp = current.with_file_name(format!("neon-{}.part", std::process::id()));
    let mut file = File::create_new(&tmp).ok()?;
    let result = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file);
    if result.is_err() || fs::rename(&tmp, &pending).is_err() {
        let _ = fs::remove_file(tmp);
        return None;
    }
    Some(format!(
        "Версия {} готова к установке при следующем запуске",
        info.tag
    ))
}
#[derive(Default)]
pub struct Updater {
    next: Option<Instant>,
    worker: Option<Receiver<Option<String>>>,
}
impl Updater {
    pub fn tick(&mut self, enabled: bool) -> Option<String> {
        if let Some(rx) = &self.worker {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return None,
                result => result.ok().flatten(),
            };
            self.worker = None;
            if enabled {
                return result;
            }
        }
        if !enabled {
            self.next = None;
            return None;
        }
        let now = Instant::now();
        if self.next.is_none_or(|t| t <= now) {
            self.next = Some(now + CHECK_INTERVAL);
            let (tx, rx) = mpsc::channel();
            self.worker = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(stage());
            });
        }
        None
    }
}

fn ready_event(pid: u32) -> Vec<u16> {
    wide(&format!("Local\\NeonTokyoUpdateReady-{pid}"))
}
pub fn healthy() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut args = std::env::args().skip(1);
        if args.next().as_deref() != Some("--update-ready") {
            return;
        }
        let Some(pid) = args.next().and_then(|s| s.parse::<u32>().ok()) else {
            return;
        };
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, ready_event(pid).as_ptr());
            if !event.is_null() {
                SetEvent(event);
                CloseHandle(event);
            }
        }
    });
}
struct Event(HANDLE);
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// Only the installed EXE with no arguments may consume the pending file.
// Always re-fetch the official digest; a staged file alone is never trusted.
pub fn handle_update() -> bool {
    if std::env::args_os().len() != 1 {
        return false;
    }
    let Some(current) = installed() else {
        return false;
    };
    let pending = current.with_file_name(PENDING);
    if !pending.is_file()
        || !crate::config::Settings::load_desktop(crate::layer::area()).auto_update
    {
        return false;
    }
    if unsafe { !FindWindowW(crate::layer::CLASS, w!("Neon Tokyo Rust · Часы")).is_null() } {
        return false;
    }
    let Some(info) = latest() else { return false };
    if info.locked(&pending).is_none() {
        return false;
    }
    let question = wide(&format!(
        "Установить Neon Tokyo {} из GitHub Releases?\nПредыдущая версия останется в {BACKUP}.",
        info.tag
    ));
    if unsafe {
        MessageBoxW(
            null_mut(),
            question.as_ptr(),
            w!("Neon Tokyo"),
            MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2,
        )
    } != IDYES
    {
        return false;
    }
    let id = std::process::id();
    let event = unsafe { CreateEventW(null(), 1, 0, ready_event(id).as_ptr()) };
    if event.is_null() {
        return false;
    }
    let ready = Event(event);
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return false;
    }
    // The pending path may have changed while the prompt was open.
    if info.locked(&pending).is_none()
        || unsafe { !FindWindowW(crate::layer::CLASS, w!("Neon Tokyo Rust · Часы")).is_null() }
    {
        return false;
    }
    let backup = current.with_file_name(BACKUP);
    if fs::rename(&current, &backup).is_err() {
        return false;
    }
    if fs::rename(&pending, &current).is_err() {
        let _ = fs::rename(&backup, &current);
        return false;
    }
    // Keep write/delete sharing disabled until the verified image is mapped.
    let child = info.locked(&current).and_then(|_guard| {
        Command::new(&current)
            .arg("--update-ready")
            .arg(id.to_string())
            .spawn()
            .ok()
    });
    if let Some(mut child) = child {
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(18) {
            if unsafe { WaitForSingleObject(ready.0, 100) } == WAIT_OBJECT_0 {
                return true;
            }
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
        }
        // Never start a second instance alongside a slow startup.
        if !matches!(child.try_wait(), Ok(Some(_))) {
            return true;
        }
    }
    let _ = fs::rename(&backup, &current);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn digest_uses_windows_sha256() {
        assert_eq!(
            digest(b"abc").unwrap(),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
                0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
                0xf2, 0x00, 0x15, 0xad,
            ]
        );
    }
    #[test]
    fn release_policy_and_tamper_detection() {
        let data = b"MZ sample";
        let hash = digest(data).unwrap().map(|b| format!("{b:02x}")).join("");
        let record = serde_json::json!({"tag_name":"v999.5.1","prerelease":false,"draft":false,
            "assets":[{"name":EXE,"size":data.len(),"digest":format!("sha256:{hash}")}]});
        let parse = |v: &serde_json::Value| ReleaseInfo::parse(&serde_json::to_vec(v).unwrap());
        let release = parse(&record).unwrap();
        assert!(release.verified(data));
        assert!(!release.verified(b"MZ SAMPLE"));
        assert!(!release.verified(b"MZ"));
        let mut candidate = record.clone();
        for tag in [
            CURRENT,
            "v0.0.0",
            "999.0.1-rc.3",
            "v999.0.1/../path",
            "v999.2",
        ] {
            candidate["tag_name"] = tag.into();
            assert!(parse(&candidate).is_none());
        }
        for invalid in ["draft", "prerelease"] {
            let mut candidate = record.clone();
            candidate[invalid] = true.into();
            assert!(parse(&candidate).is_none());
        }
        for (field, value) in [
            ("name", serde_json::json!("neon-music.exe")),
            ("digest", serde_json::Value::Null),
            ("size", serde_json::json!(LIMIT + 1)),
        ] {
            let mut candidate = record.clone();
            candidate["assets"][0][field] = value;
            assert!(parse(&candidate).is_none());
        }
    }
    #[test]
    fn default_updater_does_not_make_requests() {
        let mut u = Updater::default();
        assert!(u.tick(false).is_none() && u.worker.is_none());
    }
}
