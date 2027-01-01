use super::{
    index::{folder, open},
    Launcher, MAX_FAVORITES,
};
use std::{ffi::OsString, fs, os::windows::ffi::OsStringExt, path::PathBuf, sync::mpsc, thread};
use windows_sys::Win32::UI::Shell::{CSIDL_MYMUSIC, CSIDL_MYPICTURES, CSIDL_PERSONAL};
pub(crate) fn pick_dir() -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::*,
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
            SIGDN_FILESYSPATH,
        },
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let path = (|| {
            let picker: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            picker
                .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            picker.Show(None).ok()?;
            let s = picker
                .GetResult()
                .ok()?
                .GetDisplayName(SIGDN_FILESYSPATH)
                .ok()?;
            let path = PathBuf::from(OsString::from_wide(s.as_wide()));
            CoTaskMemFree(Some(s.0.cast()));
            Some(path)
        })();
        CoUninitialize();
        path
    }
}
impl Launcher {
    fn favorite_file() -> PathBuf {
        crate::config::folder().join("favorite-folders.json")
    }
    pub fn load_dirs(&mut self) {
        self.dirs = fs::read(Self::favorite_file())
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok())
            .unwrap_or_else(|| {
                [CSIDL_PERSONAL, CSIDL_MYPICTURES, CSIDL_MYMUSIC]
                    .into_iter()
                    .filter_map(folder)
                    .collect()
            });
        self.dirs.retain(|p| p.is_absolute());
        self.dirs.truncate(MAX_FAVORITES)
    }
    pub(super) fn save_dirs(&mut self) {
        let dir = crate::config::folder();
        let tmp = dir.join("favorite-folders.tmp");
        self.failed = (|| -> std::io::Result<()> {
            fs::create_dir_all(dir)?;
            fs::write(&tmp, serde_json::to_vec(&self.dirs)?)?;
            fs::rename(tmp, Self::favorite_file())
        })()
        .is_err();
    }
    pub fn favorite_open(&mut self, i: usize) -> bool {
        if let Some(path) = self.dirs.get(i) {
            self.failed = !path.is_dir() || !open(path);
            return !self.failed;
        }
        if self.picker.is_none() && self.dirs.len() < MAX_FAVORITES {
            let (tx, rx) = mpsc::channel();
            self.picker = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(pick_dir());
            });
            return true;
        }
        false
    }
    pub fn add_favorites(&mut self, dirs: Vec<PathBuf>) {
        self.load_dirs();
        for p in dirs {
            if self.dirs.len() < MAX_FAVORITES
                && p.is_absolute()
                && p.is_dir()
                && !self.dirs.contains(&p)
            {
                self.dirs.push(p);
            }
        }
        self.save_dirs();
        self.dirty = true;
    }
    pub fn poll_picker(&mut self) {
        if let Some(rx) = &self.picker {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    self.picker = None;
                    self.add_favorites(vec![path]);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => self.picker = None,
            }
        }
    }
}
