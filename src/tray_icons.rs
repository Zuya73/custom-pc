//! Only cached Explorer icons. Registry paths are labels, never opened or run.
use std::ptr::{null, null_mut};
use tiny_skia::Pixmap;
use windows_sys::{core::w, Win32::System::Registry::*};

struct Root(HKEY);
impl Drop for Root {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
struct Record {
    tooltip: String,
    stem: String,
    title: String,
    product: String,
    guid: String,
    png: Vec<u8>,
}
fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn compact(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}
impl Root {
    fn open() -> Option<Self> {
        let mut key = null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Control Panel\NotifyIconSettings"),
                0,
                KEY_READ,
                &mut key,
            )
        };
        (status == 0).then(|| Self(key))
    }
    fn value(&self, sub: &[u16], field: *const u16, flags: u32) -> Option<Vec<u8>> {
        let mut size = 0;
        unsafe {
            if RegGetValueW(
                self.0,
                sub.as_ptr(),
                field,
                flags,
                null_mut(),
                null_mut(),
                &mut size,
            ) != 0
                || size == 0
                || size > 1_048_576
            {
                return None;
            }
            let mut data = vec![0; size as usize];
            if RegGetValueW(
                self.0,
                sub.as_ptr(),
                field,
                flags,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            ) != 0
            {
                return None;
            }
            data.truncate(size as usize);
            Some(data)
        }
    }
    fn label(&self, sub: &[u16], field: *const u16) -> String {
        let bytes = self.value(sub, field, RRF_RT_REG_SZ).unwrap_or_default();
        let words: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .take_while(|w| *w != 0)
            .collect();
        String::from_utf16_lossy(&words)
    }
    fn records(&self) -> Vec<Record> {
        let mut records = Vec::new();
        let mut bytes = 0;
        for i in 0..4096 {
            let mut sub = [0; 257];
            let mut len = sub.len() as u32;
            if unsafe {
                RegEnumKeyExW(
                    self.0,
                    i,
                    sub.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            } != 0
            {
                break;
            }
            let Some(png) = self.value(&sub, w!("IconSnapshot"), RRF_RT_REG_BINARY) else {
                continue;
            };
            if !valid(&png) {
                continue;
            }
            bytes += png.len();
            if bytes > 16_777_216 {
                break;
            }
            let tooltip = self.label(&sub, w!("InitialTooltip"));
            let title = first_line(&tooltip);
            let tooltip = normalize(&tooltip);
            let exe = normalize(&self.label(&sub, w!("ExecutablePath")));
            let product = product_label(&exe);
            let guid = normalize(&self.label(&sub, w!("IconGuid")));
            let stem = std::path::Path::new(&exe)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            records.push(Record {
                tooltip,
                title,
                stem,
                product,
                guid,
                png,
            });
        }
        records
    }
}
fn valid(png: &[u8]) -> bool {
    png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && png.len() >= 24
        && png[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|v| (1..=512).contains(&u32::from_be_bytes(*v)))
}
fn first_line(s: &str) -> String {
    normalize(s.lines().next().unwrap_or_default())
}
// Prefer the parent app directory over a dotted version folder. Never read an executable.
fn product_label(exe: &str) -> String {
    let mut parts = exe.rsplit(['\\', '/']).skip(1);
    let dir = parts.next().unwrap_or_default();
    let version = dir.trim_start_matches('v');
    let name = if version.contains('.')
        && version
            .split('.')
            .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
    {
        parts.next().unwrap_or_default()
    } else {
        dir
    };
    compact(name)
}
fn select<'a>(name: &str, records: &'a [Record]) -> Option<&'a [u8]> {
    let title = first_line(name);
    let name = normalize(name);
    let key = compact(&name);
    let eject = title.starts_with("безопасное извлечение устройств")
        || title.starts_with("safely remove hardware");
    if key.is_empty() {
        return None;
    }
    let mut best = 0;
    let mut candidate = None;
    for r in records {
        let rank = if name == r.tooltip {
            6
        } else if key == compact(&r.tooltip) {
            5
        } else if (eject
            && r.stem == "explorer"
            && r.guid == "{7820ae78-23e3-4229-82c1-e41cb67d5b9c}")
            || (title.chars().count() >= 5 && title == r.title)
        {
            4
        } else if key == compact(&r.stem) {
            3
        } else if key.chars().count() >= 5 && key == r.product {
            2
        } else if key.chars().count() >= 5
            && r.stem.split(['-', '_', ' ']).next() == Some(name.as_str())
        {
            1
        } else {
            continue;
        };
        if rank > best {
            candidate = Some(r.png.as_slice());
            best = rank;
        } else if rank == best && candidate != Some(r.png.as_slice()) {
            candidate = None;
        }
    }
    candidate
}
pub fn load(names: &[String]) -> Vec<Option<Pixmap>> {
    let records = Root::open().map(|root| root.records()).unwrap_or_default();
    names
        .iter()
        .map(|s| {
            let name = normalize(s);
            if name == "neon tokyo" || name.starts_with("neon tokyo ·") {
                return Some(crate::draw::logo());
            }
            Pixmap::decode_png(select(s, &records)?).ok()
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_and_exact() {
        let rec = |s: &str, t: &str, i: u8| Record {
            tooltip: t.into(),
            title: first_line(t),
            product: String::new(),
            guid: String::new(),
            stem: s.into(),
            png: vec![i],
        };
        let mut rows = vec![rec("widget-one", "", 1), rec("widget-two", "", 2)];
        assert!(select("widget", &rows).is_none());
        rows.push(rec("app", "widget", 3));
        assert_eq!(select("widget", &rows), Some([3u8].as_slice()));
        assert_eq!(select("widget one", &rows), Some([1u8].as_slice()));
        assert!(select("wid", &rows).is_none());
        assert!(!valid(b"not png"));
        let mut active = rec("agent", "shield plus 2.0\nstarting", 4);
        active.product = product_label(r"C:\apps\example app\1.2.3\agent.exe");
        rows.push(active);
        assert_eq!(
            select("Shield Plus 2.0\nRunning", &rows),
            Some([4u8].as_slice())
        );
        assert_eq!(select("Example App", &rows), Some([4u8].as_slice()));
        rows.push(rec("other", "shield plus 2.0\npaused", 5));
        assert!(select("Shield Plus 2.0\nRunning", &rows).is_none());
    }
    #[test]
    #[ignore = "read-only check of user-provided UIA labels against cached tray PNGs"]
    fn local_matches() {
        let labels = std::env::var("NEON_TEST_TRAY").unwrap_or_default();
        if labels.is_empty() {
            return;
        }
        let names = labels.split('|').map(str::to_owned).collect::<Vec<_>>();
        let icons = load(&names);
        println!(
            "{} icons for {} labels",
            icons.iter().flatten().count(),
            names.len()
        );
        for (i, p) in icons.iter().enumerate() {
            assert!(p.is_some(), "missing icon index {i}");
        }
    }
}
