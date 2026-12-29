use std::{
    sync::atomic::Ordering::SeqCst,
    time::{Duration, Instant},
};
#[derive(serde::Deserialize, Default, PartialEq, Clone)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub liked: bool,
    pub playing: bool,
    pub mask: u8,
    pub key: String,
    #[serde(default)]
    pub accent: Option<[u8; 3]>,
    #[serde(default)]
    pub art: String,
    #[serde(default)]
    pub cover_id: Option<u32>,
    #[serde(skip)]
    pub cover: Option<std::rc::Rc<tiny_skia::Pixmap>>,
    #[serde(default)]
    pub progress: Option<u16>,
    #[serde(default)]
    pub repeat: bool,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(skip)]
    pub page: usize,
    #[serde(skip)]
    pub lines: Option<std::rc::Rc<Vec<String>>>,
    #[serde(skip)]
    pub line: usize,
}
pub(crate) const BUTTON_X: [i32; 6] = [105, 172, 239, 306, 44, 368];
pub(crate) fn button_at(x: i32, y: i32) -> Option<usize> {
    if !(94..=141).contains(&y) {
        return None;
    }
    BUTTON_X.iter().position(|v| (x - *v).abs() <= 26)
}
pub struct Music {
    link: Option<crate::link::Link>,
    album: Option<crate::link::Cover>,
    pub track: Track,
    seq: u32,
    last: Instant,
    next: Instant,
    started: Instant,
    retry: Instant,
    last_toggle: Option<(usize, Instant)>,
}
impl Music {
    pub fn new() -> Self {
        Self {
            link: crate::link::Link::open(),
            album: crate::link::Cover::open(),
            track: Track::default(),
            seq: 0,
            last: Instant::now(),
            next: Instant::now(),
            started: Instant::now(),
            retry: Instant::now() + Duration::from_secs(2),
            last_toggle: None,
        }
    }
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        if now < self.next {
            return false;
        }
        self.next = now + Duration::from_millis(80);
        if (self.link.is_none() || self.album.is_none()) && now >= self.retry {
            self.retry = now + Duration::from_secs(2);
            self.link = self.link.take().or_else(crate::link::Link::open);
            self.album = self.album.take().or_else(crate::link::Cover::open);
        }
        if let Some((seq, b)) = self
            .link
            .as_ref()
            .filter(|l| l.data().seq.load(SeqCst) != self.seq)
            .and_then(|l| l.read())
        {
            if seq != self.seq {
                self.seq = seq;
                if let Ok(mut t) = serde_json::from_slice::<Track>(&b) {
                    self.last = now;
                    if let Some(id) = t.cover_id {
                        t.cover = load_cover(&self.track, id, || self.album.as_ref()?.read());
                    }
                    if t.key != self.track.key {
                        self.last_toggle = None;
                        self.started = now;
                    } else {
                        t.lines = self.track.lines.clone();
                        t.line = self.track.line;
                    }
                    if t.title.chars().count() > 15 || t.artist.chars().count() > 24 {
                        t.page = (self.started.elapsed().as_secs() / 4) as usize;
                    }
                    let changed = t != self.track;
                    self.track = t;
                    return changed;
                }
            }
        }
        if self.last.elapsed() > Duration::from_secs(5) && self.track != Track::default() {
            self.track = Track::default();
            return true;
        }
        false
    }
    pub fn scroll_text(&mut self, forward: bool) {
        if let Some(lines) = &self.track.lines {
            let i = &mut self.track.line;
            *i = if forward {
                (*i + 2).min(lines.len().saturating_sub(1) / 2 * 2)
            } else {
                i.saturating_sub(2)
            };
        }
    }
    pub fn text_file(&mut self, edit: bool) -> std::io::Result<()> {
        use std::{
            fs,
            io::{Error, ErrorKind, Read},
        };
        if !edit && self.track.lines.take().is_some() {
            return Ok(());
        }
        if self.track.title.is_empty() {
            return Err(ErrorKind::NotFound.into());
        }
        let dir = crate::config::folder().join("lyrics");
        let path = dir.join(track_filename(&self.track.key));
        if edit {
            fs::create_dir_all(&dir)?;
            if let Err(e) = fs::File::create_new(&path) {
                if e.kind() != ErrorKind::AlreadyExists {
                    return Err(e);
                }
            }
            let root = std::env::var_os("SystemRoot").ok_or(Error::from(ErrorKind::NotFound))?;
            std::process::Command::new(
                std::path::PathBuf::from(root)
                    .join("System32")
                    .join("notepad.exe"),
            )
            .arg(path)
            .spawn()?;
        } else {
            let mut raw = String::new();
            fs::File::open(path)?.take(65536).read_to_string(&mut raw)?;
            let lines = wrap_lines(&raw);
            if lines.is_empty() {
                return Err(ErrorKind::InvalidData.into());
            }
            self.track.lines = Some(std::rc::Rc::new(lines));
            self.track.line = 0;
        }
        Ok(())
    }
    pub fn press(&mut self, x: i32, y: i32) -> bool {
        if self.track.mask & 64 != 0 && (75..=93).contains(&y) && (36..=376).contains(&x) {
            if self.last.elapsed() < Duration::from_secs(5) {
                if let Some(link) = &self.link {
                    let fraction = ((x - 36) * 1000 / 340) as u32;
                    let cmd = crate::link::seek_command(&self.track.key, fraction);
                    let _ = link.data().cmd.compare_exchange(0, cmd, SeqCst, SeqCst);
                }
            }
            return true;
        }
        let Some(i) = button_at(x, y) else {
            return false;
        };
        if self.track.mask & (1 << i) != 0 {
            if let Some(link) = &self.link {
                if self.last.elapsed() < Duration::from_secs(5) {
                    // Suppress accidental double toggles without blocking a second Previous.
                    let toggle = matches!(i, 1 | 3..=5);
                    if toggle
                        && self.last_toggle.is_some_and(|(button, at)| {
                            button == i && at.elapsed() < Duration::from_millis(260)
                        })
                    {
                        return true;
                    }
                    if link
                        .data()
                        .cmd
                        .compare_exchange(
                            0,
                            crate::link::command_tag(&self.track.key) | i as u32,
                            SeqCst,
                            SeqCst,
                        )
                        .is_ok()
                        && toggle
                    {
                        self.last_toggle = Some((i, Instant::now()));
                    }
                }
            }
        }
        true
    }
}

