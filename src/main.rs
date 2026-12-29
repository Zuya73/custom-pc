#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod ambient;
mod audio;
mod backdrop;
mod bindings;
mod config;
mod connections;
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
mod island;
mod launcher;
mod layer;
mod link;
mod lock_art;
mod metrics;
mod motion;
mod music;
mod osd;
mod pacing;
mod radios;
mod switcher;
mod updates;
mod wifi;
mod workspace;

mod notice;
mod overflow;
mod palette;
mod player;
mod search;
mod settings_ui;
mod shelf;
mod shell;
mod tray_guard;
mod tray_icons;
mod ui;
mod visualizer;
mod weather;
mod winkey;
fn preview() {
    let mut meter = metrics::Metrics::new();
    let fonts = draw::Fonts::load().unwrap();
    let mut b = tiny_skia::Pixmap::new(412, 607).unwrap();
    let f = weather::Forecast::cached();
    let wait = 2;
    let mut stats = metrics::Snapshot::default();
    for _ in 0..wait {
        std::thread::sleep(std::time::Duration::from_millis(550));
        stats = meter.sample();
        if stats.cpu_c.is_some() {
            break;
        }
    }
    println!("{stats:?}");
    let mut m = music::Music::new();
    m.tick();
    for i in 0..4 {
        let card = if i == 3 {
            fonts.player(config::Rect::new(0, 0, 412, 154), &m.track)
        } else {
            fonts.card(
                i,
                config::Rect::new(0, 0, 412, 154),
                stats,
                f.as_ref(),
                false,
            )
        };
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
    if updates::handle_update() {
        return;
    }
    let arg = std::env::args().nth(1).unwrap_or_default();
    if arg == "--settings" {
        unsafe {
            let clock = FindWindowW(layer::CLASS, w!("Neon Tokyo Rust · Часы"));
            if !clock.is_null() {
                PostMessageW(clock, ui::OPEN_CENTER, 0, 0);
                return;
            }
        }
    }
    if matches!(arg.as_str(), "--stock" | "--custom") {
        let custom = arg == "--custom";
        unsafe {
            let clock = FindWindowW(layer::CLASS, w!("Neon Tokyo Rust · Часы"));
            if !clock.is_null() {
                if PostMessageW(clock, ui::SWITCH_PANEL, usize::from(custom), 0) == 0 {
                    std::process::exit(1)
                }
                return;
            }
        }
        let mut cfg = config::Settings::load_desktop(layer::area());
        cfg.panel_mode = if custom {
            config::PanelMode::Custom
        } else {
            config::PanelMode::Stock
        };
        if cfg.save().is_err() {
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
        if !ui::run(arg == "--smoke") {
            message("Не удалось загрузить шрифты Segoe UI или создать окна Neon.");
        }
        CloseHandle(lock);
    }
}
