use std::ptr::null_mut;
use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::*};
pub(crate) fn power_action(action: usize) {
    unsafe {
        let prompt = match action {
            28 => w!("Заблокировать компьютер?"),
            29 => w!("Перезагрузить компьютер? Сохраните открытые документы."),
            30 => w!("Завершить работу компьютера? Сохраните открытые документы."),
            _ => return,
        };
        if MessageBoxW(
            null_mut(),
            prompt,
            w!("Neon Tokyo"),
            MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
        power_confirmed(action)
    }
}
pub(crate) fn power_confirmed(action: usize) {
    if !(28..=30).contains(&action) {
        return;
    }
    unsafe {
        if action == 28 {
            windows_sys::Win32::System::Shutdown::LockWorkStation();
            return;
        }
        let mut system = [0u16; 260];
        let len = windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            system.as_mut_ptr(),
            system.len() as u32,
        ) as usize;
        if len == 0 || len >= system.len() {
            return;
        }
        let path =
            std::path::PathBuf::from(String::from_utf16_lossy(&system[..len])).join("shutdown.exe");
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(path)
            .args([if action == 29 { "/r" } else { "/s" }, "/t", "0"])
            .creation_flags(0x08000000)
            .spawn();
    }
}
