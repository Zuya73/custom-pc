use super::*;
fn label(b: &mut Pixmap, f: &Fonts, x: f32, y: f32, txt: &str, ink: crate::draw::Ink) {
    let s = b.width() as f32 / 412.;
    text(b, &f.semibold, txt, (x * s, y * s), 14. * s, 0., ink)
}
fn bar(b: &mut Pixmap, x: f32, y: f32, width: f32, pct: Option<u32>) {
    let t = Transform::from_scale(b.width() as f32 / 412., b.height() as f32 / 154.);
    fill(
        b,
        &round(x, y, width, 6., 3.),
        &solid([132, 116, 188, 66]),
        t,
    );
    if let Some(v) = pct.filter(|v| *v > 0) {
        fill(
            b,
            &round(x, y, (width * v.min(100) as f32 / 100.).max(2.), 6., 3.),
            &gradient(x, y, width, 0., &[ICE, LILAC, PINK]),
            t,
        )
    }
}
pub(super) fn disks(b: &mut Pixmap, f: &Fonts, s: &Snapshot) {
    let rows = s
        .volumes
        .iter()
        .zip(s.disk_activity)
        .filter_map(|(volume, activity)| Some((volume.as_ref()?.0, activity?)));
    for (i, (letter, active)) in rows.enumerate() {
        let x = 28. + 182. * (i % 2) as f32;
        let y = 66. + 43. * (i / 2) as f32;
        label(b, f, x + 13., y, &format!("{letter}:"), ICE);
        label(b, f, x + 146., y, &format!("{active}%"), WHITE);
        bar(b, x + 3., y + 14., 167., Some(active));
    }
}
pub(super) fn physical(b: &mut Pixmap, f: &Fonts, s: &Snapshot) {
    let rows = s
        .drives
        .iter()
        .zip(s.drive_secondary)
        .enumerate()
        .filter_map(|(i, (a, b))| {
            let temp = match (*a, b) {
                (Some(x), Some(y)) => format!("{x}° / {y}°"),
                (Some(x), None) | (None, Some(x)) => format!("{x} °C"),
                _ => return None,
            };
            Some((i + 1, temp))
        });
    for (i, (n, temp)) in rows.enumerate() {
        let x = 70. + 181. * (i % 2) as f32;
        let y = 74. + 42. * (i / 2) as f32;
        label(b, f, x, y, &format!("Диск {n}"), ICE);
        label(b, f, x + 90., y, &temp, WHITE);
    }
}
pub(super) fn battery(b: &mut Pixmap, f: &Fonts, s: &Snapshot, sample: &Sample) {
    let levels: Vec<_> = sample
        .batteries
        .iter()
        .filter_map(|line| {
            line.rsplit_once("  ·  ")?
                .1
                .split_whitespace()
                .next()?
                .parse::<u32>()
                .ok()
        })
        .collect();
    let low = levels.iter().filter(|v| **v <= 20).count();
    let charge = s.battery.map(|v| format!("{v}%"));
    for (i, (name, v, ink)) in [
        ("Батарея ПК", charge, ICE),
        ("Устройства", Some(levels.len().to_string()), LILAC),
        ("≤ 20 %", Some(low.to_string()), PINK),
    ]
    .into_iter()
    .filter_map(|(name, v, ink)| Some((name, v?, ink)))
    .enumerate()
    {
        let x = if s.battery.is_some() {
            85. + 121. * i as f32
        } else {
            115. + 182. * i as f32
        };
        label(b, f, x, 73., name, PALE);
        let scale = b.width() as f32 / 412.;
        text(
            b,
            &f.semibold,
            &v,
            (x * scale, 108. * scale),
            25. * scale,
            0.,
            ink,
        );
    }
}
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Folder {
    pub(super) partial: usize,
    pub(super) files: usize,
    pub(super) bytes: u64,
    pub(super) pending: u64,
}
impl Folder {
    pub(super) fn record(&mut self, len: u64, name: &std::ffi::OsStr) {
        let ext = std::path::Path::new(name).extension().unwrap_or_default();
        if ["part", "crdownload", "download"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
        {
            self.partial += 1;
            self.pending = self.pending.saturating_add(len)
        } else {
            self.files += 1;
            self.bytes = self.bytes.saturating_add(len)
        }
    }
}
fn size(bytes: u64) -> String {
    let mut v = bytes as f64;
    let mut unit = "Б";
    for next in ["КБ", "МБ", "ГБ", "ТБ"] {
        if v < 1024. {
            break;
        }
        unit = next;
        v /= 1024.;
    }
    format!("{v:.1} {unit}").replace('.', ",")
}
pub(super) fn folder(b: &mut Pixmap, f: &Fonts, s: &Sample) {
    if s.downloads.is_none() {
        label(b, f, 206., 93., "Папка загрузок недоступна", PALE);
        return;
    }
    let d = &s.folder;
    for (j, (title, count, bytes, ink)) in [
        ("Файлы", d.files, d.bytes, ICE),
        ("Частичные", d.partial, d.pending, PINK),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 72. + 42. * j as f32;
        label(b, f, 83., y, title, ink);
        label(b, f, 205., y, &count.to_string(), WHITE);
        label(b, f, 324., y, &size(bytes), PALE);
    }
}
pub(super) fn audio(b: &mut Pixmap, f: &Fonts, rows: &[crate::dock::MixRow]) {
    let mut rows: Vec<_> = rows.iter().collect();
    rows.sort_by_key(|r| {
        (
            !r.name.to_ascii_lowercase().starts_with("discord"),
            !r.active,
        )
    });
    if rows.is_empty() {
        label(b, f, 206., 95., "Нет доступных аудиосессий", PALE)
    }
    for (i, row) in rows.iter().take(3).enumerate() {
        let y = 69. + 28. * i as f32;
        let name = shorten(f, &row.name, b.width() as f32 / 412., 146.);
        label(b, f, 108., y, &name, if row.active { WHITE } else { PALE });
        bar(
            b,
            198.,
            y - 2.,
            103.,
            (!row.muted).then_some(u32::from(row.level)),
        );
        let v = if row.muted {
            "Выкл.".into()
        } else {
            format!("{}%", row.level)
        };
        label(b, f, 352., y, &v, if row.muted { PINK } else { ICE })
    }
}
#[test]
fn separates_partial_downloads() {
    let mut d = Folder::default();
    d.record(456, "a.CrDownload".as_ref());
    d.record(300, "a.part.zip".as_ref());
    d.record(1000, "a.part".as_ref());
    assert_eq!((d.files, d.bytes, d.partial, d.pending), (1, 300, 2, 1456));
}
