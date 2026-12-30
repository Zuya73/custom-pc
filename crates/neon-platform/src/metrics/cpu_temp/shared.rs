//! Copy bounded snapshots. Never borrow producer memory as a Rust slice or
//! retain a mapping (which would keep it alive after the producer exits).
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{Diagnostics::Debug::ReadProcessMemory, Memory::*, Threading::GetCurrentProcess},
};

pub(super) fn copy(name: &str, len: usize) -> Option<Vec<u8>> {
    if !(1..=8 * 1024 * 1024).contains(&len) {
        return None;
    }
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr());
        if handle.is_null() {
            return None;
        }
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, len);
        CloseHandle(handle);
        if view.Value.is_null() {
            return None;
        }
        let mut bytes = vec![0u8; len];
        let mut count = 0;
        let ok = ReadProcessMemory(
            GetCurrentProcess(),
            view.Value,
            bytes.as_mut_ptr().cast(),
            len,
            &mut count,
        );
        UnmapViewOfFile(view);
        (ok != 0 && count == len).then_some(bytes)
    }
}

#[cfg(test)]
pub(super) fn with_publisher(bytes: &[u8], check: impl FnOnce(&str)) {
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        r"Local\NeonCpuTest-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    assert!(bytes.len() <= 4096);
    unsafe {
        let handle = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            std::ptr::null(),
            PAGE_READWRITE,
            0,
            4096,
            wide.as_ptr(),
        );
        assert!(!handle.is_null());
        let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, 4096);
        assert!(!view.Value.is_null());
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), view.Value.cast::<u8>(), bytes.len());
        check(&name);
        assert!(copy(&name, usize::MAX).is_none());
        UnmapViewOfFile(view);
        CloseHandle(handle);
        assert!(copy(&name, 1).is_none());
    }
}
