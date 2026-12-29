//! Build the local shortcut index off the UI thread, then stream icon updates.
use super::{Entry, Update};
use crate::{dock_apps, layer::wide};
use std::{
    ffi::OsString,
    fs,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    thread,
};
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL};
pub(super) fn folder(csidl: u32) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let hr = unsafe { SHGetFolderPathW(null_mut(), csidl as i32, null_mut(), 0, buf.as_mut_ptr()) };
    let n = buf.iter().position(|&x| x == 0)?;
    (hr == 0 && n != 0).then(|| PathBuf::from(OsString::from_wide(&buf[..n])))
}
fn scan(dir: &Path, depth: u8, out: &mut Vec<Entry>) {
    let Ok(items) = fs::read_dir(dir) else { return };
    for f in items.flatten() {
        let Ok(meta) = f.metadata() else { continue };
        if meta.file_attributes() & 0x406 != 0 {
            continue;
        } // skip hidden/system files and reparse points
        let path = f.path();
        if meta.is_dir() {
            if depth < 8
                && !path
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("Startup"))
            {
                scan(&path, depth + 1, out);
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "lnk" | "appref-ms" | "exe") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let folded = name.to_lowercase();
        if folded.starts_with("uninstall") || folded.starts_with("удалить ") {
            continue;
        }
        out.push(Entry {
            name: name.to_owned(),
            folded,
            path,
        });
    }
}
pub(super) fn index() -> Receiver<Update> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut entries = Vec::new();
        for id in [CSIDL_PROGRAMS, CSIDL_COMMON_PROGRAMS] {
            if let Some(dir) = folder(id) {
                scan(&dir, 0, &mut entries);
            }
        }
        // Some system actions do not have a Start Menu shortcut.
        if let Some(system) = folder(CSIDL_SYSTEM) {
            entries.push(Entry {
                name: "Диспетчер задач".into(),
                folded: "диспетчер задач".into(),
                path: system.join("Taskmgr.exe"),
            });
        }
        entries.push(Entry {
            name: "Параметры".into(),
            folded: "параметры".into(),
            path: PathBuf::from("ms-settings:"),
        });
        for (name, path) in crate::search::settings() {
            entries.push(Entry {
                name: name.into(),
                folded: name.to_lowercase(),
                path: path.into(),
            });
        }
        entries.sort_by(|a, b| a.folded.cmp(&b.folded));
        entries.dedup_by(|a, b| a.folded == b.folded);
        let paths: Vec<_> = entries
            .iter()
            .filter(|e| e.path.is_absolute())
            .map(|e| e.path.clone())
            .collect();
        if tx.send(Update::Index(entries)).is_err() {
            return;
        }
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        for path in paths {
            if let Some(icon) = dock_apps::file_icon(&path) {
                if tx.send(Update::Icon(path, icon)).is_err() {
                    break;
                }
            }
        }
        if com {
            unsafe { CoUninitialize() }
        }
    });
    rx
}
pub(super) fn open(path: &Path) -> bool {
    let target: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}
pub(super) fn quick(i: usize) -> bool {
    match i {
        0 => folder(CSIDL_PERSONAL).is_some_and(|p| open(&p)),
        1 => open(Path::new("ms-settings:")),
        2 => folder(CSIDL_SYSTEM).is_some_and(|p| open(&p.join("Taskmgr.exe"))),
        3 => open(Path::new("shell:AppsFolder")),
        _ => false,
    }
}
