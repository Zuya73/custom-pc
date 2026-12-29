use super::*;
use windows_sys::Win32::Graphics::Dwm::*;

/// DWM composites the live window. No capture, pixels or thumbnail files.
pub struct Preview {
    host: HWND,
    source: HWND,
    anchor: (i32, i32, i32),
    rect: Rect,
    opened: Option<Instant>,
    thumbnail: isize,
}
impl Preview {
    pub fn new() -> Self {
        Self {
            host: null_mut(),
            source: null_mut(),
            rect: Rect::default(),
            anchor: (0, 0, 0),
            opened: None,
            thumbnail: 0,
        }
    }
    pub fn owns(&self, h: HWND) -> bool {
        !h.is_null() && self.host == h && self.thumbnail != 0
    }
    pub fn passive(&mut self) {
        if !self.host.is_null() {
            unsafe {
                let style = GetWindowLongPtrW(self.host, GWL_EXSTYLE);
                SetWindowLongPtrW(self.host, GWL_EXSTYLE, style | WS_EX_TRANSPARENT as isize);
                // Alt+Tab is display-only. The Windows caption controls are not actions.
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(self.host, 0);
                if self.thumbnail != 0 {
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_SOURCECLIENTAREAONLY,
                        fSourceClientAreaOnly: 1,
                        ..std::mem::zeroed()
                    };
                    DwmUpdateThumbnailProperties(self.thumbnail, &props);
                }
            }
        }
    }
    pub fn source(&self) -> HWND {
        self.source
    }
    pub fn tracks(&self, p: POINT, bar: Rect) -> bool {
        if self.thumbnail == 0 {
            return false;
        }
        let r = self.rect;
        p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < bar.y
    }
    pub fn cycle(&mut self, app: &dock_apps::App, back: bool) {
        if let Some(next) = app.preview_neighbor(self.source, back) {
            let (x, y, h) = self.anchor;
            self.show(next, x, y, h);
        }
    }
    pub fn animate(&mut self) -> bool {
        let Some(t) = self.opened else { return false };
        let u = (t.elapsed().as_secs_f32() / 0.15).min(1.);
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_OPACITY,
            opacity: (255. - 215. * (1. - u).powi(3)) as u8,
            ..unsafe { std::mem::zeroed() }
        };
        unsafe {
            DwmUpdateThumbnailProperties(self.thumbnail, &props);
        }
        if u >= 1. {
            self.opened = None;
        }
        self.opened.is_some()
    }
    pub fn hide(&mut self) {
        self.source = null_mut();
        self.opened = None;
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
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    CLASS,
                    w!("Neon · Эскиз"),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null()),
                    null(),
                );
            }
            if self.host.is_null()
                || DwmRegisterThumbnail(self.host, source, &mut self.thumbnail) < 0
            {
                return false;
            }
            SetWindowLongPtrW(self.host, GWLP_USERDATA, 1);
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
                opacity: if crate::ui::animations_enabled() {
                    40
                } else {
                    255
                },
                fVisible: 1,
                ..std::mem::zeroed()
            };
            if DwmUpdateThumbnailProperties(self.thumbnail, &props) < 0 {
                self.hide();
                return false;
            }
            let shown = SetWindowPos(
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
            ) != 0;
            if !shown {
                self.hide();
                return false;
            }
            self.anchor = (x, bottom, bar_height);
            self.source = source;
            self.rect = bounds(self.host).unwrap_or_default();
            self.opened = crate::ui::animations_enabled().then(Instant::now);
            true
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
    preview.passive();
    assert_eq!(
        unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(preview.host) },
        0
    );
    preview.hide();
    assert_eq!(preview.thumbnail, 0);
    assert!(!visible(preview.host));
    source.hide();
}
