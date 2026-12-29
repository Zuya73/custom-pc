//! Short original UI sound effects. Audio runs off the input thread; a busy
//! worker drops clicks instead of playing a backlog after the interaction.
use std::sync::{
    atomic::{AtomicU8, Ordering},
    mpsc::{sync_channel, SyncSender},
    OnceLock,
};
use windows_sys::Win32::Media::Audio::*;
#[derive(Clone, Copy)]
pub enum Cue {
    Open,
    Close,
    Tap,
    Notice,
}
static STYLE: AtomicU8 = AtomicU8::new(0);
static VOLUME: AtomicU8 = AtomicU8::new(0);
pub fn configure(c: &crate::config::Settings) {
    STYLE.store(c.sound_style, Ordering::Relaxed);
    VOLUME.store(
        if c.sound_fx {
            c.sound_volume.min(100)
        } else {
            0
        },
        Ordering::Relaxed,
    );
}
fn wave(kind: Cue, volume: u8) -> Vec<u16> {
    let (start, end, n) = match kind {
        Cue::Open => (490., 1040., 2400u32),
        Cue::Close => (740., 325., 1920),
        Cue::Tap => (960., 620., 840),
        Cue::Notice => (610., 860., 3200),
    };
    let (start, end, n) = match STYLE.load(Ordering::Relaxed) {
        1 => (start * 0.68, end * 0.62, n * 5 / 4),
        2 => (start * 1.35, end * 0.5, n / 2),
        _ => (start, end, n),
    };
    let mut raw = Vec::with_capacity(22 + n as usize);
    for chunk in [
        *b"RIFF",
        (36 + n * 2).to_le_bytes(),
        *b"WAVE",
        *b"fmt ",
        16u32.to_le_bytes(),
        [1, 0, 1, 0],
        24000u32.to_le_bytes(),
        48000u32.to_le_bytes(),
        [2, 0, 16, 0],
        *b"data",
        (n * 2).to_le_bytes(),
    ] {
        raw.extend([
            u16::from_le_bytes([chunk[0], chunk[1]]),
            u16::from_le_bytes([chunk[2], chunk[3]]),
        ]);
    }
    for i in 0..n {
        let x = i as f32 / (n - 1) as f32;
        let phase = std::f32::consts::TAU * (start + (end - start) * x * 0.5) * i as f32 / 24000.;
        let level = (x * 15.).min(1.) * (1. - x).powi(3);
        raw.push((phase.sin() * level * volume as f32 * 95.) as i16 as u16);
    }
    raw
}
pub fn play(kind: Cue) {
    if VOLUME.load(Ordering::Relaxed) == 0 {
        return;
    }
    static AUDIO: OnceLock<SyncSender<Cue>> = OnceLock::new();
    let tx = AUDIO.get_or_init(|| {
        let (tx, rx) = sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(cue) = rx.recv() {
                let level = VOLUME.load(Ordering::Relaxed);
                if level == 0 {
                    continue;
                }
                let wav = wave(cue, level);
                unsafe {
                    PlaySoundW(
                        wav.as_ptr(),
                        std::ptr::null_mut(),
                        SND_MEMORY | SND_NODEFAULT | SND_SYNC,
                    );
                }
                while rx.try_recv().is_ok() {}
            }
        });
        tx
    });
    let _ = tx.try_send(kind);
}
#[test]
fn short_effects_are_faded_and_bounded() {
    for c in [Cue::Tap, Cue::Notice, Cue::Open, Cue::Close] {
        let w = wave(c, 100);
        assert!(w.len() < 4000);
        assert_eq!(w[20] as usize, 2 * (w.len() - 22));
        assert_eq!(w[22], 0);
        assert_eq!(w.last(), Some(&0));
        assert!(w[22..].iter().all(|v| (*v as i16).unsigned_abs() < 10000));
        assert!(wave(c, 0)[22..].iter().all(|v| *v == 0));
    }
}
