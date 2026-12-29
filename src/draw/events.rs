use super::{edge, fill, round, solid, text, Fonts, ICE, LILAC, PALE, PINK, WHITE};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs,
    io::{ErrorKind, Read},
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, Transform};

#[derive(serde::Deserialize, serde::Serialize)]
struct Entry {
    date: NaiveDate,
    time: String,
    title: String,
}
type Item = (NaiveDateTime, String);
const LIMIT: u64 = 256 * 1024;
fn parse(raw: &str) -> Option<Vec<Item>> {
    let entries: Vec<Entry> = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let mut list = Vec::new();
    for e in entries {
        let title = e.title.trim();
        if title.is_empty() || title.chars().count() > 160 || title.chars().any(char::is_control) {
            return None;
        }
        let clock = NaiveTime::parse_from_str(&e.time, "%H:%M").ok()?;
        list.push((e.date.and_time(clock), title.to_owned()));
    }
    list.sort();
    list.dedup();
    Some(list)
}
fn path() -> std::path::PathBuf {
    crate::config::folder().join("events.json")
}
fn load() -> Option<Vec<Item>> {
    read(&path())
}
fn read(file: &std::path::Path) -> Option<Vec<Item>> {
    let mut raw = String::new();
    match fs::File::open(file) {
        Ok(file) => {
            file.take(LIMIT + 1).read_to_string(&mut raw).ok()?;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    }
    if raw.len() as u64 > LIMIT {
        return None;
    }
    parse(&raw)
}
pub(crate) fn edit() {
    editor::open(None);
}

thread_local! { static MONTH:std::cell::Cell<i32>=const{std::cell::Cell::new(0)}; }
pub(super) fn month(today: NaiveDateTime) -> NaiveDateTime {
    let delta = MONTH.get();
    let offset = chrono::Months::new(delta.unsigned_abs());
    let base = today.with_day(1).unwrap();
    if delta < 0 {
        base - offset
    } else {
        base + offset
    }
}
fn hit(base: NaiveDate, x: i32, y: i32) -> Option<NaiveDate> {
    if !(147..399).contains(&x) || !(33..141).contains(&y) {
        return None;
    }
    let slot = (y - 33) / 18 * 7 + (x - 147) / 36;
    let offset = base.weekday().num_days_from_monday() as i32;
    base.with_day((slot + 1 - offset).try_into().ok()?)
}
pub(super) fn month_click(x: i32, y: i32) -> bool {
    if (20..141).contains(&x) && (9..35).contains(&y) {
        MONTH.set(match x {
            ..=60 => (MONTH.get() - 1).max(-120),
            100.. => (MONTH.get() + 1).min(120),
            _ => 0,
        });
        return true;
    }
    if let Some(date) = hit(month(super::local()).date(), x, y) {
        editor::open(Some(date));
        return true;
    }
    MONTH.set(0);
    false
}
#[test]
fn month_navigation_and_hit_testing() {
    let now = NaiveDate::from_ymd_opt(2024, 1, 31)
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap();
    assert!(month_click(116, 22));
    let feb = month(now).date();
    assert_eq!(hit(feb, 165, 42), None);
    assert_eq!(hit(feb, 273, 114), feb.with_day(29));
    assert_eq!(hit(feb, 309, 114), None);
    assert!(month_click(80, 22));
    assert_eq!(month(now).date(), now.date().with_day(1).unwrap());
    assert!(month_click(42, 22));
    assert_eq!(month(now).year(), 2023);
    assert!(month_click(80, 22));
}

fn persist(file: &std::path::Path, original: &[Item], items: &[Item]) -> Result<(), &'static str> {
    use std::io::Write;
    let entries = items
        .iter()
        .map(|(at, title)| Entry {
            date: at.date(),
            time: at.format("%H:%M").to_string(),
            title: title.clone(),
        })
        .collect::<Vec<_>>();
    let bytes = serde_json::to_vec_pretty(&entries).map_err(|_| "Не удалось сохранить события")?;
    if bytes.len() as u64 > LIMIT {
        return Err("Список слишком большой");
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|_| "Нет доступа к папке")?
    }
    if read(file).as_deref() != Some(original) {
        return Err("Файл изменился. Откройте редактор заново.");
    }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut stream = fs::File::create_new(&tmp).map_err(|_| "Не удалось создать временный файл")?;
    let result = stream.write_all(&bytes).and_then(|_| stream.sync_all());
    drop(stream);
    if result.and_then(|_| fs::rename(&tmp, file)).is_err() {
        let _ = fs::remove_file(tmp);
        return Err("Не удалось записать файл");
    }
    Ok(())
}

