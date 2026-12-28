#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio;
mod config;
mod draw;
mod layer;
mod metrics;
mod shell;
mod ui;
mod weather;
fn preview() {
    let mut meter = metrics::Metrics::new();
    let fonts = draw::Fonts::load().unwrap();
    let mut b = tiny_skia::Pixmap::new(412, 456).unwrap();
    let f = weather::Forecast::cached();
    let stats = meter.sample();
    println!("{stats:?}");
    for i in 0..3 {
        let card = fonts.card(
            i,
            config::Rect::new(0, 0, 412, 154),
            stats,
            f.as_ref(),
            false,
        );
        b.draw_pixmap(
            0,
            i as i32 * 151,
            card.as_ref(),
            &Default::default(),
            tiny_skia::Transform::identity(),
            None,
        );
    }
    b.save_png("preview.png").unwrap();
}
fn main() {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        core::w,
        Win32::{
            Foundation::*,
            System::Threading::*,
            UI::{HiDpi::*, WindowsAndMessaging::*},
        },
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let arg = std::env::args().nth(1).unwrap_or_default();
    if arg == "--preview" {
        preview();
        return;
    }
    let message = |s: &str| unsafe {
        MessageBoxW(
            null_mut(),
            layer::wide(s).as_ptr(),
            w!("Neon Tokyo"),
            MB_ICONINFORMATION | MB_OK,
        );
    };
    unsafe {
        let lock = CreateMutexW(null(), 0, w!("Local\\NeonTokyoRustApp"));
        if lock.is_null()
            || GetLastError() == ERROR_ALREADY_EXISTS
            || !FindWindowW(null(), w!("Neon Tokyo Clock")).is_null()
        {
            if !lock.is_null() {
                CloseHandle(lock);
            }
            message("Neon Tokyo уже запущена. Закройте её через значок в трее перед запуском другой версии.");
            return;
        }
        if let Some(fonts) = draw::Fonts::load() {
            if !ui::run(fonts, arg == "--smoke") {
                message("Ошибка создания окон виджетов.");
            }
        } else {
            message("Не удалось загрузить системный шрифт Segoe UI.")
        }
        CloseHandle(lock);
    }
}
