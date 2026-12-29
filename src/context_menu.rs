//! Retain native menu navigation, focus, cancellation and nested menus.
//! Only item painting is delegated to the Neon window procedure.
use crate::draw::{Ink, LILAC, PALE, PINK};
use std::{
    cell::RefCell,
    mem,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Controls::*, WindowsAndMessaging::*},
    },
};
fn warning(title: &str) -> bool {
    [
        "Закрыть окно",
        "Завершить работу",
        "Перезагрузить",
        "Выйти из Neon",
        "Удалить",
    ]
    .iter()
    .any(|s| title.starts_with(s))
}
fn rgb(c: Ink) -> u32 {
    let [r, g, b, _] = crate::palette::map(c);
    u32::from_le_bytes([r, g, b, 0])
}
struct Entry {
    title: Vec<u16>,
    shortcut: Vec<u16>,
    shortcut_width: i32,
    danger: bool,
    width: u32,
    separator: bool,
}
struct Theme {
    entries: Vec<Entry>,
    font: HFONT,
    bg: HBRUSH,
    selected: HBRUSH,
    line: HBRUSH,
    accent: HBRUSH,
    warning: HBRUSH,
    height: u32,
}
thread_local! {static THEME:RefCell<Option<Theme>>=const{RefCell::new(None)};}
impl Drop for Theme {
    fn drop(&mut self) {
        unsafe {
            for h in [
                self.bg,
                self.selected,
                self.line,
                self.font,
                self.accent,
                self.warning,
            ] {
                if !h.is_null() {
                    DeleteObject(h);
                }
            }
        }
    }
}
impl Theme {
    unsafe fn new(menu: HMENU, owner: HWND) -> Self {
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(owner).clamp(96, 192);
        let count = GetMenuItemCount(menu).max(1) as u32;
        let h = (crate::layer::area().h as u32).saturating_sub(56) / count;
        let height = (35 * dpi / 96).min(h).max(21);
        Self {
            entries: Vec::new(),
            height,
            font: CreateFontW(
                -((15 * dpi / 96).min(height - 5) as i32),
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Segoe UI"),
            ),
            bg: CreateSolidBrush(rgb([25, 17, 38, 255])),
            selected: CreateSolidBrush(rgb([71, 46, 99, 255])),
            line: CreateSolidBrush(rgb([75, 52, 94, 255])),
            accent: CreateSolidBrush(rgb(LILAC)),
            warning: CreateSolidBrush(rgb(PINK)),
        }
    }
    unsafe fn skin(&mut self, menu: HMENU, dc: HDC) {
        let mut style: MENUINFO = mem::zeroed();
        style.cbSize = mem::size_of_val(&style) as u32;
        style.fMask = MIM_BACKGROUND | MIM_STYLE;
        style.dwStyle = MNS_NOCHECK;
        style.hbrBack = self.bg;
        SetMenuInfo(menu, &style);
        for i in 0..GetMenuItemCount(menu).max(0) as u32 {
            let mut info: MENUITEMINFOW = mem::zeroed();
            info.cbSize = mem::size_of_val(&info) as u32;
            info.fMask = MIIM_FTYPE | MIIM_SUBMENU;
            if GetMenuItemInfoW(menu, i, 1, &mut info) == 0 {
                continue;
            }
            if !info.hSubMenu.is_null() {
                self.skin(info.hSubMenu, dc)
            }
            let mut buf = [0u16; 512];
            let len = GetMenuStringW(menu, i, buf.as_mut_ptr(), 512, MF_BYPOSITION).max(0) as usize;
            let mut parts = buf[..len].splitn(2, |v| *v == 9);
            let title = parts.next().unwrap_or_default().to_vec();
            let shortcut = parts.next().unwrap_or_default().to_vec();
            let mut size: SIZE = mem::zeroed();
            GetTextExtentPoint32W(dc, title.as_ptr(), title.len() as i32, &mut size);
            let mut short: SIZE = mem::zeroed();
            if !shortcut.is_empty() {
                GetTextExtentPoint32W(dc, shortcut.as_ptr(), shortcut.len() as i32, &mut short);
            }
            let danger = warning(&String::from_utf16_lossy(&title));
            self.entries.push(Entry {
                title,
                shortcut,
                shortcut_width: short.cx.max(0),
                danger,
                width: ((size.cx + short.cx).max(0) as u32 + 82).max(164),
                separator: info.fType & MFT_SEPARATOR != 0,
            });
            info.fMask = MIIM_FTYPE | MIIM_DATA;
            info.fType = (info.fType & !MFT_SEPARATOR) | MFT_OWNERDRAW;
            info.dwItemData = self.entries.len();
            SetMenuItemInfoW(menu, i, 1, &info);
        }
    }
    unsafe fn paint(&self, item: &DRAWITEMSTRUCT, row: &Entry) {
        let dc = item.hDC;
        let mut r = item.rcItem;
        let state = SaveDC(dc);
        FillRect(dc, &r, self.bg);
        if row.separator {
            r.left += 12;
            r.right -= 12;
            r.top += 4;
            r.bottom = r.top + 1;
            FillRect(dc, &r, self.line);
        } else {
            let disabled = item.itemState & (ODS_DISABLED | ODS_GRAYED) != 0;
            let selected = item.itemState & ODS_SELECTED != 0 && !disabled;
            if selected {
                r.left += 3;
                r.right -= 3;
                r.top += 1;
                r.bottom -= 1;
                SelectObject(dc, self.selected);
                SelectObject(dc, GetStockObject(NULL_PEN));
                RoundRect(dc, r.left, r.top, r.right, r.bottom, 14, 14);
                SelectObject(
                    dc,
                    if row.danger {
                        self.warning
                    } else {
                        self.accent
                    },
                );
                RoundRect(dc, r.left + 2, r.top + 5, r.left + 5, r.bottom - 5, 3, 3);
                r = item.rcItem;
            }
            SelectObject(dc, self.font);
            SetBkMode(dc, TRANSPARENT as i32);
            let format = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
            if item.itemState & ODS_CHECKED != 0 {
                let mut mark = r;
                mark.left += 12;
                SetTextColor(dc, rgb(PINK));
                DrawTextW(dc, w!("●"), 1, &mut mark, format);
            }
            r.left += 31;
            r.right -= 22;
            let mut title = r;
            if row.shortcut_width > 0 {
                title.right -= row.shortcut_width + 14;
            }
            SetTextColor(
                dc,
                rgb(if disabled {
                    [178, 162, 200, 255]
                } else if row.danger {
                    PINK
                } else if selected {
                    crate::draw::WHITE
                } else {
                    PALE
                }),
            );
            DrawTextW(
                dc,
                row.title.as_ptr(),
                row.title.len() as i32,
                &mut title,
                format | DT_END_ELLIPSIS,
            );
            if !row.shortcut.is_empty() {
                SetTextColor(dc, rgb(LILAC));
                DrawTextW(
                    dc,
                    row.shortcut.as_ptr(),
                    row.shortcut.len() as i32,
                    &mut r,
                    format | DT_RIGHT,
                );
            }
        }
        RestoreDC(dc, state);
    }
}
pub unsafe fn handle(msg: u32, lp: LPARAM) -> bool {
    if lp == 0 {
        return false;
    }
    THEME.with(|slot| {
        let state = slot.borrow();
        let Some(theme) = state.as_ref() else {
            return false;
        };
        if msg == WM_MEASUREITEM {
            let m = &mut *(lp as *mut MEASUREITEMSTRUCT);
            if m.CtlType != ODT_MENU {
                return false;
            }
            let Some(row) = theme.entries.get(m.itemData.wrapping_sub(1)) else {
                return false;
            };
            m.itemWidth = if row.separator { 1 } else { row.width };
            m.itemHeight = if row.separator { 9 } else { theme.height };
        } else {
            let item = &*(lp as *const DRAWITEMSTRUCT);
            if item.CtlType != ODT_MENU {
                return false;
            }
            let Some(row) = theme.entries.get(item.itemData.wrapping_sub(1)) else {
                return false;
            };
            theme.paint(item, row);
        }
        true
    })
}
pub unsafe fn track(menu: HMENU, p: POINT, owner: HWND) -> i32 {
    let mut theme = Theme::new(menu, owner);
    let dc = GetDC(null_mut());
    if !dc.is_null() {
        let old = SelectObject(dc, theme.font);
        theme.skin(menu, dc);
        SelectObject(dc, old);
        ReleaseDC(null_mut(), dc);
    }
    let prev = THEME.replace(Some(theme));
    let result = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        owner,
        null(),
    );
    DestroyMenu(menu);
    THEME.replace(prev);
    result
}
#[test]
fn items_keep_native_ids_and_distinct_sizes() {
    unsafe {
        let menu = CreatePopupMenu();
        let sub = CreatePopupMenu();
        AppendMenuW(menu, MF_CHECKED, 51, w!("Neon\tCtrl+Alt+N"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(sub, MF_STRING, 52, w!("Отмена"));
        AppendMenuW(menu, MF_POPUP, sub as usize, w!("Виджеты"));
        let mut theme = Theme::new(menu, null_mut());
        let dc = GetDC(null_mut());
        theme.skin(menu, dc);
        ReleaseDC(null_mut(), dc);
        assert_eq!(GetMenuItemID(menu, 0), 51);
        assert_eq!(GetMenuItemID(GetSubMenu(menu, 2), 0), 52);
        assert_eq!(theme.entries.len(), 4);
        assert!(theme.entries[1].separator);
        assert!(!theme.entries[0].shortcut.is_empty());
        THEME.replace(Some(theme));
        let mut m: MEASUREITEMSTRUCT = mem::zeroed();
        m.CtlType = ODT_MENU;
        m.itemData = 1;
        assert!(handle(WM_MEASUREITEM, &mut m as *mut _ as isize));
        assert!(m.itemHeight >= 21 && m.itemWidth >= 155);
        let dc = CreateCompatibleDC(null_mut());
        let bitmap = CreateCompatibleBitmap(dc, 240, 40);
        let old = SelectObject(dc, bitmap);
        let mut item: DRAWITEMSTRUCT = mem::zeroed();
        item.CtlType = ODT_MENU;
        item.itemData = 1;
        item.hDC = dc;
        item.itemState = ODS_SELECTED | ODS_CHECKED;
        item.rcItem = RECT {
            left: 0,
            top: 0,
            right: 240,
            bottom: 40,
        };
        assert!(handle(WM_DRAWITEM, &mut item as *mut _ as isize));
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        DestroyMenu(menu);
        THEME.replace(None);
    }
}
