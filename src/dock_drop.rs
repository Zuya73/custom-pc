//! Use only Windows' registered Open With handlers. Neither filenames nor
//! shortcut arguments are interpreted as command lines by Neon.
use super::{wide_path, App};
use std::{
    path::{Component, Path, PathBuf, Prefix},
    sync::mpsc::{self, Receiver},
};
use windows::{
    core::PCWSTR,
    Win32::{System::Com::*, UI::Shell::*},
};

fn local(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Prefix(p)) = parts.next() else {
        return false;
    };
    if !matches!(p.kind(), Prefix::Disk(_)) || parts.next() != Some(Component::RootDir) {
        return false;
    }
    parts.all(|c| {
        let Component::Normal(s) = c else {
            return false;
        };
        !s.as_encoded_bytes()
            .iter()
            .any(|b| matches!(*b, b':' | 0 | b'"'))
    })
}
fn documents(exe: &Path, files: &[PathBuf]) -> Option<String> {
    if !local(exe)
        || !exe.extension()?.eq_ignore_ascii_case("exe")
        || !(1..=32).contains(&files.len())
    {
        return None;
    }
    let ext = files.first()?.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "rs"
            | "toml"
            | "json"
            | "csv"
            | "log"
            | "xml"
            | "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "bmp"
            | "gif"
            | "psd"
            | "mp4"
            | "mkv"
            | "avi"
            | "mov"
            | "mp3"
            | "flac"
            | "wav"
            | "ogg"
            | "docx"
            | "pptx"
            | "xlsx"
            | "pdf"
            | "rtf"
            | "odt"
            | "ods"
            | "odp"
            | "heic"
            | "avif"
            | "m4a"
            | "webm"
            | "aac"
            | "tif"
            | "tiff"
            | "raw"
    ) {
        return None;
    }
    files
        .iter()
        .all(|p| local(p) && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(&ext)))
        .then(|| format!(".{ext}"))
}
struct Items(Vec<*const Common::ITEMIDLIST>);
impl Drop for Items {
    fn drop(&mut self) {
        for p in self.0.drain(..) {
            unsafe { CoTaskMemFree(Some(p.cast())) }
        }
    }
}
unsafe fn invoke(exe: &Path, files: &[PathBuf], ext: &str) -> Option<()> {
    if !exe.is_file() || files.iter().any(|p| !p.is_file()) {
        return None;
    }
    let handlers = SHAssocEnumHandlers(
        PCWSTR(wide_path(Path::new(ext)).as_ptr()),
        ASSOC_FILTER_NONE,
    )
    .ok()?;
    let handler = loop {
        let mut result = [None];
        handlers.Next(&mut result, None).ok()?;
        let h = result[0].take()?;
        let Ok(name) = h.GetName() else { continue };
        if name.is_null() {
            continue;
        }
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        if path.is_some_and(|p| {
            Path::new(&p)
                .as_os_str()
                .eq_ignore_ascii_case(exe.as_os_str())
        }) {
            break h;
        }
    };
    let mut items = Items(Vec::with_capacity(files.len()));
    for f in files {
        let mut id = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(wide_path(f).as_ptr()), None, &mut id, 0, None).ok()?;
        if id.is_null() {
            return None;
        }
        items.0.push(id);
    }
    let array = SHCreateShellItemArrayFromIDLists(&items.0).ok()?;
    let data: IDataObject = array.BindToHandler(None, &BHID_DataObject).ok()?;
    handler.Invoke(&data).ok()
}
impl App {
    pub fn open_files(&self, files: Vec<PathBuf>) -> Option<Receiver<bool>> {
        let exe = self.target.clone()?;
        let ext = documents(&exe, &files)?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("neon-shell-open".into())
            .spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
                    let ok = invoke(&exe, &files, &ext).is_some();
                    CoUninitialize();
                    let _ = tx.send(ok);
                }
            })
            .ok()?;
        Some(rx)
    }
}
#[test]
fn shell_only_local_documents() {
    let exe = Path::new(r"C:\Apps\example.exe");
    let path = PathBuf::from(r"C:\Docs\Мой файл.TXT");
    assert_eq!(
        documents(exe, std::slice::from_ref(&path)).as_deref(),
        Some(".txt")
    );
    for bad in [
        r"-arg.txt",
        r"C:\Docs\file.lnk",
        r"C:\a.exe",
        r"C:\a.ps1",
        r"C:\a:stream.txt",
        r"\\server\a.txt",
        r"C:\..\a.txt",
        r"C:\a.png",
    ] {
        assert!(documents(exe, &[path.clone(), bad.into()]).is_none());
    }
    assert!(documents(exe, &[]).is_none());
    assert!(documents(exe, &vec![path; 33]).is_none());
}
