use super::*;
use windows_sys::Win32::Graphics::Dwm::*;

/// DWM composites the live window. No capture, pixels or thumbnail files.
pub struct Preview {
    host: HWND,
    thumbnail: isize,
}
impl Preview {
    pub fn new() -> Self {
        Self {
            host: null_mut(),
            thumbnail: 0,
        }
    }
    pub fn hide(&mut self) {
        unsafe {
            if self.thumbnail != 0 {
                DwmUnregisterThumbnail(self.thumbnail);
                self.thumbnail = 0;
            }
            if !self.host.is_null() {
                ShowWindow(self.host, SW_HIDE);
            }
        }
    }
    pub fn show(&mut self, source: HWND, x: i32, bottom: i32, bar_height: i32) -> bool {
        self.hide();
        unsafe {
            if self.host.is_null() {
                self.host = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                    w!("STATIC"),
                    w!("Neon · Эскиз"),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                );
            }
            if self.host.is_null()
                || DwmRegisterThumbnail(self.host, source, &mut self.thumbnail) < 0
            {
                return false;
            }
            let mut size: SIZE = std::mem::zeroed();
            if DwmQueryThumbnailSourceSize(self.thumbnail, &mut size) < 0
                || size.cx < 2
                || size.cy < 2
            {
                self.hide();
                return false;
            }
            let dpi = bar_height as f32 / 48.;
            let scale = (276. * dpi / size.cx as f32)
                .min(160. * dpi / size.cy as f32)
                .min(1.);
            let width = (size.cx as f32 * scale).round() as i32;
            let height = (size.cy as f32 * scale).round() as i32;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
                opacity: 255,
                fVisible: 1,
                ..std::mem::zeroed()
            };
            if DwmUpdateThumbnailProperties(self.thumbnail, &props) < 0 {
                self.hide();
                return false;
            }
            SetWindowPos(
                self.host,
                HWND_TOPMOST,
                {
                    let a = work_for(Rect::new(x, bottom, 1, 1));
                    (x - width / 2).clamp(a.x + 8, (a.right() - width - 8).max(a.x + 8))
                },
                bottom - height,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) != 0
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.hide();
        if !self.host.is_null() {
            unsafe {
                DestroyWindow(self.host);
            }
        }
    }
}

#[test]
#[ignore = "requires desktop composition by DWM"]
fn thumbnail_lifecycle() {
    let _ = register(Some(DefWindowProcW));
    let mut source = Layer::new("Neon · Test", false);
    let r = Rect::new(-900, -900, 108, 76);
    assert!(source.upload(r, &Pixmap::new(108, 76).unwrap(), 255));
    source.place(r, HWND_BOTTOM);
    let mut preview = Preview::new();
    assert!(preview.show(source.hwnd, 240, -300, 48));
    assert_ne!(preview.thumbnail, 0);
    preview.hide();
    assert_eq!(preview.thumbnail, 0);
    assert!(!visible(preview.host));
    source.hide();
}
