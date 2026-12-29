use super::*;
// Sample only visible standard Win32 progress bars in the background app worker.
fn percent(from: i32, to: i32, pos: i32) -> Option<u8> {
    if from >= to || !(from..=to).contains(&pos) {
        return None;
    }
    Some(((i64::from(pos) - i64::from(from)) * 100 / (i64::from(to) - i64::from(from))) as u8)
}
pub(super) fn native_progress(parent: HWND) -> Option<u8> {
    use windows_sys::Win32::UI::Controls::*;
    if parent.is_null() {
        return None;
    }
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, class.as_mut_ptr(), 32);
        if n == 17
            && class[..17]
                .iter()
                .copied()
                .eq("msctls_progress32".encode_utf16())
            && IsWindowVisible(h) != 0
            && GetWindowLongW(h, GWL_STYLE) & PBS_MARQUEE as i32 == 0
        {
            *(data as *mut HWND) = h;
            return 0;
        }
        1
    }
    unsafe {
        let mut h: HWND = std::ptr::null_mut();
        EnumChildWindows(parent, Some(visit), (&mut h as *mut HWND) as LPARAM);
        if h.is_null() {
            return None;
        }
        let read = |msg, arg| {
            let mut result = 0;
            (SendMessageTimeoutW(
                h,
                msg,
                arg,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                12,
                &mut result,
            ) != 0)
                .then_some(result as i32)
        };
        percent(
            read(PBM_GETRANGE, 1)?,
            read(PBM_GETRANGE, 0)?,
            read(PBM_GETPOS, 0)?,
        )
    }
}
#[test]
fn task_progress_limits() {
    assert_eq!(percent(10, 110, 60), Some(50));
    assert_eq!(percent(10, 10, 10), None);
    assert_eq!(percent(1, 10, 11), None);
    assert_eq!(percent(i32::MIN, i32::MAX, i32::MAX), Some(100));
}

#[test]
#[ignore = "interactive Windows common controls"]
fn live_progress_control() {
    use windows_sys::Win32::UI::Controls::*;
    unsafe {
        InitCommonControls();
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            windows_sys::core::w!("Static"),
            null(),
            WS_POPUP | WS_VISIBLE,
            -12000,
            -12000,
            100,
            100,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!host.is_null());
        let child = CreateWindowExW(
            0,
            windows_sys::core::w!("msctls_progress32"),
            null(),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            100,
            20,
            host,
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!child.is_null());
        SendMessageW(child, PBM_SETPOS, 37, 0);
        let result = native_progress(host);
        DestroyWindow(host);
        assert_eq!(result, Some(37));
    }
}
