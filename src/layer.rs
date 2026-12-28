use crate::config::Rect;
use std::{
    mem,
    ptr::{null, null_mut},
};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
pub const CLASS: *const u16 = windows_sys::core::w!("NeonTokyoRustLayer");
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn find(class: &str) -> HWND {
    unsafe { FindWindowW(wide(class).as_ptr(), null()) }
}
pub fn child(parent: HWND, class: &str) -> HWND {
    unsafe { FindWindowExW(parent, null_mut(), wide(class).as_ptr(), null()) }
}
pub fn bounds(hwnd: HWND) -> Option<Rect> {
    unsafe {
        let mut r = mem::zeroed();
        if hwnd.is_null() || GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
        Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}
pub fn visible(h: HWND) -> bool {
    unsafe {
        if h.is_null() || IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
            return false;
        }
        let mut cloak = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4);
        cloak == 0
    }
}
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
pub fn cursor() -> POINT {
    unsafe {
        let mut p = mem::zeroed();
        GetCursorPos(&mut p);
        p
    }
}

pub fn register(proc: WNDPROC) -> bool {
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: proc,
            lpszClassName: CLASS,
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..mem::zeroed()
        };
        RegisterClassW(&wc) != 0
    }
}

// A top-down 32-bit DIB uses BGRA; tiny-skia already premultiplies the alpha.
fn dib(p: &Pixmap) -> HBITMAP {
    unsafe {
        let mut info: BITMAPINFO = mem::zeroed();
        info.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = p.width() as i32;
        info.bmiHeader.biHeight = -(p.height() as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut data = null_mut();
        let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if !bitmap.is_null() {
            let bytes = std::slice::from_raw_parts_mut(data.cast::<u8>(), p.data().len());
            for (dst, src) in bytes
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(p.data().as_chunks::<4>().0)
            {
                dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
            }
        }
        bitmap
    }
}
pub fn icon(pic: &Pixmap) -> HICON {
    unsafe {
        let color = dib(pic);
        let mask = CreateBitmap(pic.width() as i32, pic.height() as i32, 1, 1, null());
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            hbmColor: color,
            hbmMask: mask,
            ..mem::zeroed()
        });
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}
pub struct Layer {
    pub hwnd: HWND,
    shown: bool,
    last: Rect,
    z: HWND,
}
impl Layer {
    pub fn new(title: &str, interactive: bool) -> Self {
        unsafe {
            let flags = WS_EX_LAYERED
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | if interactive { 0 } else { WS_EX_TRANSPARENT };
            let hwnd = CreateWindowExW(
                flags,
                CLASS,
                wide(title).as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(
                !hwnd.is_null(),
                "CreateWindowExW failed: {}",
                GetLastError()
            );
            Self {
                hwnd,
                shown: false,
                last: Rect::default(),
                z: null_mut(),
            }
        }
    }
    pub fn hide(&mut self) {
        if self.shown {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shown = false
        }
    }
    pub fn upload(&mut self, r: Rect, p: &Pixmap, alpha: u8) -> bool {
        unsafe {
            let bm = dib(p);
            if bm.is_null() {
                return false;
            }
            let dc = CreateCompatibleDC(null_mut());
            let old = SelectObject(dc, bm);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &POINT { x: r.x, y: r.y },
                &SIZE { cx: r.w, cy: r.h },
                dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            DeleteDC(dc);
            DeleteObject(bm);
            if ok != 0 {
                self.last = r
            }
            ok != 0
        }
    }
    pub fn place(&mut self, r: Rect, z: HWND) {
        unsafe {
            if IsIconic(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = false;
            }
            // Recheck the real location after Explorer recenters Start. Never use SWP_NOMOVE here.
            if !self.shown
                || z != self.z
                || self.last != r
                || bounds(self.hwnd) != Some(r)
                || IsWindowVisible(self.hwnd) == 0
            {
                self.shown = SetWindowPos(
                    self.hwnd,
                    z,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                ) != 0;
                self.last = r;
                self.z = z;
            }
        }
    }
    // Insert between the overflow host and the next higher window. In particular,
    // a third-party context menu must stay above the frame when focus changes.
    pub fn above(&mut self, target: HWND, r: Rect, render: impl FnOnce() -> Pixmap) {
        unsafe {
            let mut z = GetWindow(target, GW_HWNDPREV);
            if z == self.hwnd {
                z = GetWindow(self.hwnd, GW_HWNDPREV);
            } else {
                self.z = HWND_BOTTOM;
            }
            self.overlay(r, if z.is_null() { HWND_TOPMOST } else { z }, render);
        }
    }
    pub fn overlay(&mut self, r: Rect, z: HWND, render: impl FnOnce() -> Pixmap) {
        if (self.last.w != r.w || self.last.h != r.h) && !self.upload(r, &render(), 255) {
            self.hide();
            return;
        }
        self.place(r, z);
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn higher_than(upper: HWND, lower: HWND) -> bool {
        let mut h = lower;
        for _ in 0..1024 {
            h = unsafe { GetWindow(h, GW_HWNDPREV) };
            if h.is_null() {
                break;
            }
            if h == upper {
                return true;
            }
        }
        false
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn menu_stays_above_tray_frame() {
        assert!(register(Some(DefWindowProcW)));
        let r = Rect::new(-12000, -12000, 23, 23);
        let mut host = Layer::new("Test overflow host", true);
        let mut frame = Layer::new("Test frame", false);
        let mut menu = Layer::new("Test popup", true);
        host.overlay(r, HWND_TOPMOST, crate::draw::logo);
        frame.above(host.hwnd, r, crate::draw::logo);
        menu.overlay(r, HWND_TOPMOST, crate::draw::logo);
        // Simulate the former focus handler raising the frame above the menu.
        unsafe {
            SetWindowPos(
                frame.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        frame.above(host.hwnd, r, crate::draw::logo);
        assert!(higher_than(menu.hwnd, frame.hwnd));
        assert!(higher_than(frame.hwnd, host.hwnd));
    }
}
