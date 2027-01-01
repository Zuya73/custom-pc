#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod ambient;
use neon_platform::{audio, connections, metrics, radios, wifi};
use neon_settings as config;
mod backdrop;
mod bindings;
mod context_menu;
mod desktop;
mod dock;
mod dock_apps;
mod dock_draw;
mod draw;
mod efficiency;
mod extras;
mod feedback;
mod file_bar;
mod folder_theme;
mod glass;
mod gpu;
mod guides;
mod health;
mod indicators;
mod launch;
mod launcher;
mod layer;
mod lock_art;
mod motion;
mod osd;
mod pacing;
mod switcher;
mod updates;
mod workspace;

mod app;
mod events;
mod notice;
mod overflow;
mod palette;
mod power;
mod search;
mod settings_ui;
mod shelf;
mod shell;
mod tray_guard;
mod tray_icons;
mod visualizer;
mod wallpaper;
mod weather;
mod winkey;
fn preview() {
    let mut meter = metrics::Metrics::new();
    // Prime the counters and start optional CPU telemetry while fonts load.
    // The exported card is a single frame, so it cannot fill in a late sample.
    let mut stats = meter.sample();
    let fonts = draw::Fonts::load().unwrap();
    let mut b = tiny_skia::Pixmap::new(412, 456).unwrap();
    let f = weather::cached();
    for _ in 0..6 {
        std::thread::sleep(std::time::Duration::from_millis(400));
        stats = meter.sample();
        if stats.usage[0].is_some() && !meter.cpu_temperature_pending() {
            break;
        }
    }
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
    let message = |s: &str| unsafe {
        // The installer needs the process to exit immediately on a failed launch.
        if arg == "--update-ready" {
            return;
        }
        MessageBoxW(
            null_mut(),
            layer::wide(s).as_ptr(),
            w!("Neon Tokyo"),
            MB_ICONINFORMATION | MB_OK,
        );
    };
    if arg == "--settings" {
        unsafe {
            let clock = FindWindowW(layer::CLASS, w!("Neon Tokyo Rust · Часы"));
            if !clock.is_null() {
                PostMessageW(clock, events::OPEN_CENTER, 0, 0);
                return;
            }
        }
    }
    if matches!(arg.as_str(), "--stock" | "--custom") {
        let custom = arg == "--custom";
        unsafe {
            let clock = FindWindowW(layer::CLASS, w!("Neon Tokyo Rust · Часы"));
            if !clock.is_null() {
                if PostMessageW(clock, events::SWITCH_PANEL, usize::from(custom), 0) == 0 {
                    std::process::exit(1)
                }
                return;
            }
        }
        let Ok((mut file, mut cfg)) = config::SettingsFile::open(layer::area(), layer::work_for)
        else {
            message("Не удалось прочитать settings.json. Файл сохранён без изменений.");
            std::process::exit(1)
        };
        cfg.panel_mode = if custom {
            config::PanelMode::Custom
        } else {
            config::PanelMode::Stock
        };
        if file.save(&cfg).is_err() {
            message("Не удалось сохранить режим панели. Проверьте доступ к settings.json.");
            std::process::exit(1)
        }
        if !custom {
            return;
        }
    }
    if arg == "--stop" {
        // Use the ordinary close path so Explorer gets its previous region back.
        unsafe {
            let clock = FindWindowW(layer::CLASS, w!("Neon Tokyo Rust · Часы"));
            if !clock.is_null() && PostMessageW(clock, WM_CLOSE, 0, 0) == 0 {
                std::process::exit(1);
            }
        }
        return;
    }
    if arg == "--preview" {
        preview();
        return;
    }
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
        if !app::run(arg == "--smoke") {
            message("Не удалось загрузить шрифты Segoe UI или создать окна Neon.");
        }
        CloseHandle(lock);
    }
    updates::after_exit();
}
