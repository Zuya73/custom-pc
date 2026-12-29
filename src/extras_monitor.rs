use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME},
    System::{ProcessStatus::*, Threading::*},
};
#[derive(Clone, Default)]
pub(super) struct Processes {
    pub(super) rows: Arc<Vec<Row>>,
    previous: Arc<HashMap<(u32, u64), u64>>,
    at: Option<Instant>,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) name: String,
    pub(super) cpu: Option<u32>,
    pub(super) mib: u64,
}
fn number(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}
fn usage(last: Option<u64>, current: u64, ticks: f64) -> Option<u32> {
    if ticks <= 0. {
        return None;
    }
    Some(
        (current.checked_sub(last?)? as f64 / ticks * 1000.)
            .round()
            .clamp(0., 1000.) as u32,
    )
}
impl Processes {
    pub(super) fn update(&mut self) {
        let now = Instant::now();
        let ticks = self.at.map_or(0., |t| {
            (now - t).as_secs_f64()
                * 10_000_000.
                * std::thread::available_parallelism().map_or(1, usize::from) as f64
        });
        let mut pids = [0u32; 4096];
        let mut bytes = 0;
        let mut next = HashMap::new();
        let mut rows = Vec::new();
        unsafe {
            if K32EnumProcesses(
                pids.as_mut_ptr(),
                std::mem::size_of_val(&pids) as u32,
                &mut bytes,
            ) != 0
            {
                for &pid in pids.iter().take(bytes as usize / 4).filter(|&&id| id != 0) {
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if h.is_null() {
                        continue;
                    }
                    let mut times: [FILETIME; 4] = std::mem::zeroed();
                    let mut mem: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                    mem.cb = std::mem::size_of_val(&mem) as u32;
                    let mut name = [0u16; 1024];
                    let mut len = name.len() as u32;
                    let ok = GetProcessTimes(
                        h,
                        &mut times[0],
                        &mut times[1],
                        &mut times[2],
                        &mut times[3],
                    ) != 0
                        && K32GetProcessMemoryInfo(h, &mut mem, mem.cb) != 0
                        && QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut len) != 0;
                    CloseHandle(h);
                    if !ok {
                        continue;
                    }
                    let key = (pid, number(times[0]));
                    let count = number(times[2]) + number(times[3]);
                    let cpu = usage(self.previous.get(&key).copied(), count, ticks);
                    next.insert(key, count);
                    let path = String::from_utf16_lossy(&name[..len as usize]);
                    let name = path
                        .rsplit('\\')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(".exe")
                        .to_owned();
                    rows.push(Row {
                        name,
                        cpu,
                        mib: (mem.WorkingSetSize >> 20) as u64,
                    });
                }
            }
        }
        self.at = Some(now);
        self.previous = Arc::new(next);
        self.rows = Arc::new(rows);
    }
    pub(super) fn draw(&self, b: &mut Pixmap, fonts: &Fonts, by_memory: bool) {
        let mut rows = self.rows.iter().collect::<Vec<_>>();
        rows.sort_unstable_by_key(|r| {
            std::cmp::Reverse(if by_memory {
                (r.mib, u64::from(r.cpu.unwrap_or_default()))
            } else {
                (u64::from(r.cpu.unwrap_or_default()), r.mib)
            })
        });
        let s = b.width() as f32 / 412.;
        let t = |b: &mut Pixmap, txt: &str, x: f32, y: f32, c| {
            text(b, &fonts.semibold, txt, (x * s, y * s), 15. * s, 0., c)
        };
        if rows.is_empty() {
            t(b, "Ожидание данных Windows", 206., 94., PALE)
        }
        for (i, p) in rows.iter().take(3).enumerate() {
            let y = 69. + 28. * i as f32;
            t(b, &shorten(fonts, &p.name, s, 160.), 116., y, WHITE);
            t(b, &format!("{} МБ", p.mib), 256., y, ICE);
            t(
                b,
                &p.cpu
                    .map_or_else(|| "—".into(), |v| format!("{},{}%", v / 10, v % 10)),
                352.,
                y,
                PINK,
            );
        }
    }
}
pub(super) fn cooling(b: &mut Pixmap, fonts: &Fonts, stats: &Snapshot) {
    let s = b.width() as f32 / 412.;
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), 15. * s, 0., c)
    };
    for j in 0..2 {
        let x = 114. + j as f32 * 184.;
        let watts = stats.power[j].map_or_else(|| "—".into(), |w| format!("{w} Вт"));
        label(
            b,
            &format!("{}   {watts}", ["CPU", "GPU"][j]),
            x,
            69.,
            [ICE, PINK][j],
        );
        for i in 0..2 {
            let k = j + i * 2;
            let name = ["CHA1", "CHA2", "CHA4", "CHA6"][k];
            let rpm = stats.fans[k].map_or_else(|| "—".into(), |v| v.to_string());
            label(b, name, x - 42., 97. + 27. * i as f32, LILAC);
            label(b, &rpm, x + 43., 97. + 27. * i as f32, WHITE);
        }
    }
}
#[test]
fn process_time_guards_pid_reuse() {
    assert_eq!(usage(None, 101, 100.), None);
    assert_eq!(usage(Some(100), 90, 100.), None);
    assert_eq!(usage(Some(100), 125, 100.), Some(250));
}
#[test]
#[ignore = "reads Windows process counters only"]
fn process_metadata() {
    let mut p = Processes::default();
    p.update();
    assert!(!p.rows.is_empty());
    p.update();
    assert!(p.rows.iter().any(|r| r.cpu.is_some()));
}
