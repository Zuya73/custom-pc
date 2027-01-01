//! Process image paths retain the case reported by Windows. Never cache by PID alone.
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER, STILL_ACTIVE},
    System::Threading::*,
    UI::WindowsAndMessaging::*,
};

/// Keep this handle while sampling several properties of the same process.
pub fn open_query(pid: u32) -> Option<OwnedHandle> {
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    // OpenProcess returns NULL on failure and transfers ownership on success.
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn read_path(process: BorrowedHandle<'_>, buf: &mut [u16]) -> Option<String> {
    const MAX_PATH_UNITS: usize = 32768;
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len)
    };
    if ok != 0 {
        return Some(String::from_utf16_lossy(&buf[..len as usize]));
    }
    // Avoid allocating a large buffer for every entry in a process scan.
    if buf.len() < MAX_PATH_UNITS && unsafe { GetLastError() } == ERROR_INSUFFICIENT_BUFFER {
        return read_path(process, &mut vec![0; MAX_PATH_UNITS]);
    }
    None
}

pub fn image_path(process: BorrowedHandle<'_>) -> Option<String> {
    read_path(process, &mut [0; 1024])
}

pub fn path_for_pid(pid: u32) -> Option<String> {
    image_path(open_query(pid)?.as_handle())
}

/// An exited process can still have an image path while other handles remain open.
pub fn running_path(pid: u32) -> Option<String> {
    let process = open_query(pid)?;
    let mut exit = 0;
    if unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut exit) } == 0
        || exit != STILL_ACTIVE as u32
    {
        return None;
    }
    image_path(process.as_handle())
}

pub fn foreground_path() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
            return None;
        }
        path_for_pid(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_and_borrowed_handle_match_after_short_buffer_retry() {
        let pid = std::process::id();
        let process = open_query(pid).unwrap();
        let path = read_path(process.as_handle(), &mut [0; 2]).unwrap();
        assert_eq!(image_path(process.as_handle()).as_ref(), Some(&path));
        assert_eq!(path_for_pid(pid).as_ref(), Some(&path));
        assert_eq!(running_path(pid).as_ref(), Some(&path));
        assert_eq!(
            std::path::Path::new(&path),
            std::env::current_exe().unwrap()
        );
    }

    #[test]
    fn idle_pid_has_no_executable() {
        assert!(open_query(0).is_none());
        assert!(path_for_pid(0).is_none());
        assert!(running_path(0).is_none());
    }
}
