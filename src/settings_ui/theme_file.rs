//! Portable themes contain only appearance fields.
use super::composition::Layout;
use crate::config::{Rect, Settings};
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

const MAX_BYTES: u64 = 65_536;
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Theme {
    version: u8,
    #[serde(default)]
    design: Option<Box<super::composition::Design>>,
    #[serde(default)]
    advanced: Option<Advanced>,
    accent: u8,
    custom_color: [u8; 3],
    radius: u8,
    card_opacity: u8,
    acrylic: bool,
    spectrum_style: u8,
    spectrum_height: u8,
    spectrum_opacity: u8,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Advanced {
    theme_colors: [[u8; 3]; 3],
    theme_override: bool,
    theme_surface: [u8; 3],
    theme_text: [u8; 3],
    theme_shadow: u8,
    theme_edge: bool,
    theme_flow: bool,
    spectrum_count: u16,
    spectrum_width: u8,
    spectrum_gap: u8,
    spectrum_color: bool,
    spectrum_rgb: [u8; 3],
}
impl Theme {
    fn from_settings(s: &Settings) -> Self {
        Self {
            version: 3,
            design: Some(Box::new(super::composition::Design::capture(s))),
            advanced: Some(Advanced {
                theme_colors: s.theme_colors,
                theme_override: s.theme_override,
                theme_surface: s.theme_surface,
                theme_text: s.theme_text,
                theme_shadow: s.theme_shadow,
                theme_edge: s.theme_edge,
                theme_flow: s.theme_flow,
                spectrum_count: s.spectrum_count,
                spectrum_width: s.spectrum_width,
                spectrum_gap: s.spectrum_gap,
                spectrum_color: s.spectrum_color,
                spectrum_rgb: s.spectrum_rgb,
            }),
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
        let valid = match (t.version, t.advanced) {
            (1, None) => true,
            (2 | 3, Some(a)) => {
                a.theme_shadow <= 100
                    && a.spectrum_count <= 512
                    && a.spectrum_width <= 12
                    && a.spectrum_gap <= 20
            }
            _ => false,
        };
        (valid
            && if t.version == 3 {
                t.design.as_ref().is_some_and(|d| d.valid())
            } else {
                t.design.is_none()
            }
            && (t.accent as usize) < crate::palette::THEMES.len()
            && t.radius <= 32
            && (40..=100).contains(&t.card_opacity)
            && t.spectrum_style <= 4
            && (30..=100).contains(&t.spectrum_height)
            && (20..=100).contains(&t.spectrum_opacity))
        .then_some(t)
    }
    pub(super) fn apply(self, s: &mut Settings) {
        s.gradient.clear();
        if let Some(design) = self.design {
            design.apply(s);
        }
        if let Some(a) = self.advanced {
            s.theme_colors = a.theme_colors;
            s.theme_override = a.theme_override;
            s.theme_surface = a.theme_surface;
            s.theme_text = a.theme_text;
            s.theme_shadow = a.theme_shadow;
            s.theme_edge = a.theme_edge;
            s.theme_flow = a.theme_flow;
            s.spectrum_count = a.spectrum_count;
            s.spectrum_width = a.spectrum_width;
            s.spectrum_gap = a.spectrum_gap;
            s.spectrum_color = a.spectrum_color;
            s.spectrum_rgb = a.spectrum_rgb;
        } else {
            s.theme_override = false;
            s.spectrum_color = false;
        }
        s.accent = self.accent;
        s.custom_color = self.custom_color;
        s.radius = self.radius;
        s.card_opacity = self.card_opacity;
        s.acrylic = self.acrylic;
        s.spectrum_style = self.spectrum_style;
        s.spectrum_height = self.spectrum_height;
        s.spectrum_opacity = self.spectrum_opacity;
        s.retire_cards();
    }
}
pub(super) enum Reply {
    Font(String),
    Paint(u8, [u8; 3]),
    Bind(String),
    Game(String, Option<crate::config::GameOptions>),
    Color([u8; 3]),
    Import(Theme),
    Layout(Box<Layout>),
    Status(&'static str),
}
pub(super) enum Request {
    Font,
    SaveLayout(Rect),
    OpenLayout,
    Bind,
    Game(Option<crate::config::GameOptions>),
    Color,
    Export,
    Import,
}

pub(super) fn choose_color(owner: HWND, [r, g, b]: [u8; 3]) -> Reply {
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
pub(super) fn choose_path(
    owner: HWND,
    save: bool,
    app: bool,
    layout: bool,
    font: bool,
) -> Result<PathBuf, &'static str> {
    select_path(owner, save, app, layout, font, false)
}
pub(super) fn choose_photo(owner: HWND) -> Result<PathBuf, &'static str> {
    select_path(owner, false, false, false, false, true)
}
fn select_path(
    owner: HWND,
    save: bool,
    app: bool,
    layout: bool,
    font: bool,
    photo: bool,
) -> Result<PathBuf, &'static str> {
    let mut buf = vec![0u16; 32768];
    let filter = crate::layer::wide(if photo {
        "Фото (*.jpg, *.png, *.webp)\0*.jpg;*.jpeg;*.png;*.webp\0"
    } else if font {
        "TrueType (*.ttf)\0*.ttf\0"
    } else if app {
        "Приложения (*.exe)\0*.exe\0"
    } else {
        "Neon Tokyo (*.json)\0*.json\0"
    });
    if save {
        let suggested = crate::layer::wide(if layout {
            "Neon Tokyo Layout.json"
        } else {
            "Neon Tokyo.json"
        });
        buf[..suggested.len()].copy_from_slice(&suggested);
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: if photo {
            w!("jpg")
        } else if font {
            w!("ttf")
        } else if app {
            w!("exe")
        } else {
            w!("json")
        },
        lpstrTitle: if photo {
            w!("Добавить фото в библиотеку Neon")
        } else if font {
            w!("Шрифт Neon Tokyo (.ttf)")
        } else if app {
            w!("Выберите приложение (.exe) без запуска")
        } else if layout && save {
            w!("Экспорт композиции Neon Tokyo")
        } else if layout {
            w!("Импорт композиции Neon Tokyo")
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
    if font {
        if n < 4
            || buf[1] != 58
            || buf[2] != 92
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ttf"))
        {
            return Err("Выберите локальный файл .ttf");
        }
        let root = [buf[0], 58, 92, 0];
        if !matches!(
            unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) },
            2 | 3 | 6
        ) || !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 16 * 1024 * 1024)
        {
            return Err("Нужен локальный шрифт .ttf до 16 МБ");
        }
        return Ok(path);
    }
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
fn run(owner: HWND, request: Request, t: Theme, layout: Option<Layout>) -> Reply {
    if matches!(request, Request::Color) {
        return choose_color(owner, t.custom_color);
    }
    let save = matches!(request, Request::Export | Request::SaveLayout(_));
    let app = matches!(request, Request::Bind | Request::Game(_));
    let path = match choose_path(
        owner,
        save,
        app,
        layout.is_some() || matches!(request, Request::OpenLayout),
        matches!(request, Request::Font),
    ) {
        Ok(v) => v,
        Err(e) => return Reply::Status(e),
    };
    if matches!(request, Request::Font) {
        let path = path.to_string_lossy().into_owned();
        if crate::draw::user_font(&path).is_none() {
            return Reply::Status("Нужен шрифт TTF с кириллицей и цифрами");
        }
        return Reply::Font(path);
    }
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
        let encoded = match &layout {
            Some(layout) => serde_json::to_vec_pretty(layout),
            None => serde_json::to_vec_pretty(&t),
        };
        let Ok(bytes) = encoded else {
            return Reply::Status("Ошибка создания темы");
        };
        return Reply::Status(if fs::write(path, bytes).is_ok() {
            if layout.is_some() {
                "Композиция экспортирована"
            } else {
                "Тема экспортирована"
            }
        } else {
            "Не удалось записать файл"
        });
    }
    if matches!(request, Request::OpenLayout) {
        return File::open(path)
            .ok()
            .and_then(Layout::read)
            .map(Reply::Layout)
            .unwrap_or(Reply::Status(
                "Файл недоступен или формат композиции неверен",
            ));
    }
    File::open(path)
        .ok()
        .and_then(Theme::parse)
        .map(Reply::Import)
        .unwrap_or(Reply::Status("Файл недоступен или формат темы неверен"))
}
pub(super) fn start(owner: HWND, request: Request, cfg: &Settings) -> Receiver<Reply> {
    let t = Theme::from_settings(cfg);
    let layout = if let Request::SaveLayout(area) = request {
        Some(Layout::capture(cfg, area))
    } else {
        None
    };
    let owner = owner as usize;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        let result = run(owner as HWND, request, t, layout);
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
        let mut json = serde_json::to_value(&t).unwrap();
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
        let mut legacy = json.clone();
        legacy.as_object_mut().unwrap().remove("design");
        legacy["version"] = 2.into();
        assert!(parse(&legacy).is_some());
        legacy["version"] = 1.into();
        legacy.as_object_mut().unwrap().remove("advanced");
        assert!(parse(&legacy).is_some());
        let mut invalid = json.clone();
        invalid["advanced"]["spectrum_count"] = 513.into();
        assert!(parse(&invalid).is_none());
        json["auto_update"] = true.into();
        assert!(parse(&json).is_none());
        json.as_object_mut().unwrap().remove("auto_update");
        json["accent"] = 200.into();
        assert!(parse(&json).is_none());
        assert!(Theme::parse(std::io::repeat(32)).is_none());
    }
}
