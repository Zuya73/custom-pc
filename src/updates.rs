//! Stable release notifications. Installation always requires an explicit click. Metadata comes from fixed HTTPS endpoints. Local files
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
        System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE},
        UI::WindowsAndMessaging::*,
    },
};

const EXE: &str = "NeonTokyo-Setup-x64.exe";
const LIMIT: usize = 64 * 1024 * 1024;
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(30 * 60);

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
const MANIFEST: &str = "NeonTokyo-update.json";
const TAG_PREFIX: &str = "https://github.com/Zuya73/custom-pc/releases/tag/";

enum Endpoint<'a> {
    LatestTag,
    Manifest(&'a str),
    Api,
    Setup(&'a ReleaseInfo),
}

fn fetch(endpoint: Endpoint<'_>) -> Option<Vec<u8>> {
    let (host, path, redirect, max) = match endpoint {
        Endpoint::LatestTag => (
            w!("github.com"),
            "/Zuya73/custom-pc/releases/latest".into(),
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            0,
        ),
        Endpoint::Manifest(tag) => (
            w!("github.com"),
            format!("/Zuya73/custom-pc/releases/download/{tag}/{MANIFEST}"),
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
            16 * 1024,
        ),
        Endpoint::Setup(asset) => (
            w!("github.com"),
            format!("/Zuya73/custom-pc/releases/download/{}/{EXE}", asset.tag),
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
            asset.size,
        ),
        Endpoint::Api => (
            w!("api.github.com"),
            "/repos/Zuya73/custom-pc/releases/latest".into(),
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            1024 * 1024,
        ),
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
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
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
        {
            return None;
        }
        if matches!(endpoint, Endpoint::LatestTag) {
            // Read only Location. Never follow a URL obtained from the release page.
            let mut location = [0u16; 256];
            let mut len = std::mem::size_of_val(&location) as u32;
            if !matches!(status, 301 | 302 | 303 | 307 | 308)
                || WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    location.as_mut_ptr().cast(),
                    &mut len,
                    null_mut(),
                ) == 0
            {
                return None;
            }
            return Some(
                String::from_utf16(&location[..len as usize / 2])
                    .ok()?
                    .into_bytes(),
            );
        }
        if status != 200 {
            return None;
        }
        let mut result = Vec::new();
        let mut buffer = [0u8; 16384];
        let start = Instant::now();
        while start.elapsed()
            < if matches!(endpoint, Endpoint::Setup(_)) {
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    fn asset(release: Release) -> Option<Self> {
        version(&release.tag_name)?;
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
type Problem = &'static str;
const INVALID: Problem = "Релиз неполный или не прошёл проверку";
const NETWORK: Problem = "Нет ответа от GitHub. Повторите позже";
const WORKER: Problem = "Проверка прервана. Повторите позже";
const DISK: Problem = "Не удалось записать установщик";
const VERIFY: Problem = "Файл не прошёл проверку SHA-256";
const RECHECK: Problem = "Релиз изменился. Проверьте обновления снова";

fn inspect_for(
    bytes: &[u8],
    current: [u32; 3],
    expected_tag: Option<&str>,
) -> Result<Option<ReleaseInfo>, Problem> {
    let release: Release = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if release.draft
        || release.prerelease
        || expected_tag.is_some_and(|tag| release.tag_name != tag)
    {
        return Err(INVALID);
    }
    if version(&release.tag_name).ok_or(INVALID)? <= current {
        return Ok(None);
    }
    ReleaseInfo::asset(release).map(Some).ok_or(INVALID)
}
mod discovery;
use discovery::latest;

// Never trust the filename, an old cache entry or a URL supplied by metadata.
// The file stays locked from verification through CreateProcess.
struct Verified {
    path: PathBuf,
    _lock: File,
}
fn stage(info: &ReleaseInfo, dir: &Path) -> Result<Verified, Problem> {
    let path = dir.join(EXE);
    if let Some(lock) = info.locked(&path) {
        return Ok(Verified { path, _lock: lock });
    }
    let bytes = fetch(Endpoint::Setup(info)).ok_or(NETWORK)?;
    store(info, dir, &bytes)
}
fn store(info: &ReleaseInfo, dir: &Path, bytes: &[u8]) -> Result<Verified, Problem> {
    if !info.verified(bytes) {
        return Err(VERIFY);
    }
    fs::create_dir_all(dir).map_err(|_| DISK)?;
    let path = dir.join(EXE);
    // A previous run may have been interrupted and Windows may reuse its PID.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| DISK)?
        .as_nanos();
    let temp = dir.join(format!("setup-{}-{stamp}.part", std::process::id()));
    let mut f = File::create_new(&temp).map_err(|_| DISK)?;
    let write = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if write.is_err() || fs::rename(&temp, &path).is_err() {
        let _ = fs::remove_file(temp);
        return Err(DISK);
    }
    let lock = info.locked(&path).ok_or(VERIFY)?;
    Ok(Verified { path, _lock: lock })
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub message: String,
    pub can_install: bool,
    pub busy: bool,
}
enum Job {
    Check { manual: bool, preload: bool },
    Install(ReleaseInfo),
}
enum Preload {
    Skipped,
    Cached,
    Failed(Problem),
}
enum Outcome {
    Current,
    Available(ReleaseInfo, Preload),
    Ready(Verified),
}
impl Job {
    fn run(&self) -> Result<Outcome, Problem> {
        self.resolve(latest()?, |info| {
            stage(info, &crate::config::folder().join("Updates"))
        })
    }
    fn resolve(
        &self,
        latest: Option<ReleaseInfo>,
        prepare: impl FnOnce(&ReleaseInfo) -> Result<Verified, Problem>,
    ) -> Result<Outcome, Problem> {
        match self {
            Self::Check { preload, .. } => {
                let Some(info) = latest else {
                    return Ok(Outcome::Current);
                };
                // A download failure doesn't invalidate the verified release metadata.
                let state = if *preload {
                    match prepare(&info) {
                        Ok(_) => Preload::Cached,
                        Err(problem) => Preload::Failed(problem),
                    }
                } else {
                    Preload::Skipped
                };
                Ok(Outcome::Available(info, state))
            }
            Self::Install(chosen) => {
                if latest.as_ref() != Some(chosen) {
                    return Err(RECHECK);
                }
                // Inno checks legacy file ownership and locks before replacing anything.
                Ok(Outcome::Ready(prepare(chosen)?))
            }
        }
    }
}

#[derive(Default, PartialEq, Eq)]
enum Notice {
    #[default]
    Idle,
    Pending,
    Sent,
}

#[derive(Default)]
pub struct Updater {
    next: Option<Instant>,
    worker: Option<(bool, Receiver<Result<Outcome, Problem>>)>,
    available: Option<ReleaseInfo>,
    notice: Notice,
    preload_skipped: bool,
    pub status: Status,
}
impl Updater {
    fn due(&self, now: Instant, preload: bool) -> bool {
        // Enabling preloading after a check should not cost another six hours.
        // Failures always respect their retry delay.
        (preload && self.preload_skipped) || self.next.is_none_or(|t| t <= now)
    }

    fn start(&mut self, job: Job) {
        if self.worker.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.status = Status {
            message: match &job {
                Job::Check { .. } => "Проверяем GitHub Releases…".into(),
                Job::Install(v) => format!("Загрузка и проверка {}…", v.tag),
            },
            busy: true,
            can_install: false,
        };
        let background = matches!(job, Job::Check { manual: false, .. });
        self.worker = Some((background, rx));
        // A failed spawn drops the sender. Let tick handle it like a worker
        // that stopped before returning a result, without crashing the UI.
        let _ = std::thread::Builder::new()
            .name("neon-updater".into())
            .spawn(move || {
                let _ = tx.send(job.run());
            });
    }
    pub fn check(&mut self, preload: bool) {
        self.start(Job::Check {
            manual: true,
            preload,
        });
    }
    pub fn install(&mut self) {
        if let Some(info) = &self.available {
            self.start(Job::Install(info.clone()));
        }
    }
    fn offer_notice(&mut self, visible: bool) -> Option<String> {
        if self.notice != Notice::Pending || !visible {
            return None;
        }
        let info = self.available.as_ref()?;
        self.notice = Notice::Sent;
        Some(format!("Neon {} · Настройки → Обновления", info.tag))
    }

    pub fn tick(&mut self, enabled: bool, preload: bool, visible: bool) -> Option<String> {
        let now = Instant::now();
        if let Some((_, rx)) = &self.worker {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => Err(WORKER),
                Ok(v) => v,
            };
            let (background, _) = self.worker.take()?;
            let retry = matches!(
                result,
                Err(_) | Ok(Outcome::Available(_, Preload::Failed(_)))
            );
            let delay = if retry {
                RETRY_INTERVAL
            } else {
                CHECK_INTERVAL
            };
            self.next = enabled.then_some(now + delay);
            self.preload_skipped = matches!(result, Ok(Outcome::Available(_, Preload::Skipped)));
            let mut note = None;
            let message = match result {
                Ok(Outcome::Current) => {
                    self.available = None;
                    self.notice = Notice::Idle;
                    "Установлена последняя версия".to_owned()
                }
                Ok(Outcome::Available(info, state)) => {
                    if self.available.as_ref() != Some(&info) || self.notice != Notice::Sent {
                        self.notice = Notice::Pending;
                    }
                    let message = match state {
                        Preload::Skipped => format!("Доступна версия {}", info.tag),
                        Preload::Cached => format!("Версия {} загружена", info.tag),
                        Preload::Failed(problem) => {
                            let reason = match problem {
                                DISK => "Ошибка записи",
                                VERIFY => "Ошибка SHA-256",
                                _ => "Сбой загрузки",
                            };
                            let retry = if enabled {
                                " · повтор через 30 мин"
                            } else {
                                ""
                            };
                            format!("{} · {reason}{retry}", info.tag)
                        }
                    };
                    self.available = Some(info);
                    note = self.offer_notice(visible && (enabled || !background));
                    message
                }
                Ok(Outcome::Ready(file)) => {
                    if LAUNCH.set(file).is_ok() {
                        unsafe {
                            PostQuitMessage(0);
                        }
                    }
                    "Перезапуск Neon Tokyo…".to_owned()
                }
                Err(problem) => {
                    // A failed refresh must not flush yesterday's deferred
                    // notification on the very next tick. Preserve a manual
                    // retry after a transient fault: Install rechecks latest().
                    if matches!(problem, INVALID | RECHECK) {
                        self.available = None;
                        self.notice = Notice::Idle;
                    } else if self.notice == Notice::Pending {
                        self.notice = Notice::Idle;
                    }
                    if !background {
                        note = Some(problem.into())
                    }
                    match &self.available {
                        Some(info) => format!("{} · {problem}", info.tag),
                        None => problem.into(),
                    }
                }
            };
            self.status = Status {
                message,
                busy: false,
                can_install: self.available.is_some(),
            };
            return note;
        }
        if !enabled {
            self.next = None;
        } else if self.due(now, preload) {
            self.start(Job::Check {
                manual: false,
                preload,
            });
        } else {
            // A release found during fullscreen or a quiet scene still needs
            // its first notification once the desktop is visible again.
            return self.offer_notice(visible);
        }
        None
    }
}

static LAUNCH: std::sync::OnceLock<Verified> = std::sync::OnceLock::new();

// Called only after Explorer, cursors, windows and the single-instance lock
// have been released. Inno handles the full package and previous tasks.
pub fn after_exit() {
    let Some(setup) = LAUNCH.get() else { return };
    if Command::new(&setup.path)
        .args(["/NEONUPDATE=1", "/SILENT", "/NORESTART", "/SP-"])
        .spawn()
        .is_err()
    {
        unsafe {
            MessageBoxW(
                null_mut(),
                w!("Не удалось запустить обновление. Повторите установку через GitHub Releases."),
                w!("Neon Tokyo"),
                MB_ICONERROR,
            );
        }
        if let Ok(path) = std::env::current_exe() {
            let _ = Command::new(path).arg("--installed").spawn();
        }
    }
}
fn ready_event(pid: u32) -> Vec<u16> {
    wide(&format!("Local\\NeonTokyoUpdateReady-{pid}"))
}
mod startup;
pub(crate) use startup::{installed, Startup};

#[cfg(test)]
mod tests {
    use super::*;
    fn inspect(bytes: &[u8]) -> Result<Option<ReleaseInfo>, Problem> {
        inspect_for(bytes, version(CURRENT).unwrap(), None)
    }
    fn reply(
        u: &mut Updater,
        background: bool,
        result: Result<Outcome, Problem>,
    ) -> Option<String> {
        let (tx, rx) = mpsc::channel();
        u.worker = Some((background, rx));
        tx.send(result).ok().unwrap();
        u.tick(true, false, true)
    }

    #[test]
    fn stable_minor_versions_compare_numerically() {
        assert!(version("v1.10.0").unwrap() > version("1.9.99").unwrap());
        let mut doc = serde_json::json!({"tag_name":"v1.10.0","draft":false,"prerelease":false,
            "assets":[{"name":EXE,"size":12345,"digest":format!("sha256:{}", "ab".repeat(32))}]});
        let info = ReleaseInfo::asset(serde_json::from_value(doc.clone()).unwrap()).unwrap();
        assert_eq!(info.tag, "v1.10.0");
        assert_eq!(info.sha, [0xab; 32]);
        assert_eq!(
            inspect(&serde_json::to_vec(&doc).unwrap()).unwrap(),
            (version(CURRENT).unwrap() < [1, 10, 0]).then_some(info)
        );
        doc["tag_name"] = "v999.10.0".into();
        let file = doc["assets"][0].clone();
        doc["assets"].as_array_mut().unwrap().push(file);
        assert_eq!(inspect(&serde_json::to_vec(&doc).unwrap()), Err(INVALID));
    }

    #[test]
    fn failed_preload_keeps_offer_and_retries_without_installing() {
        let info = ReleaseInfo {
            tag: "v999.0.0".into(),
            size: 20,
            sha: [0; 32],
        };
        for manual in [true, false] {
            let mut u = Updater::default();
            let job = Job::Check {
                manual,
                preload: true,
            };
            for (i, problem) in [NETWORK, DISK, VERIFY].into_iter().enumerate() {
                let result = job.resolve(Some(info.clone()), |_| Err(problem));
                let before = Instant::now();
                assert_eq!(reply(&mut u, !manual, result).is_some(), i == 0);
                assert_eq!(u.available.as_ref(), Some(&info));
                assert!(u.status.can_install && !u.status.busy);
                assert!(u.status.message.contains(&info.tag));
                assert!(u.status.message.contains("повтор через 30 мин"));
                assert!(u.next.unwrap() >= before + Duration::from_secs(1800));
                assert!(u.next.unwrap() <= Instant::now() + Duration::from_secs(1800));
                assert!(!u.due(u.next.unwrap() - Duration::from_secs(1), true));
                assert!(u.due(u.next.unwrap(), true));
            }
            let before = Instant::now();
            let cached = Outcome::Available(info.clone(), Preload::Cached);
            assert!(reply(&mut u, true, Ok(cached)).is_none());
            assert!(u.status.message.contains("загружена"));
            assert!(u.next.unwrap() >= before + CHECK_INTERVAL);
            assert!(LAUNCH.get().is_none());
        }
    }

    #[test]
    fn no_preload_or_stale_install_never_downloads() {
        let info = ReleaseInfo {
            tag: "v999.0.0".into(),
            size: 20,
            sha: [0; 32],
        };
        let mut u = Updater::default();
        let check = Job::Check {
            manual: true,
            preload: false,
        };
        let result = check.resolve(Some(info.clone()), |_| panic!("preload disabled"));
        assert!(reply(&mut u, false, result).is_some());
        assert!(u.status.can_install);
        assert!(!u.due(Instant::now(), false));
        assert!(u.due(Instant::now(), true));
        let install = Job::Install(info.clone());
        let mut replacement = info;
        replacement.sha[0] = 1;
        let result = install.resolve(Some(replacement), |_| panic!("release changed"));
        assert_eq!(reply(&mut u, false, result).as_deref(), Some(RECHECK));
        assert!(!u.status.can_install && u.available.is_none());
        assert!(u.next.unwrap() <= Instant::now() + RETRY_INTERVAL);
    }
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
        let parse = |v: &serde_json::Value| inspect(&serde_json::to_vec(v).unwrap()).ok().flatten();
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
            ("name", serde_json::json!("unrelated.exe")),
            ("digest", serde_json::Value::Null),
            ("size", serde_json::json!(LIMIT + 1)),
        ] {
            let mut candidate = record.clone();
            candidate["assets"][0][field] = value;
            assert!(parse(&candidate).is_none());
        }
    }
    #[test]
    fn full_update_requires_button_and_validates_cached_installer() {
        let data = b"MZ expected";
        let info = ReleaseInfo {
            tag: "v999.0.0".into(),
            size: data.len(),
            sha: digest(data).unwrap(),
        };
        let mut u = Updater::default();
        let available = |state| Ok(Outcome::Available(info.clone(), state));
        assert!(reply(&mut u, true, available(Preload::Skipped)).is_some());
        assert!(u.status.can_install && !u.status.busy && u.worker.is_none());
        assert!(u.tick(true, false, true).is_none() && u.worker.is_none());
        assert!(reply(&mut u, true, available(Preload::Cached)).is_none());
        assert!(reply(&mut u, true, Ok(Outcome::Current)).is_none());
        assert!(!u.status.can_install && u.available.is_none());
        assert!(LAUNCH.get().is_none());
        let dir = std::env::temp_dir().join(format!(
            "neon-stage-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(matches!(store(&info, &dir, b"MZ modified"), Err(VERIFY)));
        assert!(!dir.exists());
        let file = store(&info, &dir, data).unwrap();
        assert!(fs::write(&file.path, b"MZ modified").is_err());
        drop(file);
        fs::write(dir.join(EXE), b"MZ modified").unwrap();
        assert!(info.locked(&dir.join(EXE)).is_none());
        fs::remove_file(dir.join(EXE)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn current_is_distinct_from_incomplete_release() {
        let mut doc =
            serde_json::json!({"tag_name":CURRENT,"prerelease":false,"draft":false,"assets":[]});
        assert_eq!(inspect(&serde_json::to_vec(&doc).unwrap()), Ok(None));
        doc["tag_name"] = "v999.0.0".into();
        assert_eq!(inspect(&serde_json::to_vec(&doc).unwrap()), Err(INVALID));
        assert_eq!(inspect(b"invalid"), Err(INVALID));
    }
    #[test]
    #[ignore = "Public GitHub integration; downloads the installer without executing it"]
    fn public_release_and_setup_match() {
        let info = discovery::discover([0; 3], |endpoint| {
            assert!(
                !matches!(endpoint, Endpoint::Api),
                "unexpected API fallback"
            );
            fetch(endpoint)
        })
        .expect("public release manifest")
        .expect("stable tag");
        let data = fetch(Endpoint::Setup(&info)).expect("Setup download");
        assert!(info.verified(&data));
        println!("{} validated {} bytes", info.tag, data.len());
    }
    #[test]
    fn disabled_background_result_does_not_swallow_next_notification() {
        let mut u = Updater::default();
        let available = || {
            Ok(Outcome::Available(
                ReleaseInfo {
                    tag: "v999.0.0".into(),
                    size: 20,
                    sha: [0; 32],
                },
                Preload::Skipped,
            ))
        };
        let (tx, rx) = mpsc::channel();
        u.worker = Some((true, rx));
        tx.send(available()).ok().unwrap();
        assert!(u.tick(false, false, true).is_none());
        assert!(reply(&mut u, true, available()).is_some());
        assert!(reply(&mut u, true, available()).is_none());
    }

    #[test]
    fn offer_waits_for_desktop_and_is_cancelled_if_withdrawn() {
        for withdrawn in [false, true] {
            let mut u = Updater::default();
            let (tx, rx) = mpsc::channel();
            u.worker = Some((true, rx));
            let info = ReleaseInfo {
                tag: "v999.0.0".into(),
                size: 20,
                sha: [0; 32],
            };
            tx.send(Ok(Outcome::Available(info, Preload::Cached)))
                .ok()
                .unwrap();
            assert!(u.tick(true, false, false).is_none());
            assert!(u.status.can_install);
            assert!(u.tick(true, false, false).is_none());
            if withdrawn {
                assert!(reply(&mut u, true, Ok(Outcome::Current)).is_none());
            }
            assert_eq!(u.tick(true, false, true).is_some(), !withdrawn);
            assert!(u.tick(true, false, true).is_none());
        }
    }

    #[test]
    fn failed_refresh_cannot_announce_a_stale_offer() {
        let info = ReleaseInfo {
            tag: "v999.0.0".into(),
            size: 20,
            sha: [0; 32],
        };
        let offer = || Ok(Outcome::Available(info.clone(), Preload::Skipped));
        for error in [INVALID, RECHECK, NETWORK] {
            let mut u = Updater::default();
            let (tx, rx) = mpsc::channel();
            u.worker = Some((true, rx));
            tx.send(offer()).ok().unwrap();
            assert!(u.tick(true, false, false).is_none());
            assert!(u.status.can_install);
            let before = Instant::now();
            assert!(reply(&mut u, true, Err(error)).is_none());
            assert_eq!(u.status.can_install, error == NETWORK);
            assert_eq!(u.available.is_some(), error == NETWORK);
            assert!(u.status.message.contains(error));
            assert!(u.next.unwrap() >= before + RETRY_INTERVAL);
            // Preload was previously skipped. Turning it on during a
            // failure must not bypass the delay or announce the old offer.
            assert!(u.tick(true, true, true).is_none());
            assert!(u.worker.is_none());
            assert!(reply(&mut u, true, offer()).is_some());
            assert!(reply(&mut u, true, offer()).is_none());
        }
    }

    #[test]
    fn interrupted_job_releases_busy_state_without_repeating_the_notice() {
        let mut u = Updater::default();
        let info = ReleaseInfo {
            tag: "v999.0.0".into(),
            size: 20,
            sha: [0; 32],
        };
        let offer = || Ok(Outcome::Available(info.clone(), Preload::Cached));
        assert!(reply(&mut u, true, offer()).is_some());
        let (tx, rx) = mpsc::channel();
        u.worker = Some((false, rx));
        u.status.busy = true;
        u.status.can_install = false;
        drop(tx);
        assert_eq!(u.tick(true, true, true).as_deref(), Some(WORKER));
        assert!(!u.status.busy && u.status.can_install);
        assert!(u.status.message.contains(&info.tag));
        assert!(u.worker.is_none() && !u.due(Instant::now(), true));
        assert!(reply(&mut u, true, offer()).is_none());
        assert!(LAUNCH.get().is_none());
    }

    #[test]
    fn disabled_updater_does_not_make_requests() {
        let mut u = Updater::default();
        assert!(u.tick(false, false, true).is_none() && u.worker.is_none());
    }
}
