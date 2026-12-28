use std::sync::atomic::{AtomicU32, AtomicU8, Ordering::SeqCst};
use windows_sys::{
    core::w,
    Win32::{Foundation::*, System::Memory::*},
};
#[repr(C)]
pub struct Data {
    pub seq: AtomicU32,
    pub cmd: AtomicU32,
    pub len: AtomicU32,
    pub bytes: [AtomicU8; 4096],
}
pub struct Link(MEMORY_MAPPED_VIEW_ADDRESS, HANDLE);
impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.0);
            CloseHandle(self.1);
        }
    }
}
impl Link {
    pub fn open() -> Option<Self> {
        unsafe {
            let n = std::mem::size_of::<Data>();
            let h = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null(),
                PAGE_READWRITE,
                0,
                n as u32,
                w!("Local\\NeonTokyoMusicV1"),
            );
            if h.is_null() {
                return None;
            }
            let view = MapViewOfFile(h, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, n);
            if view.Value.is_null() {
                CloseHandle(h);
                return None;
            }
            Some(Self(view, h))
        }
    }
    pub fn data(&self) -> &Data {
        unsafe { &*self.0.Value.cast::<Data>() }
    }
    pub fn read(&self) -> Option<(u32, Vec<u8>)> {
        let d = self.data();
        let s = d.seq.load(SeqCst);
        if s == 0 || s % 2 != 0 {
            return None;
        }
        let bytes = d
            .bytes
            .get(..d.len.load(SeqCst) as usize)?
            .iter()
            .map(|b| b.load(SeqCst))
            .collect();
        (d.seq.load(SeqCst) == s).then_some((s, bytes))
    }
}

// Identify the displayed track across heartbeat updates. This is a stale-click
// check, not an authentication mechanism.
pub fn command_tag(key: &str) -> u32 {
    (key.bytes().fold(2166136261u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16777619)
    }) << 3)
        | 8
}
// Existing commands use three low bits. Seek reserves ten more bits
// for the fraction, preserving the existing shared memory layout.
pub fn seek_command(key: &str, fraction: u32) -> u32 {
    (command_tag(key) & !0x1fff) | (fraction.min(1000) << 3) | 6
}
#[test]
fn seek_round_trip() {
    for n in [0, 1, 500, 1000, 1234] {
        let c = seek_command("track", n);
        assert_eq!(c & 7, 6);
        assert_eq!((c >> 3) & 1023, n.min(1000));
        assert_ne!(c, seek_command("other", n));
    }
}
