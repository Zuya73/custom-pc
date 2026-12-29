use crate::{config::Rect, layer::CLASS};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    UI::{Controls::MARGINS, WindowsAndMessaging::*},
};
#[derive(Default)]
pub struct Glass {
    window: HWND,
    failed: bool,
    rect: Option<Rect>,
}
impl Glass {
    pub fn available(&mut self) -> bool {
        unsafe {
            if self.failed {
                return false;
            }
            if !self.window.is_null() {
                if IsWindow(self.window) != 0 {
                    return true;
                }
                self.window = null_mut();
                self.rect = None;
            }
            let h = CreateWindowExW(
                WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                CLASS,
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            // Request the dark material before the first composition, even on a light Windows theme.
            let dark = 1i32;
            let mode = DWMSBT_TRANSIENTWINDOW;
            if h.is_null()
                || DwmSetWindowAttribute(
                    h,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&dark as *const i32).cast(),
                    4,
                ) < 0
                || DwmExtendFrameIntoClientArea(h, &margins) < 0
                || DwmSetWindowAttribute(
                    h,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    (&mode as *const i32).cast(),
                    4,
                ) < 0
            {
                if !h.is_null() {
                    DestroyWindow(h);
                }
                self.failed = true;
                return false;
            }
            // Suppress the native second outline. The launcher owns the
            // gradient stroke; Windows still supplies its acrylic backdrop.
            let no_border = 0xffff_fffeu32;
            DwmSetWindowAttribute(
                h,
                DWMWA_BORDER_COLOR as u32,
                (&no_border as *const u32).cast(),
                4,
            );
            let corner = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                h,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&corner as *const i32).cast(),
                4,
            );
            self.window = h;
            true
        }
    }
    pub fn show(&mut self, menu: HWND, r: Rect, on: bool) {
        if !on || !self.available() {
            self.hide();
            return;
        }
        let scale = (r.w as f32 / crate::launcher::W as f32).clamp(1., 2.);
        let inset = (((crate::palette::radius(23.) * 0.35).max(5.) * scale).round() as i32)
            .min(r.w.min(r.h) / 3);
        let backdrop = Rect::new(r.x + inset, r.y + inset, r.w - 2 * inset, r.h - 2 * inset);
        if self.rect != Some(backdrop)
            || unsafe {
                IsWindowVisible(self.window) == 0 || GetWindow(menu, GW_HWNDNEXT) != self.window
            }
        {
            unsafe {
                if SetWindowPos(
                    self.window,
                    menu,
                    backdrop.x,
                    backdrop.y,
                    backdrop.w,
                    backdrop.h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                ) == 0
                {
                    self.hide();
                    return;
                }
            }
            self.rect = Some(backdrop)
        }
    }
    pub fn hide(&mut self) {
        if self.rect.take().is_some() {
            unsafe {
                ShowWindow(self.window, SW_HIDE);
            }
        }
    }
}
impl Drop for Glass {
    fn drop(&mut self) {
        if !self.window.is_null() {
            unsafe {
                DestroyWindow(self.window);
            }
        }
    }
}

#[test]
#[ignore = "interactive Windows DWM"]
fn backdrop_lifecycle() {
    use crate::layer::*;
    let _ = register(Some(DefWindowProcW));
    let mut menu = Layer::new("Neon · Test backdrop", true);
    let r = Rect::new(-12000, -12000, 140, 110);
    menu.overlay(r, HWND_TOPMOST, || {
        tiny_skia::Pixmap::new(140, 110).unwrap()
    });
    let mut g = Glass::default();
    if !g.available() {
        println!("Backdrop unsupported");
        return;
    }
    g.show(menu.hwnd, r, true);
    assert!(visible(g.window));
    let mut dark = 0i32;
    assert!(
        unsafe {
            DwmGetWindowAttribute(
                g.window,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&mut dark as *mut i32).cast(),
                4,
            )
        } >= 0
    );
    assert_ne!(dark, 0);
    assert_eq!(bounds(g.window), Some(Rect::new(-11992, -11992, 124, 94)));
    g.show(menu.hwnd, r, false);
    assert!(!visible(g.window));
    println!("Backdrop supported and lifecycle verified");
}
