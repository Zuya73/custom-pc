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
}
pub struct Music {
    link: Option<crate::link::Link>,
    pub track: Track,
    seq: u32,
    last: Instant,
    next: Instant,
    last_toggle: Option<(usize, Instant)>,
}
impl Music {
    pub fn new() -> Self {
        Self {
            link: crate::link::Link::open(),
            track: Track::default(),
            seq: 0,
            last: Instant::now(),
            next: Instant::now(),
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
                if let Ok(t) = serde_json::from_slice::<Track>(&b) {
                    self.last = now;
                    if t.key != self.track.key {
                        self.last_toggle = None;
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
        if !(85..=139).contains(&y) {
            return false;
        }
        let Some(i) = [105, 172, 239, 306]
            .iter()
            .position(|v| (x - *v).abs() <= 26)
        else {
            return false;
        };
        if self.track.mask & (1 << i) != 0 {
            if let Some(link) = &self.link {
                if self.last.elapsed() < Duration::from_secs(5) {
                    // Suppress accidental double toggles without blocking a second Previous.
                    let toggle = matches!(i, 1 | 3);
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
