use super::*;
#[test]
fn incomplete_window_retries_only_missing_shell_fields() {
    let mut info = WindowInfo::default();
    resolve_window(&mut info, || None, |_| None);
    resolve_window(&mut info, || Some("editor.exe".into()), |_| None);
    resolve_window(
        &mut info,
        || panic!("resolved path was queried again"),
        |path| {
            assert_eq!(path, Some(Path::new("editor.exe")));
            Pixmap::new(32, 32)
        },
    );
    resolve_window(
        &mut info,
        || panic!("resolved path was queried again"),
        |_| panic!("resolved icon was queried again"),
    );
    assert!(info.1.is_some());
}

#[test]
fn wheel_wraps() {
    assert_eq!(wheel_index(3, Some(0), true), 2);
    assert_eq!(wheel_index(3, Some(2), false), 0);
    assert_eq!(wheel_index(2, None, false), 0)
}
fn arrange(apps: &mut [App], set: usize, limit: usize, group: impl Fn(&App) -> usize) -> usize {
    arrange_rows(apps, set, limit, group, false)
}
#[test]
fn explorer_restart_rejects_stale_icons() {
    let (request, _) = mpsc::sync_channel(1);
    let (tx, ready) = mpsc::sync_channel(1);
    let mut apps = Apps {
        request,
        ready,
        version: 0,
        generation: 0,
        prefs: Preferences::default(),
        list: Vec::new(),
        visible: 0,
        set: 0,
        second: false,
    };
    tx.send((0, vec![test_pin(0)])).unwrap();
    apps.explorer_changed();
    assert!(!apps.receive(8));
    assert!(apps.list().is_empty());
    tx.send((1, vec![test_pin(1)])).unwrap();
    assert!(apps.receive(8));
    assert_eq!(apps.list()[0].name, test_pin(1).name);
}
#[test]
fn pin_filter_keeps_windows_and_hidden_start_entries() {
    let mut apps = vec![test_pin(0), test_pin(1), test_pin(2)];
    apps[2].running = true;
    apps[2].active = true;
    let name = apps[1].name.clone();
    assert_eq!(
        arrange(&mut apps, 2, 3, |a| if a.name == name { 2 } else { 1 }),
        2
    );
    assert_eq!(apps[0].name, name);
    assert!(apps[1].active);
    assert_eq!(arrange(&mut apps, 0, 1, |_| 0), 1);
    assert!(apps[0].active);
    assert_eq!(arrange(&mut apps, 0, 4, |_| 0), 3);
}
pub fn test_windows(handles: &[usize]) -> App {
    let mut a = test_pin(0);
    a.window = handles[0];
    a.pid = std::process::id();
    a.siblings = handles.to_vec();
    a.running = true;
    a
}
pub fn test_pin(n: usize) -> App {
    let name = [
        "Обзор",
        "Почта",
        "Музыка",
        "Фото",
        "Код",
        "Календарь",
        "Чат",
        "Видео",
    ][n % 8];
    App {
        name: name.into(),
        icon: None,
        link: Some(PathBuf::from(format!("sample-{n}.lnk"))),
        target: None,
        window: 0,
        pid: 0,
        active: false,
        running: false,
        notifications: 0,
        progress: None,
        siblings: Vec::new(),
    }
}
#[test]
fn same_process_windows_keep_stable_order() {
    let groups = sibling_windows(&[(1, 12), (2, 0), (3, 12), (4, 7), (0, 12), (5, 0)]);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[&12], vec![1, 3]);
}
#[test]
fn pin_preferences_round_trip() {
    let a = PathBuf::from("a.exe");
    let b = PathBuf::from("b.exe");
    let app = |p: &PathBuf| App {
        name: String::new(),
        window: 0,
        pid: 0,
        icon: None,
        active: false,
        running: false,
        progress: None,
        notifications: 0,
        siblings: Vec::new(),
        link: Some(p.clone()),
        target: None,
    };
    let mut prefs = Preferences::default();
    prefs.toggle(&a, false);
    prefs.toggle(&a, false);
    assert_eq!(prefs.added.len(), 1);
    prefs.toggle(&a, true);
    assert!(prefs.added.is_empty());
    assert_eq!(prefs.hidden.len(), 1);
    prefs.toggle(&a, false);
    assert!(prefs.hidden.is_empty());
    prefs.order = vec![b.clone(), a.clone()];
    let decoded: Preferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    let mut apps = vec![app(&a), app(&b)];
    decoded.sort(&mut apps);
    assert_eq!(apps[0].key(), Some(&b));
    assert_eq!(apps[1].key(), Some(&a));
}

#[test]
#[ignore = "read-only check of taskbar accessibility capabilities"]
fn taskbar_capabilities() -> windows::core::Result<()> {
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let probe = || -> windows::core::Result<()> {
            let u: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let shell = crate::layer::find("Shell_TrayWnd");
            let root = u.ElementFromHandle(windows::Win32::Foundation::HWND(shell))?;
            let items = root.FindAll(TreeScope_Descendants, &u.CreateTrueCondition()?)?;
            let (mut buttons, mut handles, mut ranges, mut progress) = (0, 0, 0, 0);
            for i in 0..items.Length()? {
                let el = items.GetElement(i)?;
                if el.CurrentControlType()? == UIA_ProgressBarControlTypeId {
                    progress += 1;
                }
                if el
                    .CurrentAutomationId()
                    .unwrap_or_default()
                    .to_string()
                    .to_lowercase()
                    .starts_with("appid:")
                {
                    buttons += 1;
                    if el
                        .CurrentNativeWindowHandle()
                        .is_ok_and(|h| !h.0.is_null() && h.0 != shell)
                    {
                        handles += 1;
                    }
                    if el
                        .GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(
                            UIA_RangeValuePatternId,
                        )
                        .is_ok()
                    {
                        ranges += 1;
                    }
                }
            }
            println!("app buttons={buttons}, native handles={handles}, range patterns={ranges}, progress bars={progress}");
            Ok(())
        };
        let res = probe();
        CoUninitialize();
        res
    }
}
