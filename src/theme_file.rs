//! Portable themes contain only appearance fields.
use crate::config::Settings;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::Read,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::HWND,
        UI::{Controls::Dialogs::*, Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

const MAX_BYTES: u64 = 16_384;
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Theme {
    version: u8,
    accent: u8,
    custom_color: [u8; 3],
    radius: u8,
    card_opacity: u8,
    acrylic: bool,
    spectrum_style: u8,
    spectrum_height: u8,
    spectrum_opacity: u8,
}
impl Theme {
    fn from_settings(s: &Settings) -> Self {
        Self {
            version: 1,
            accent: s.accent,
            custom_color: s.custom_color,
            radius: s.radius,
            card_opacity: s.card_opacity,
            acrylic: s.acrylic,
            spectrum_style: s.spectrum_style,
            spectrum_height: s.spectrum_height,
            spectrum_opacity: s.spectrum_opacity,
        }
    }
    fn parse(reader: impl Read) -> Option<Self> {
        let mut bytes = Vec::new();
        reader.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_BYTES {
            return None;
        }
        let t: Self = serde_json::from_slice(&bytes).ok()?;
        (t.version == 1
            && (t.accent as usize) < crate::palette::THEMES.len()
            && t.radius <= 32
            && (40..=100).contains(&t.card_opacity)
            && t.spectrum_style <= 4
            && (30..=100).contains(&t.spectrum_height)
            && (20..=100).contains(&t.spectrum_opacity))
        .then_some(t)
    }
    pub(super) fn apply(self, s: &mut Settings) {
        s.accent = self.accent;
        s.custom_color = self.custom_color;
        s.radius = self.radius;
        s.card_opacity = self.card_opacity;
        s.acrylic = self.acrylic;
        s.spectrum_style = self.spectrum_style;
        s.spectrum_height = self.spectrum_height;
        s.spectrum_opacity = self.spectrum_opacity;
    }
}
pub(super) enum Reply {
    Bind(String),
    Game(String, Option<crate::config::GameOptions>),
    Color([u8; 3]),
    Import(Theme),
    Status(&'static str),
}
pub(super) enum Request {
    Bind,
    Game(Option<crate::config::GameOptions>),
    Color,
    Export,
    Import,
}

fn choose_color(owner: HWND, [r, g, b]: [u8; 3]) -> Reply {
    let mut custom = [0x00ffffffu32; 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: u32::from_le_bytes([r, g, b, 0]),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { ChooseColorW(&mut dialog) } == 0 {
        return Reply::Status("Выбор цвета отменён");
    }
    let [r, g, b, _] = dialog.rgbResult.to_le_bytes();
    Reply::Color([r, g, b])
}
fn choose_path(owner: HWND, save: bool, app: bool) -> Result<PathBuf, &'static str> {
    let mut buf = vec![0u16; 32768];
    let filter = crate::layer::wide(if app {
        "Приложения (*.exe)\0*.exe\0"
    } else {
        "Тема Neon Tokyo (*.json)\0*.json\0"
    });
    if save {
        let suggested = crate::layer::wide("Neon Tokyo.json");
        buf[..suggested.len()].copy_from_slice(&suggested);
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: if app { w!("exe") } else { w!("json") },
        lpstrTitle: if app {
            w!("Выберите приложение (.exe) без запуска")
        } else if save {
            w!("Экспорт темы Neon Tokyo")
        } else {
            w!("Импорт темы Neon Tokyo")
        },
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..unsafe { std::mem::zeroed() }
    };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if ok == 0 {
        return Err(if unsafe { CommDlgExtendedError() } == 0 {
            "Операция отменена"
        } else {
            "Не удалось открыть окно выбора файла"
        });
    }
    let n = buf
        .iter()
        .position(|v| *v == 0)
        .ok_or("Слишком длинный путь")?;
    let path = PathBuf::from(OsString::from_wide(&buf[..n]));
    if app {
        return if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            Ok(path)
        } else {
            Err("Выберите приложение .exe")
        };
    }
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err("Выберите файл .json");
    }
    Ok(path)
}
fn run(owner: HWND, request: Request, t: Theme) -> Reply {
    if matches!(request, Request::Color) {
        return choose_color(owner, t.custom_color);
    }
    let save = matches!(request, Request::Export);
    let app = matches!(request, Request::Bind | Request::Game(_));
    let path = match choose_path(owner, save, app) {
        Ok(v) => v,
        Err(e) => return Reply::Status(e),
    };
    if let Request::Game(options) = request {
        return Reply::Game(path.to_string_lossy().into_owned(), options);
    }
    if app {
        return Reply::Bind(path.to_string_lossy().into_owned());
    }
    if save {
        if path
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .is_some_and(|p| Some(p) == crate::config::folder().canonicalize().ok())
        {
            return Reply::Status("Сохраните тему вне папки данных Neon");
        }
        let Ok(bytes) = serde_json::to_vec_pretty(&t) else {
            return Reply::Status("Ошибка создания темы");
        };
        return Reply::Status(if fs::write(path, bytes).is_ok() {
            "Тема экспортирована"
        } else {
            "Не удалось записать файл"
        });
    }
    File::open(path)
        .ok()
        .and_then(Theme::parse)
        .map(Reply::Import)
        .unwrap_or(Reply::Status("Файл недоступен или формат темы неверен"))
}
pub(super) fn start(owner: HWND, request: Request, cfg: &Settings) -> Receiver<Reply> {
    let t = Theme::from_settings(cfg);
    let owner = owner as usize;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        let result = run(owner as HWND, request, t);
        if initialized {
            unsafe { CoUninitialize() }
        }
        let _ = tx.send(result);
    });
    rx
}
pub(super) fn releases(owner: HWND) -> bool {
    unsafe {
        ShellExecuteW(
            owner,
            w!("open"),
            w!("https://github.com/Zuya73/custom-pc/releases"),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_is_strict_and_keeps_nonvisual_state() {
        let mut cfg = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
        cfg.auto_update = true;
        cfg.set_game("C:/private/game.exe", Some(cfg.game_defaults()));
        cfg.custom_color = [32, 212, 116];
        let t = Theme::from_settings(&cfg);
        let mut json = serde_json::to_value(t).unwrap();
        assert!(json.get("auto_update").is_none());
        assert!(json.get("game_profiles").is_none());
        assert!(!json.to_string().contains("private"));
        let parse = |v: &serde_json::Value| Theme::parse(serde_json::to_vec(v).unwrap().as_slice());
        let read = parse(&json).unwrap();
        assert_eq!(t, read);
        cfg.auto_update = false;
        cfg.radius = 2;
        read.apply(&mut cfg);
        assert_eq!(cfg.radius, t.radius);
        assert_eq!(cfg.game_profiles.len(), 1);
        assert!(!cfg.auto_update);
        json["auto_update"] = true.into();
        assert!(parse(&json).is_none());
        json.as_object_mut().unwrap().remove("auto_update");
        json["accent"] = 200.into();
        assert!(parse(&json).is_none());
        assert!(Theme::parse(std::io::repeat(32)).is_none());
    }
}
