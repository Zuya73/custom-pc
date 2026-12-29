//! Win32 work areas and monitor bounds, in physical pixels.
use neon_core::desktop::Rect;
use std::mem;
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
pub fn area() -> Rect {
    unsafe {
        let mut r: RECT = mem::zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0) == 0 {
            return screen();
        }
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}
pub fn screen() -> Rect {
    unsafe {
        Rect::new(
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        )
    }
}
pub fn work_for(r: Rect) -> Rect {
    monitor_rect(r, false)
}
pub fn monitor_rect(r: Rect, full: bool) -> Rect {
    unsafe {
        let rect = RECT {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        };
        let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return area();
        }
        let w = if full { info.rcMonitor } else { info.rcWork };
        Rect::new(w.left, w.top, w.right - w.left, w.bottom - w.top)
    }
}
