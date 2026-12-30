//! Explorer's hidden tray is a lazy XAML island. Keep UIA and COM on the worker.
use crate::layer::{find, wide};
use std::{
    ptr::null_mut,
    sync::{Mutex, Weak},
    time::{Duration, Instant},
};
use windows::{
    core::Interface,
    Win32::{System::Com::*, UI::Accessibility::*},
};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    UI::WindowsAndMessaging::*,
};

const HOST: &str = "TopLevelWindowForOverflowXamlIsland";
static INITIALIZING: Mutex<()> = Mutex::new(());
type Items = Vec<(String, IUIAutomationElement)>;

fn owner(h: HWND) -> u32 {
    let mut pid = 0;
    if !h.is_null() {
        unsafe {
            GetWindowThreadProcessId(h, &mut pid);
        }
    }
    pid
}
fn hosts(pid: u32) -> Vec<HWND> {
    let class = wide(HOST);
    let mut list = Vec::new();
    let mut h = null_mut();
    for _ in 0..32 {
        h = unsafe { FindWindowExW(null_mut(), h, class.as_ptr(), std::ptr::null()) };
        if h.is_null() {
            break;
        }
        if owner(h) == pid {
            list.push(h)
        }
    }
    list
}
unsafe extern "system" fn child(h: HWND, data: LPARAM) -> BOOL {
    // EnumChildWindows is synchronous and the vector lives through the call.
    let handles = &mut *(data as *mut Vec<HWND>);
    handles.push(h);
    (handles.len() < 64) as BOOL
}

fn children(u: &IUIAutomation, h: HWND) -> Option<IUIAutomationElementArray> {
    unsafe {
        let root = u
            .ElementFromHandle(windows::Win32::Foundation::HWND(h))
            .ok()?;
        root.FindAll(TreeScope_Descendants, &u.CreateTrueCondition().ok()?)
            .ok()
    }
}
fn read(u: &IUIAutomation, pid: u32) -> Option<Items> {
    for host in hosts(pid) {
        let mut handles = vec![host];
        unsafe {
            EnumChildWindows(
                host,
                Some(child),
                (&mut handles as *mut Vec<HWND>) as LPARAM,
            );
        }
        for h in handles {
            if owner(h) != pid {
                continue;
            }
            let Some(items) = children(u, h) else {
                continue;
            };
            let mut entries = Vec::new();
            unsafe {
                for i in 0..items.Length().unwrap_or_default().min(1024) {
                    let Ok(e) = items.GetElement(i) else { continue };
                    if e.CurrentAutomationId().unwrap_or_default() != "NotifyItemIcon" {
                        continue;
                    }
                    let name = e.CurrentName().unwrap_or_default().to_string();
                    entries.push((name, e));
                }
            }
            if !entries.is_empty() {
                return Some(entries);
            }
        }
    }
    None
}

// Several unrelated tray buttons use this same ID and class. Never guess by index.
fn is_chevron(label: &str) -> bool {
    matches!(
        label.trim().to_lowercase().as_str(),
        "показать скрытые значки"
            | "отображать скрытые значки"
            | "show hidden icons"
            | "ausgeblendete symbole einblenden"
            | "afficher les icônes cachées"
            | "mostrar iconos ocultos"
            | "mostrar ícones ocultos"
            | "mostra icone nascoste"
            | "pokaż ukryte ikony"
            | "показати приховані піктограми"
            | "显示隐藏的图标"
            | "隠れているインジケーターを表示します"
    )
}
fn chevron(u: &IUIAutomation, shell: HWND, pid: u32) -> Option<IUIAutomationInvokePattern> {
    let items = children(u, shell)?;
    unsafe {
        for i in 0..items.Length().ok()?.min(1024) {
            let Ok(e) = items.GetElement(i) else { continue };
            if e.CurrentAutomationId().unwrap_or_default() == "SystemTrayIcon"
                && e.CurrentClassName().unwrap_or_default() == "SystemTray.NormalButton"
                && e.CurrentProcessId().ok() == Some(pid as i32)
                && is_chevron(&e.CurrentName().unwrap_or_default().to_string())
            {
                return e
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .ok();
            }
        }
    }
    None
}

// Only the first explicit open can initialize Explorer. Do not touch an
// already-open flyout, toggle on a timer or replay a click after dismissal.
fn initialize(u: &IUIAutomation, shell: HWND, pid: u32, request: &Weak<()>) -> Option<()> {
    let _guard = INITIALIZING.try_lock().ok()?;
    if !hosts(pid).is_empty() {
        return Some(());
    }
    let button = chevron(u, shell, pid)?;
    if request.strong_count() == 0 || owner(shell) != pid || !hosts(pid).is_empty() {
        return None;
    }
    unsafe {
        button.Invoke().ok()?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(450) {
        if hosts(pid)
            .iter()
            .any(|&h| unsafe { IsWindowVisible(h) != 0 })
        {
            // Close through the same provider. No mouse movement or simulated keys.
            unsafe {
                button.Invoke().ok()?;
            }
            #[cfg(test)]
            eprintln!("Explorer tray initialized in {:?}", start.elapsed());
            return Some(());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    None
}

pub(super) fn with_icons<T>(open: Option<&Weak<()>>, action: impl FnOnce(Items) -> T) -> Option<T> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
    }
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    let _com = Com;
    let shell = find("Shell_TrayWnd");
    let pid = owner(shell);
    if pid == 0 {
        return None;
    }
    let u: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()? };
    if let Ok(client) = u.cast::<IUIAutomation2>() {
        unsafe {
            let _ = client.SetConnectionTimeout(800);
            let _ = client.SetTransactionTimeout(900);
        }
    }
    if hosts(pid).is_empty() {
        initialize(&u, shell, pid, open?)?;
    }
    for delay in [0, 20, 60, 120] {
        if delay > 0 {
            if open.is_none_or(|r| r.strong_count() == 0) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(delay));
        }
        if let Some(items) = read(&u, pid) {
            return Some(action(items));
        }
    }
    None
}

pub(super) fn dispatch(e: &IUIAutomationElement, right: bool) -> windows::core::Result<()> {
    unsafe {
        if right {
            e.cast::<IUIAutomationElement3>()?.ShowContextMenu()
        } else {
            e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
                .Invoke()
        }
    }
}

#[test]
fn chevron_never_guesses_another_tray_button() {
    assert!(is_chevron("Показать скрытые значки"));
    assert!(is_chevron("Show hidden icons"));
    for other in [
        "",
        "Индикатор ввода",
        "Show desktop",
        "Hide hidden icons",
        "Network",
    ] {
        assert!(!is_chevron(other));
    }
}
