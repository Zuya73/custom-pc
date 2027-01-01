//! Shortcuts and folders can trigger slow shell handlers or a consent prompt. Never
//! wait for them in the desktop message loop or the window enumeration worker.
use std::{
    cell::RefCell,
    mem,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const LIMIT: usize = 4;
const FAILED: &str = "Не удалось запустить приложение";
const BUSY: &str = "Windows ещё обрабатывает предыдущие запуски";

#[derive(Default)]
struct Pending {
    jobs: Vec<(PathBuf, Receiver<bool>)>,
    notice: Option<&'static str>,
}

thread_local! {
    static PENDING: RefCell<Pending> = RefCell::new(Pending::default());
}

pub(crate) fn open(path: &Path) -> bool {
    PENDING.with_borrow_mut(|pending| pending.submit(path, execute))
}

pub(crate) fn open_or(path: &Path, fallback: &'static str) {
    PENDING.with_borrow_mut(|pending| {
        pending.submit(path, move |path| {
            (path.is_file() && execute(path)) || execute(Path::new(fallback))
        });
    });
}

pub(crate) fn open_folder(path: &Path) -> bool {
    // A favorite can be on a sleeping disk or an unavailable network share.
    PENDING.with_borrow_mut(|pending| {
        pending.submit(path, |path| {
            path.is_absolute() && path.is_dir() && execute(path)
        })
    })
}

pub(crate) fn open_recorded(path: &Path) -> Option<Receiver<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    PENDING.with_borrow_mut(|pending| {
        pending
            .submit(path, move |path| {
                let ok = execute(path);
                if ok {
                    let _ = tx.send(path.to_owned());
                }
                ok
            })
            .then_some(rx)
    })
}

pub(crate) fn poll() -> Option<&'static str> {
    PENDING.with_borrow_mut(|pending| {
        pending.collect();
        pending.notice.take()
    })
}

impl Pending {
    fn collect(&mut self) {
        self.jobs.retain(|(_, rx)| {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return true,
                Ok(true) => crate::feedback::play(crate::feedback::Cue::Tap),
                _ => self.notice = Some(FAILED),
            }
            false
        });
    }

    fn submit(&mut self, path: &Path, run: impl FnOnce(&Path) -> bool + Send + 'static) -> bool {
        self.collect();
        if self.jobs.iter().any(|(p, _)| p == path) {
            return true;
        }
        // Do not queue stale clicks for later replay. One stalled handler
        // should not prevent launching another application.
        if self.jobs.len() >= LIMIT {
            self.notice = Some(BUSY);
            return false;
        }
        let target = path.to_owned();
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .name("neon-shell-launch".into())
            .spawn(move || {
                let _ = tx.send(run(&target));
            })
            .is_ok()
        {
            self.jobs.push((path.to_owned(), rx));
            true
        } else {
            self.notice = Some(FAILED);
            false
        }
    }
}

fn execute(path: &Path) -> bool {
    let target: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return false;
        }
        // This short-lived STA has no message pump. Complete the shell handoff
        // on this worker before tearing down COM. Do not wait for app exit.
        let mut info: SHELLEXECUTEINFOW = mem::zeroed();
        info.cbSize = mem::size_of_val(&info) as u32;
        info.fMask = SEE_MASK_NOASYNC;
        info.lpVerb = windows_sys::core::w!("open");
        info.lpFile = target.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        let launched = ShellExecuteExW(&mut info) != 0;
        CoUninitialize();
        launched
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn invalid_favorite_fails_on_worker_without_opening_a_file() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(file.is_file());
        assert!(open_folder(&file));
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(message) = poll() {
                assert_eq!(message, FAILED);
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(poll().is_none());
    }

    #[test]
    fn blocked_shell_does_not_capture_another_launch_or_repeat_the_first() {
        let mut pending = Pending::default();
        let (release, wait) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let slow = Path::new("slow.lnk");
        pending.submit(slow, move |_| {
            let _ = wait.recv_timeout(Duration::from_secs(5));
            false
        });
        assert!(pending.submit(slow, |_| panic!("duplicate launch")));
        assert_eq!(pending.jobs.len(), 1);
        pending.submit(Path::new("other.exe"), move |_| tx.send(()).is_ok());
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while !pending.jobs.is_empty() {
            pending.collect();
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        assert_eq!(pending.notice.take(), Some(FAILED));
        let (tx, rx) = mpsc::channel();
        pending.submit(slow, move |_| tx.send(()).is_ok());
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn busy_shell_is_bounded_and_disconnects_free_slots() {
        let mut pending = Pending::default();
        let mut senders = vec![];
        for i in 0..LIMIT {
            let (tx, rx) = mpsc::channel();
            pending.jobs.push((format!("{i}.lnk").into(), rx));
            senders.push(tx);
        }
        assert!(!pending.submit(Path::new("extra.lnk"), |_| panic!("unexpected launch")));
        assert_eq!(pending.notice.take(), Some(BUSY));
        drop(senders);
        pending.collect();
        assert!(pending.jobs.is_empty());
        assert_eq!(pending.notice, Some(FAILED));
    }
}