#[test]
#[ignore = "reads the active extension when NEON_LIVE_MUSIC is set"]
fn bridge_health() {
    if std::env::var_os("NEON_LIVE_MUSIC").is_none() {
        return;
    }
    let mut music = Music::new();
    for _ in 0..28 {
        std::thread::sleep(Duration::from_millis(100));
        if music.tick() && music.track.mask != 0 {
            break;
        }
    }
    println!(
        "controls={} progress={:?} art={} playing={}",
        music.track.mask,
        music.track.progress,
        !music.track.art.is_empty(),
        music.track.playing
    );
    assert!(!music.track.key.is_empty() && music.track.mask & 2 != 0);
}

fn load_cover(
    previous: &Track,
    id: u32,
    read: impl FnOnce() -> Option<(u32, Vec<u8>)>,
) -> Option<std::rc::Rc<tiny_skia::Pixmap>> {
    if previous.cover_id == Some(id) && previous.cover.is_some() {
        return previous.cover.clone();
    }
    let (_, raw) = read().filter(|(seq, _)| *seq == id)?;
    decode_cover(&raw).map(std::rc::Rc::new)
}

#[test]
fn legacy_and_late_cover() {
    let mut previous: Track = serde_json::from_str(
        r#"{"title":"A","artist":"B","liked":false,"playing":true,"mask":15,"key":"A|B"}"#,
    )
    .unwrap();
    assert!(previous.cover_id.is_none());
    previous.cover_id = Some(6);
    let bytes = || b"4689ce".repeat(crate::link::COVER_SIZE.pow(2));
    assert!(load_cover(&previous, 6, || Some((4, bytes()))).is_none());
    previous.cover = load_cover(&previous, 6, || Some((6, bytes())));
    let cached = load_cover(&previous, 6, || panic!("cache miss")).unwrap();
    assert!(std::rc::Rc::ptr_eq(
        &cached,
        previous.cover.as_ref().unwrap()
    ));
}

fn decode_cover(raw: &[u8]) -> Option<tiny_skia::Pixmap> {
    let side = crate::link::COVER_SIZE;
    if raw.len() != side * side * 6 || !raw.is_ascii() {
        return None;
    }
    let mut image = tiny_skia::Pixmap::new(side as u32, side as u32)?;
    for (n, (dest, src)) in image
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(raw.as_chunks::<6>().0)
        .enumerate()
    {
        let x = (n % side) as f32 + 0.5;
        let y = (n / side) as f32 + 0.5;
        let dx = (x - x.clamp(14., side as f32 - 14.)).abs();
        let dy = (y - y.clamp(14., side as f32 - 14.)).abs();
        let alpha = (14.5 - dx.hypot(dy)).clamp(0., 1.);
        for (c, pair) in dest[..3].iter_mut().zip(src.as_chunks::<2>().0) {
            *c = (u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()? as f32 * alpha)
                as u8;
        }
        dest[3] = (255. * alpha) as u8;
    }
    Some(image)
}
#[test]
fn cover_format() {
    let side = crate::link::COVER_SIZE;
    let art = decode_cover(&b"4689ce".repeat(side * side)).unwrap();
    assert_eq!(art.pixel(40, 40).unwrap().red(), 0x46);
    assert_eq!(art.pixel(0, 0).unwrap().alpha(), 0);
    assert!(decode_cover(&b"zzzzzz".repeat(side * side)).is_none());
}

// Map track metadata to one local filename. Never treat a title as a path.
fn track_filename(key: &str) -> String {
    let id = key.bytes().fold(0xcbf29ce484222325u64, |acc, b| {
        (acc ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("track-{id:016x}.txt")
}
fn wrap_lines(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in raw.trim_start_matches('\u{feff}').lines() {
        let mut row = String::new();
        for word in line.split_whitespace() {
            let mut chars = word.chars().peekable();
            while chars.peek().is_some() {
                let next = chars.by_ref().take(25).collect::<String>();
                if !row.is_empty() && row.chars().count() + 1 + next.chars().count() > 25 {
                    out.push(std::mem::take(&mut row));
                }
                if !row.is_empty() {
                    row.push(' ');
                }
                row.push_str(&next);
            }
        }
        if !row.is_empty() {
            out.push(row);
        }
    }
    out
}
#[test]
fn text_is_scoped_to_one_track() {
    assert_eq!(
        std::path::Path::new(&track_filename("../..\\demo"))
            .components()
            .count(),
        1
    );
    assert_ne!(track_filename("A|A"), track_filename("A|B"));
    assert_eq!(
        wrap_lines("\u{feff}Пример  текста\r\n\nЭкран"),
        ["Пример текста", "Экран"]
    );
    assert_eq!(wrap_lines(&"й".repeat(26)).len(), 2);
}
