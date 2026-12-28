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
}
pub struct Music {
    link: Option<crate::link::Link>,
    album: Option<crate::link::Cover>,
    pub track: Track,
    seq: u32,
    last: Instant,
    next: Instant,
    started: Instant,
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
            last_toggle: None,
        }
    }
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        if now < self.next {
            return false;
        }
        self.next = now + Duration::from_millis(80);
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
                        if self.track.cover_id == Some(id) {
                            t.cover = self.track.cover.clone();
                        } else if let Some((_, raw)) = self
                            .album
                            .as_ref()
                            .and_then(|a| a.read())
                            .filter(|(seq, _)| *seq == id)
                        {
                            t.cover = decode_cover(&raw).map(std::rc::Rc::new);
                        }
                    }
                    if t.key != self.track.key {
                        self.last_toggle = None;
                        self.started = now;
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
        if !(94..=141).contains(&y) {
            return false;
        }
        let Some(i) = [105, 172, 239, 306, 44, 368]
            .iter()
            .position(|v| (x - *v).abs() <= 26)
        else {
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
