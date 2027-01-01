//! Pinned apps can trigger slow shell handlers or a consent prompt. Never
//! wait for them in the desktop message loop or the window enumeration worker.
use super::*;
use std::cell::RefCell;
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};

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

pub(super) fn open(path: &Path) {
    PENDING.with_borrow_mut(|pending| pending.submit(path, execute));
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

    fn submit(&mut self, path: &Path, run: impl FnOnce(&Path) -> bool + Send + 'static) {
        self.collect();
        if self.jobs.iter().any(|(p, _)| p == path) {
            return;
        }
        // Do not queue stale clicks for later replay. One stalled handler
        // should not prevent launching another application.
        if self.jobs.len() >= LIMIT {
            self.notice = Some(BUSY);
            return;
        }
        let target = path.to_owned();
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .name("neon-pin-launch".into())
            .spawn(move || {
                let _ = tx.send(run(&target));
            })
            .is_ok()
        {
            self.jobs.push((path.to_owned(), rx));
        } else {
            self.notice = Some(FAILED);
        }
    }
}

fn execute(path: &Path) -> bool {
    let target = wide_path(path);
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
        pending.submit(slow, |_| panic!("duplicate launch"));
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
        pending.submit(Path::new("extra.lnk"), |_| panic!("unexpected launch"));
        assert_eq!(pending.notice.take(), Some(BUSY));
        drop(senders);
        pending.collect();
        assert!(pending.jobs.is_empty());
        assert_eq!(pending.notice, Some(FAILED));
    }
}
