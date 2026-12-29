use super::*;
fn open(app: &App) {
    if let Some(path) = &app.link {
        unsafe {
            let status = ShellExecuteW(
                null_mut(),
                wide("open").as_ptr(),
                wide_path(path).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if status as usize > 32 {
                crate::feedback::play(crate::feedback::Cue::Tap);
            }
        }
    }
}
pub(crate) fn focus(h: HWND) {
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindowAsync(h, SW_RESTORE);
        }
        let popup = GetLastActivePopup(h);
        SetForegroundWindow(if !popup.is_null() && IsWindowVisible(popup) != 0 {
            popup
        } else {
            h
        });
    }
}
pub fn activate(app: &App) {
    if !valid(app) {
        open(app);
        return;
    }
    let h = app.window as HWND;
    unsafe {
        if GetForegroundWindow() == h && IsIconic(h) == 0 {
            ShowWindowAsync(h, SW_MINIMIZE);
        } else {
            focus(app.window as HWND)
        }
    }
}
pub(super) fn pin_text(pinned: bool) -> &'static str {
    if pinned {
        "Открепить от панели Neon"
    } else {
        "Закрепить на панели Neon"
    }
}
pub fn context(app: &App, owner: HWND) -> Option<(PathBuf, bool)> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let running = valid(app);
        if running {
            AppendMenuW(menu, MF_STRING, 1, wide("Перейти к окну").as_ptr());
            AppendMenuW(menu, MF_STRING, 2, wide("Закрыть окно").as_ptr());
        }
        if app.siblings.len() > 1 {
            let group = CreatePopupMenu();
            if !group.is_null() {
                for (i, &id) in app.siblings.iter().enumerate() {
                    if !belongs_to(id, app.pid) {
                        continue;
                    }
                    let suffix = if IsIconic(id as HWND) != 0 {
                        " · свёрнуто"
                    } else if id == GetForegroundWindow() as usize {
                        " · активно"
                    } else {
                        ""
                    };
                    let flags = MF_STRING | if id == app.window { MF_CHECKED } else { 0 };
                    AppendMenuW(
                        group,
                        flags,
                        100 + i,
                        wide(&format!("Окно {}{}", i + 1, suffix)).as_ptr(),
                    );
                }
                if AppendMenuW(
                    menu,
                    MF_POPUP,
                    group as usize,
                    wide(&format!("Окна процесса ({})", app.siblings.len())).as_ptr(),
                ) == 0
                {
                    DestroyMenu(group);
                }
            }
        }
        if app.link.is_some() {
            AppendMenuW(
                menu,
                MF_STRING,
                3,
                wide(if running {
                    "Открыть ещё раз"
                } else {
                    "Открыть"
                })
                .as_ptr(),
            );
        }
        if app.key().is_some() {
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            groups::submenu(menu, app);
            personal::append(menu, app);
            AppendMenuW(
                menu,
                MF_STRING,
                4,
                wide(pin_text(app.link.is_some())).as_ptr(),
            );
        }
        let p = cursor();
        SetForegroundWindow(owner);
        let cmd = crate::context_menu::track(menu, p, owner);

        PostMessageW(owner, WM_NULL, 0, 0);
        match cmd {
            1 if valid(app) => focus(app.window as HWND),
            2 if valid(app) => {
                PostMessageW(app.window as HWND, WM_CLOSE, 0, 0);
            }
            3 => open(app),
            4 => return Some((app.key()?.clone(), app.link.is_some())),
            10..=14 => {
                groups::assign(app, (cmd - 10) as usize);
            }
            21 if !app.pinned() && !personal::favorite(app) => {
                return Some((personal::place(app, true)?, false))
            }
            20..=23 => personal::action(app, cmd),
            100.. => {
                if let Some(&id) = app.siblings.get((cmd - 100) as usize) {
                    if belongs_to(id, app.pid) {
                        focus(id as HWND);
                    }
                }
            }
            _ => {}
        }
        None
    }
}