mod editor {
    use super::*;
    use std::{
        ptr::{null, null_mut},
        sync::atomic::{AtomicBool, AtomicPtr, Ordering::SeqCst},
    };
    use windows_sys::{
        core::w,
        Win32::{
            Foundation::*,
            Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Controls::EM_SETLIMITTEXT, Input::KeyboardAndMouse::SetFocus,
                WindowsAndMessaging::*,
            },
        },
    };
    static OPEN: AtomicBool = AtomicBool::new(false);
    static WINDOW: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());
    const CLASS: *const u16 = w!("NeonTokyo.Events");
    const LIST: i32 = 100;
    const DATE: i32 = 101;
    const TIME: i32 = 102;
    const TITLE: i32 = 103;
    const ADD: i32 = 104;
    const SAVE: i32 = 105;
    const REMOVE: i32 = 106;
    const STATUS: i32 = 107;
    const REFRESH: i32 = 108;

    struct Form {
        items: Vec<Item>,
        font: HFONT,
        bg: HBRUSH,
        panel: HBRUSH,
    }
    thread_local! {static FORM:RefCell<Option<Form>>=const{RefCell::new(None)};}
    impl Drop for Form {
        fn drop(&mut self) {
            unsafe {
                for h in [self.font, self.bg, self.panel] {
                    if !h.is_null() {
                        DeleteObject(h);
                    }
                }
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    unsafe fn set(h: HWND, id: i32, text: &str) {
        SetWindowTextW(GetDlgItem(h, id), wide(text).as_ptr());
    }
    unsafe fn value(h: HWND, id: i32) -> String {
        let mut buf = [0u16; 400];
        let count = GetWindowTextW(GetDlgItem(h, id), buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..count.max(0) as usize])
            .trim()
            .to_owned()
    }
    unsafe fn list(h: HWND, selected: Option<usize>) {
        let pane = GetDlgItem(h, LIST);
        SendMessageW(pane, LB_RESETCONTENT, 0, 0);
        let rows = FORM.with_borrow(|f| f.as_ref().map(|f| f.items.clone()).unwrap_or_default());
        for (dt, title) in &rows {
            let label = wide(&format!(
                "  {}       {}",
                dt.format("%d.%m.%Y     %H:%M"),
                title
            ));
            SendMessageW(pane, LB_ADDSTRING, 0, label.as_ptr() as isize);
        }
        let first = rows.partition_point(|(at, _)| *at < super::super::local());
        SendMessageW(
            pane,
            LB_SETTOPINDEX,
            first.min(rows.len().saturating_sub(1)),
            0,
        );
        if let Some(i) = selected {
            SendMessageW(pane, LB_SETCURSEL, i, 0);
        }
        populate(h);
    }
    unsafe fn selected(h: HWND) -> Option<usize> {
        usize::try_from(SendMessageW(GetDlgItem(h, LIST), LB_GETCURSEL, 0, 0)).ok()
    }
    unsafe fn populate(h: HWND) {
        let item =
            selected(h).and_then(|i| FORM.with_borrow(|f| f.as_ref()?.items.get(i).cloned()));
        let update = item.is_some();
        let (dt, title) = item.unwrap_or_else(|| {
            (
                super::super::local() + chrono::Duration::minutes(30),
                String::new(),
            )
        });
        set(h, DATE, &dt.format("%d.%m.%Y").to_string());
        set(h, TIME, &dt.format("%H:%M").to_string());
        set(h, TITLE, &title);
        set(
            h,
            SAVE,
            if update {
                "Сохранить"
            } else {
                "Добавить"
            },
        );
        set(
            h,
            STATUS,
            if update {
                "Редактирование события"
            } else {
                "Новое событие"
            },
        );
    }
    unsafe fn refresh(h: HWND) {
        let entries = load();
        let invalid = entries.is_none();
        FORM.with_borrow_mut(|f| {
            if let Some(form) = f {
                form.items = entries.unwrap_or_default();
            }
        });
        list(h, None);
        if invalid {
            set(h, STATUS, "Ошибка events.json. Файл не перезаписан.");
        }
    }
    unsafe fn change(h: HWND, remove: bool) -> Result<(), &'static str> {
        let original =
            FORM.with_borrow(|f| f.as_ref().map(|f| f.items.clone()).unwrap_or_default());
        let mut items = original.clone();
        let index = selected(h).filter(|i| *i < items.len());
        let mut focus = None;
        if remove {
            let i = index.ok_or("Выберите событие в списке")?;
            let msg = wide(&format!("Удалить «{}»?", items[i].1));
            if MessageBoxW(
                h,
                msg.as_ptr(),
                w!("События"),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            ) != IDYES
            {
                return Ok(());
            }
            items.remove(i);
        } else {
            let day = NaiveDate::parse_from_str(&value(h, DATE), "%d.%m.%Y")
                .map_err(|_| "Укажите дату в формате ДД.ММ.ГГГГ")?;
            let time = NaiveTime::parse_from_str(&value(h, TIME), "%H:%M")
                .map_err(|_| "Укажите время в формате ЧЧ:ММ")?;
            let title = value(h, TITLE);
            if title.is_empty()
                || title.chars().count() > 160
                || title.chars().any(char::is_control)
            {
                return Err("Название должно содержать от 1 до 160 символов");
            }
            if let Some(i) = index {
                items.remove(i);
            }
            let item = (day.and_time(time), title);
            let i = items
                .binary_search(&item)
                .err()
                .ok_or("Такое событие уже есть")?;
            items.insert(i, item);
            focus = Some(i);
        }
        persist(&path(), &original, &items)?;
        FORM.with_borrow_mut(|f| {
            if let Some(form) = f {
                form.items = items;
            }
        });
        list(h, focus);
        set(
            h,
            STATUS,
            if remove {
                "Событие удалено"
            } else {
                "Сохранено на этом компьютере"
            },
        );
        Ok(())
    }
    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = (wp & 0xffff) as i32;
                match id {
                    LIST if wp >> 16 == LBN_SELCHANGE as usize => populate(h),
                    ADD => {
                        SendMessageW(GetDlgItem(h, LIST), LB_SETCURSEL, usize::MAX, 0);
                        populate(h);
                        SetFocus(GetDlgItem(h, TITLE));
                    }
                    SAVE | REMOVE | IDOK => {
                        if let Err(err) = change(h, id == REMOVE) {
                            set(h, STATUS, err)
                        }
                    }
                    IDCANCEL => {
                        DestroyWindow(h);
                    }
                    REFRESH => refresh(h),
                    _ => {}
                }
                0
            }
            WM_ERASEBKGND => {
                let mut rect = std::mem::zeroed();
                GetClientRect(h, &mut rect);
                FORM.with_borrow(|f| {
                    if let Some(f) = f {
                        FillRect(wp as HDC, &rect, f.bg);
                    }
                });
                1
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let dc = wp as HDC;
                let label = msg == WM_CTLCOLORSTATIC;
                SetBkColor(dc, if label { 0x261119 } else { 0x43263b });
                SetTextColor(dc, if label { 0xffb7e7 } else { 0xffffff });
                FORM.with_borrow(|f| {
                    f.as_ref()
                        .map_or(0, |f| (if label { f.bg } else { f.panel }) as isize)
                })
            }
            WM_DESTROY => {
                WINDOW.store(null_mut(), SeqCst);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
    pub(super) fn open(date: Option<NaiveDate>) {
        if OPEN.swap(true, SeqCst) {
            let h = WINDOW.load(SeqCst);
            if !h.is_null() {
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    SetForegroundWindow(h);
                }
            }
            return;
        }
        if std::thread::Builder::new()
            .name("neon-calendar".into())
            .spawn(move || {
                unsafe {
                    run(date);
                }
                OPEN.store(false, SeqCst);
            })
            .is_err()
        {
            OPEN.store(false, SeqCst);
        }
    }
    unsafe fn run(date: Option<NaiveDate>) {
        let module = GetModuleHandleW(null());
        let font = CreateFontW(
            -17,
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
        );
        let bg = CreateSolidBrush(0x261119);
        FORM.replace(Some(Form {
            items: Vec::new(),
            font,
            bg,
            panel: CreateSolidBrush(0x43263b),
        }));
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: CLASS,
            hbrBackground: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let area = crate::layer::area();
        let h = CreateWindowExW(
            0,
            CLASS,
            w!("Neon Tokyo    ·    События"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            area.x + (area.w - 610) / 2,
            area.y + (area.h - 480) / 2,
            610,
            480,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if h.is_null() {
            return;
        }
        WINDOW.store(h, SeqCst);
        let dark = 1i32;
        DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
        let child = |kind: *const u16, id: i32, title: &str, style: u32, x, y, w, hgt| {
            let control = CreateWindowExW(
                0,
                kind,
                wide(title).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                x,
                y,
                w,
                hgt,
                h,
                id as HMENU,
                module,
                null(),
            );
            SendMessageW(control, WM_SETFONT, font as usize, 1);
            control
        };
        let row = |text: &str, x, y, w| child(w!("STATIC"), 0, text, 0, x, y, w, 24);
        row("СОБЫТИЯ    /    ЛОКАЛЬНОЕ ВРЕМЯ", 24, 16, 455);
        child(
            w!("BUTTON"),
            REFRESH,
            "Обновить",
            WS_TABSTOP,
            458,
            10,
            110,
            30,
        );
        child(
            w!("LISTBOX"),
            LIST,
            "",
            WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY as u32,
            24,
            49,
            544,
            150,
        );
        row("Дата   ДД.ММ.ГГГГ", 24, 210, 210);
        row("Время   ЧЧ:ММ", 235, 210, 170);
        child(
            w!("BUTTON"),
            ADD,
            "Новое событие",
            WS_TABSTOP,
            412,
            224,
            156,
            40,
        );
        let edit = |id, x, y, w, limit| {
            let el = child(
                w!("EDIT"),
                id,
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                x,
                y,
                w,
                30,
            );
            SendMessageW(el, EM_SETLIMITTEXT, limit, 0);
        };
        edit(DATE, 24, 234, 189, 10);
        edit(TIME, 235, 234, 156, 5);
        row("Название", 24, 276, 150);
        edit(TITLE, 24, 300, 544, 320);
        child(
            w!("BUTTON"),
            REMOVE,
            "Удалить",
            WS_TABSTOP,
            24,
            346,
            146,
            36,
        );
        child(
            w!("BUTTON"),
            SAVE,
            "Добавить",
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            389,
            346,
            179,
            36,
        );
        child(w!("STATIC"), STATUS, "", 0, 24, 397, 544, 26);
        refresh(h);
        if let Some(day) = date {
            let selected = FORM.with_borrow(|f| {
                f.as_ref()?
                    .items
                    .iter()
                    .position(|(dt, _)| dt.date() == day)
            });
            if let Some(index) = selected {
                list(h, Some(index))
            } else {
                set(h, DATE, &day.format("%d.%m.%Y").to_string());
                if day != super::super::local().date() {
                    set(h, TIME, "09:00");
                }
            }
        }
        ShowWindow(h, SW_SHOWNORMAL);
        SetForegroundWindow(h);
        SetFocus(GetDlgItem(h, TITLE));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        UnregisterClassW(CLASS, module);
        FORM.replace(None);
    }
}
#[derive(Default)]
struct Agenda {
    items: Vec<Item>,
    delivered: BTreeSet<Item>,
    reminded: BTreeSet<Item>,
    invalid: bool,
    next: Option<Instant>,
    reload: Option<Instant>,
    timer: Option<Instant>,
    minute: Option<NaiveDateTime>,
}
thread_local! {static AGENDA:RefCell<Agenda>=RefCell::new(Agenda::default());}
impl Agenda {
    fn update(
        &mut self,
        instant: Instant,
        now: NaiveDateTime,
        changed: Option<Option<Vec<Item>>>,
    ) -> (bool, Vec<String>) {
        let mut notices = Vec::new();
        let mut repaint = false;
        if let Some(data) = changed {
            repaint = self.invalid != data.is_none();
            self.invalid = data.is_none();
            if let Some(items) = data {
                repaint |= items != self.items;
                self.items = items;
            }
        }
        if repaint || self.minute != Some(now) {
            // Recover a missed minute after a short sleep without flooding
            // the desktop with old events when the machine wakes up.
            let since = self
                .minute
                .filter(|t| *t <= now)
                .unwrap_or(now)
                .max(now - chrono::Duration::minutes(10));
            self.minute = Some(now);
            self.delivered.retain(|(date, _)| *date >= since);
            self.reminded.retain(|(date, _)| *date >= now);
            let soon = now + chrono::Duration::minutes(10);
            for item in self
                .items
                .iter()
                .filter(|(at, _)| *at >= since && *at <= soon)
            {
                if item.0 <= now {
                    if self.delivered.insert(item.clone()) {
                        notices.push(format!("{} · {}", item.0.format("%H:%M"), item.1));
                    }
                } else if item.0 == soon && self.reminded.insert(item.clone()) {
                    notices.push(format!("Через 10 мин · {}", item.1));
                }
            }
        }
        if self.timer.is_some_and(|end| instant >= end) {
            self.timer = None;
            notices.push("25 минут прошло · Пора отдохнуть".into());
            repaint = true;
        }
        (repaint, notices)
    }
}
pub(crate) fn tick() -> (bool, Vec<String>) {
    AGENDA.with_borrow_mut(|agenda| {
        let now = Instant::now();
        if agenda.next.is_some_and(|next| now < next) {
            return (false, Vec::new());
        }
        agenda.next = Some(now + Duration::from_secs(1));
        let data = if agenda.reload.is_none_or(|at| now >= at) {
            agenda.reload = Some(now + Duration::from_secs(5));
            Some(load())
        } else {
            None
        };
        let (changed, messages) = agenda.update(now, super::local(), data);
        let page = super::card_page(0);
        (
            (page > 0 && changed) || (page == 2 && agenda.timer.is_some()),
            messages,
        )
    })
}
pub(super) fn has_date(date: NaiveDate) -> bool {
    AGENDA.with_borrow(|a| a.items.iter().any(|(at, _)| at.date() == date))
}
pub(super) fn toggle_timer() {
    AGENDA.with_borrow_mut(|a| {
        if a.timer.take().is_none() {
            a.timer = Some(Instant::now() + Duration::from_secs(1500));
        }
    });
}
pub(super) fn draw(fonts: &Fonts, b: &mut Pixmap, t: Transform) {
    let s = b.width() as f32 / 412.;
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    AGENDA.with_borrow(|a| {
        let now = super::local();
        label(b, "События", 68., 26., 18., WHITE);
        label(
            b,
            &now.format(if fonts.options.clock_12h {
                "%d.%m  %I:%M %p"
            } else {
                "%d.%m    %H:%M"
            })
            .to_string(),
            322.,
            26.,
            15.,
            LILAC,
        );
        let mut count = 0;
        for (i, (date, title)) in a
            .items
            .iter()
            .filter(|(at, _)| *at >= now)
            .take(2)
            .enumerate()
        {
            count += 1;
            let y = 56. + 28. * i as f32;
            label(
                b,
                &date
                    .format(if fonts.options.clock_12h {
                        "%d.%m  %I:%M %p"
                    } else {
                        "%d.%m  %H:%M"
                    })
                    .to_string(),
                77.,
                y,
                14.,
                ICE,
            );
            let mut shown = String::new();
            let mut width = 0.;
            for ch in title.chars() {
                width += super::advance(&fonts.semibold, ch, 15. * s);
                if width > 220. * s {
                    shown.push('…');
                    break;
                }
                shown.push(ch);
            }
            label(b, &shown, 263., y, 15., WHITE);
        }
        if count == 0 {
            label(b, "Нет ближайших событий", 206., 58., 16., PALE);
            label(b, "ПКМ → Редактировать события", 206., 82., 14., LILAC);
        }
        label(
            b,
            if a.invalid {
                "Ошибка events.json"
            } else {
                "Таймер отдыха"
            },
            106.,
            124.,
            15.,
            if a.invalid { PINK } else { PALE },
        );
        let button = round(208., 108., 182., 32., 13.);
        fill(b, &button, &solid([102, 68, 146, 130]), t);
        super::line(b, &button, &edge(390., 0.), 1., t);
        let action = a.timer.map_or_else(
            || "Старт   ·   25 мин".into(),
            |end| {
                let remaining = end
                    .saturating_duration_since(Instant::now())
                    .as_secs_f32()
                    .ceil() as u64;
                format!("Отмена   ·   {:02}:{:02}", remaining / 60, remaining % 60)
            },
        );
        label(b, &action, 299., 124., 15., WHITE);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agenda_parses_and_deduplicates() {
        let one = r#"{"date":"2026-12-29","time":"15:30","title":"Встреча"}"#;
        assert!(parse(&format!("[{}]", one.replace("15:30", "25:30"))).is_none());
        let list = parse(&format!("[{one},{one}]")).unwrap();
        assert_eq!(list.len(), 1);
        let now = list[0].0;
        let t = Instant::now();
        let mut a = Agenda::default();
        assert_eq!(a.update(t, now, Some(Some(list.clone()))).1.len(), 1);
        assert!(a.update(t, now, Some(None)).1.is_empty());
        assert_eq!(a.items, list);
        assert!(a.update(t, now, Some(Some(list))).1.is_empty());
    }
    #[test]
    fn editor_atomic_roundtrip_and_external_change() {
        let dir = std::env::temp_dir().join(format!(
            "neon-events-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("events.json");
        let items = vec![(super::super::local(), "Новая запись".to_string())];
        persist(&path, &[], &items).unwrap();
        assert_eq!(read(&path).unwrap(), items);
        let mut edited = items.clone();
        edited[0].1 = "Изменено".into();
        persist(&path, &items, &edited).unwrap();
        assert!(persist(&path, &items, &[]).is_err());
        assert_eq!(read(&path).unwrap(), edited);
        persist(&path, &edited, &[]).unwrap();
        assert_eq!(read(&path), Some(Vec::new()));
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn reminder_then_resume_once() {
        let mut a = Agenda::default();
        let now = super::super::local();
        let event = now + chrono::Duration::minutes(10);
        let t = Instant::now();
        let items = vec![(event, "Сбор".to_string())];
        let first = a.update(t, now, Some(Some(items)));
        assert_eq!(first.1, ["Через 10 мин · Сбор"]);
        assert!(a.update(t, now, None).1.is_empty());
        assert_eq!(
            a.update(t, event + chrono::Duration::minutes(2), None)
                .1
                .len(),
            1
        );
        assert!(a
            .update(t, event + chrono::Duration::minutes(3), None)
            .1
            .is_empty());
    }
    #[test]
    fn timer_only_once() {
        let now = super::super::local();
        let t = Instant::now();
        let mut a = Agenda {
            timer: Some(t + Duration::from_secs(25)),
            ..Agenda::default()
        };
        assert!(a.update(t, now, None).1.is_empty());
        assert_eq!(a.update(t + Duration::from_secs(25), now, None).1.len(), 1);
        assert!(a
            .update(t + Duration::from_secs(30), now, None)
            .1
            .is_empty());
    }
}
