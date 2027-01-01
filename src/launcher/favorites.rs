use super::{index::folder, Launcher, MAX_FAVORITES};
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
    fn save_dirs(&mut self) {
        let dir = crate::config::folder();
        let tmp = dir.join("favorite-folders.tmp");
        self.failed = (|| -> std::io::Result<()> {
            fs::create_dir_all(dir)?;
            fs::write(&tmp, serde_json::to_vec(&self.dirs)?)?;
            fs::rename(tmp, Self::favorite_file())
        })()
        .is_err();
    }
    pub(super) fn remove_favorite(&mut self, index: usize) {
        let Some(target) = self.dirs.get(index).cloned() else {
            return;
        };
        // Another monitor's Start menu may have updated the shared list.
        self.load_dirs();
        if let Some(i) = self.dirs.iter().position(|p| p == &target) {
            self.dirs.remove(i);
            self.save_dirs();
            if self.failed {
                self.load_dirs();
            }
        }
        if index < self.favorite_index {
            self.favorite_index -= 1;
        }
        self.refresh_favorites();
    }

    fn refresh_favorites(&mut self) {
        self.favorite_index = self
            .favorite_index
            .min(self.dirs.len())
            .min(MAX_FAVORITES - 1);
        self.release();
        self.hits.clear();
        self.dirty = true;
    }
    pub fn favorite_open(&mut self, i: usize) -> bool {
        if let Some(path) = self.dirs.get(i) {
            self.failed = !crate::dock_apps::launch::open_folder(path);
            return !self.failed;
        }
        if self.picker.is_none() && self.dirs.len() < MAX_FAVORITES {
            let (tx, rx) = mpsc::channel();
            self.picker = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(pick_dir().filter(|p| p.is_dir()));
            });
            return true;
        }
        false
    }
    // Both the picker and the drop worker have already verified directories.
    pub fn add_favorites(&mut self, dirs: Vec<PathBuf>) {
        self.load_dirs();
        let before = self.dirs.len();
        for p in dirs {
            if self.dirs.len() < MAX_FAVORITES && p.is_absolute() && !self.dirs.contains(&p) {
                self.dirs.push(p);
            }
        }
        if self.dirs.len() != before {
            self.save_dirs();
            if self.failed {
                self.load_dirs();
            }
        }
        if self.favorites {
            self.refresh_favorites();
        }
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
