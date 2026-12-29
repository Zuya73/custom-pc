//! DirectComposition keeps the frequent spectrum frames off the UI thread.
//! A one-slot channel bounds latency. The existing software renderer is used
//! until the first GPU commit and whenever the device is unavailable.
use crate::{
    audio::Levels,
    config::{Rect, Settings},
    draw::Ink,
};
use std::{
    ptr::null_mut,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{sync_channel, SyncSender, TrySendError},
        Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, Result},
    Win32::{
        Foundation::{HMODULE, HWND, POINT},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
    },
};
use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::*};
struct Frame {
    geometry: crate::visualizer::Geometry,
    levels: Levels,
    palette: [Ink; 5],
    gain: f32,
    height: f32,
    alpha: f32,
    phase: f32,
    mode: u8,
}
impl Frame {
    fn new(levels: &Levels, c: &Settings, phase: f32, alpha: u8) -> Self {
        Self {
            geometry: crate::visualizer::Geometry::new(c),
            levels: *levels,
            palette: crate::visualizer::stops(c, phase, levels),
            gain: c.sensitivity.clamp(50, 200) as f32 / 100.,
            height: 0.46 * c.spectrum_height.clamp(30, 100) as f32,
            alpha: alpha as f32 / 255.,
            phase: if c.animations { phase } else { 0. },
            mode: crate::visualizer::mode(c),
        }
    }
    unsafe fn paint(&self, ctx: &ID2D1DeviceContext, width: i32, offset: POINT) -> Result<()> {
        ctx.SetDpi(96., 96.);
        let blank = D2D1_COLOR_F::default();
        ctx.Clear(Some(&blank));
        let brush = ctx.CreateSolidColorBrush(&blank, None)?;
        let (half, margin, step, radius) = self.geometry.layout(width);
        let count = if self.mode == 2 { half * 2 } else { half };
        let last = self.levels.len() - 1;
        let sample = |i: usize| {
            (self.levels[i.saturating_sub(1)]
                + 2. * self.levels[i]
                + self.levels[(i + 1).min(last)])
                * 0.25
        };
        let bass = crate::visualizer::bass_peak(&self.levels);
        let mut previous = 0.;
        for i in 0..count {
            let u = (i as f32 + 0.5) / count as f32;
            let pos = u * last as f32;
            let a = pos as usize;
            let v = sample(a) + (sample((a + 1).min(last)) - sample(a)) * pos.fract();
            let edge = ((1. - u) * 16.).min(1.)
                * if self.mode == 2 {
                    (u * 16.).min(1.)
                } else {
                    1.
                };
            let height = 1. + self.height * (v * self.gain).clamp(0., 1.).powf(0.82) * edge;
            let height = crate::visualizer::shape(self.mode, height, bass, u, self.phase);
            let t = u * 4.;
            let j = t as usize;
            let color = |k: usize| {
                (self.palette[j][k] as f32 * (1. - t.fract())
                    + self.palette[j + 1][k] as f32 * t.fract())
                    / 255.
            };
            let ink = D2D1_COLOR_F {
                r: color(0),
                g: color(1),
                b: color(2),
                a: self.alpha,
            };
            let x = margin + (if self.mode == 2 { i } else { half + i }) * step + step / 2;
            let draw = |center: i32, y: f32, h: f32, r: f32, opacity: f32| {
                let x = (offset.x + center) as f32;
                let y = offset.y as f32 + y;
                brush.SetColor(&D2D1_COLOR_F {
                    a: opacity * ink.a,
                    ..ink
                });
                let rect = D2D_RECT_F {
                    left: x - r,
                    top: y - r,
                    right: x + r,
                    bottom: y + h + r,
                };
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect,
                        radiusX: r,
                        radiusY: r,
                    },
                    &brush,
                );
            };
            for side in [x, width - x]
                .into_iter()
                .take(if self.mode == 2 { 1 } else { 2 })
            {
                if self.mode == 5 {
                    let rx = radius.ceil();
                    let cx = (side + offset.x) as f32;
                    for k in 0..10 {
                        let Some(alpha) = crate::visualizer::segment(height, k) else {
                            break;
                        };
                        let y = (offset.y + 50 - k * 5) as f32;
                        brush.SetColor(&D2D1_COLOR_F {
                            a: alpha * ink.a,
                            ..ink
                        });
                        ctx.FillRectangle(
                            &D2D_RECT_F {
                                left: cx - rx,
                                top: y - 3.,
                                right: cx + rx,
                                bottom: y,
                            },
                            &brush,
                        );
                    }
                } else if matches!(self.mode, 1 | 4) {
                    let left = if side < width / 2 { -1. } else { 1. };
                    let px = (offset.x + side) as f32;
                    let baseline = offset.y as f32 + 51.;
                    let prior = if i == 0 { height } else { previous };
                    let start = D2D_POINT_2F {
                        x: px - left * if i == 0 { 3. } else { 6. },
                        y: baseline - prior,
                    };
                    let end = D2D_POINT_2F {
                        x: px,
                        y: baseline - height,
                    };
                    if self.mode == 4 {
                        let strand = 0.55 + 0.30 * (side as f32 * 0.055 + self.phase * 1.8).sin();
                        draw(
                            side,
                            51. - height + 2.,
                            (height - 4.).max(0.),
                            2.9,
                            strand * 0.32,
                        );
                        draw(
                            side,
                            51. - height * 0.65,
                            (height * 0.65 - 2.).max(0.),
                            2.2,
                            strand * 0.6,
                        );
                    }
                    for (size, opacity) in [(8., 0.09), (4., 0.28), (1.8, 0.98)] {
                        brush.SetColor(&D2D1_COLOR_F {
                            a: opacity * ink.a,
                            ..ink
                        });
                        ctx.DrawLine(start, end, &brush, size, None);
                    }
                    draw(side, 51. - height, 0., 0.95, 0.97);
                } else if self.mode == 3 {
                    for k in 0..3 {
                        let p = (self.phase * 0.55 + (i * 37 % 97) as f32 / 97. + k as f32 / 3.)
                            .fract();
                        draw(side, 51. - height * p, 0., 1.45, 1. - 0.68 * p);
                    }
                } else {
                    let shift = (radius - 2.).max(0.).min(height * 0.5);
                    draw(
                        side,
                        51. - height + shift,
                        height - 2. * shift,
                        radius + 1.,
                        0.12,
                    );
                    draw(
                        side,
                        51. - height + shift,
                        height - 2. * shift,
                        radius,
                        0.94,
                    );
                }
            }
            previous = height;
        }
        Ok(())
    }
}
unsafe fn run(
    handle: usize,
    width: i32,
    rx: std::sync::mpsc::Receiver<Frame>,
    status: &AtomicU8,
) -> Result<()> {
    let mut gfx = None;
    D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        HMODULE::default(),
        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&mut gfx),
        None,
        None,
    )?;
    let dxgi: IDXGIDevice = gfx.ok_or_else(windows::core::Error::from_win32)?.cast()?;
    let device = D2D1CreateDevice(&dxgi, None)?;
    let comp: IDCompositionDesktopDevice = DCompositionCreateDevice2(&device)?;
    let target = comp.CreateTargetForHwnd(HWND(handle as _), true)?;
    let visual = comp.CreateVisual()?;
    let surface = comp.CreateSurface(
        width as u32,
        54,
        DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_ALPHA_MODE_PREMULTIPLIED,
    )?;
    visual.SetContent(&surface)?;
    target.SetRoot(&visual)?;
    for frame in rx {
        let mut offset = POINT::default();
        let ctx: ID2D1DeviceContext = surface.BeginDraw(None, &mut offset)?;
        let result = frame.paint(&ctx, width, offset);
        drop(ctx);
        surface.EndDraw()?;
        result?;
        comp.Commit()?;
        status.store(1, Ordering::Release);
    }
    Ok(())
}
struct Host {
    hwnd: windows_sys::Win32::Foundation::HWND,
    width: i32,
    tx: SyncSender<Frame>,
    state: Arc<AtomicU8>,
    pos: Option<Rect>,
}
impl Host {
    fn new(width: i32) -> Option<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Neon · Direct2D"),
                WS_POPUP,
                0,
                0,
                width,
                54,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let (tx, rx) = sync_channel(1);
        let state = Arc::new(AtomicU8::new(0));
        let host = Self {
            hwnd,
            width,
            tx,
            state: state.clone(),
            pos: None,
        };
        let handle = hwnd as usize;
        std::thread::Builder::new()
            .name("Neon Direct2D".into())
            .spawn(move || unsafe {
                if run(handle, width, rx, &state).is_err() {
                    state.store(2, Ordering::Release);
                }
            })
            .ok()?;
        Some(host)
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
#[derive(Default)]
pub struct Spectrum {
    host: Option<Host>,
    retry: Option<Instant>,
    hidden: Option<Instant>,
}
impl Spectrum {
    pub fn owns(&self, h: windows_sys::Win32::Foundation::HWND) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| host.pos.is_some() && host.hwnd == h)
    }
    pub fn hide(&mut self) {
        if let Some(host) = &mut self.host {
            if host.pos.take().is_some() {
                unsafe {
                    ShowWindow(host.hwnd, SW_HIDE);
                }
            }
            if self.hidden.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(8) {
                self.host = None;
            }
        }
    }
    pub fn render(
        &mut self,
        r: Rect,
        levels: &Levels,
        cfg: &Settings,
        phase: f32,
        alpha: u8,
    ) -> bool {
        if cfg.spectrum_style > 4 || self.retry.is_some_and(|t| t > Instant::now()) {
            self.hide();
            return false;
        }
        if self.host.as_ref().is_none_or(|h| h.width != r.w) {
            self.host = Host::new(r.w);
        }
        let Some(h) = &mut self.host else {
            self.retry = Some(Instant::now() + Duration::from_secs(60));
            return false;
        };
        let status = h.state.load(Ordering::Acquire);
        if status == 2
            || matches!(
                h.tx.try_send(Frame::new(levels, cfg, phase, alpha)),
                Err(TrySendError::Disconnected(_))
            )
        {
            self.host = None;
            self.retry = Some(Instant::now() + Duration::from_secs(60));
            return false;
        }
        self.hidden = None;
        if status == 0 {
            return false;
        }
        if h.pos != Some(r) {
            if unsafe {
                SetWindowPos(
                    h.hwnd,
                    HWND_BOTTOM,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                )
            } == 0
            {
                return false;
            }
            h.pos = Some(r);
        }
        true
    }
}
#[test]
#[ignore = "test DirectComposition on the current GPU using an offscreen surface"]
fn hardware_frames() {
    let mut renderer = Spectrum::default();
    let r = Rect::new(-30000, -30000, 2560, 54);
    let mut cfg = Settings::new(Rect::new(0, 0, 2560, 1440));
    let t = Instant::now();
    let bands = [0.6; crate::audio::BANDS];
    while !renderer.render(r, &bands, &cfg, 0., 255) {
        if renderer.retry.is_some() {
            println!("No supported hardware renderer, software fallback");
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(8));
    }
    println!("hardware composition ready in {:?}", t.elapsed());
    for mode in 0..=5 {
        cfg.eq_dashboard = mode == 5;
        cfg.spectrum_style = mode.min(4);
        for i in 0..10 {
            assert!(renderer.render(r, &bands, &cfg, i as f32 / 60., 200));
            std::thread::sleep(Duration::from_millis(7));
        }
    }
    renderer.hide();
    assert!(renderer.host.unwrap().pos.is_none());
}
