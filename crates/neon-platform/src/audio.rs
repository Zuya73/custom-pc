use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::{
    ptr::null_mut,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::Result,
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Player,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{Media::Audio::*, System::Com::*},
};

pub const BANDS: usize = 68;
const N: usize = 4096;
const INITIAL_PEAK: f32 = -40.;
pub type Levels = [f32; BANDS];
#[derive(Clone, Copy)]
pub struct State {
    pub error: Option<i32>,
    pub ready: bool,
    pub enabled: bool,
    pub media: bool,
    pub levels: Levels,
}
pub type Shared = Arc<Mutex<State>>;
struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    ring: [f32; N],
    window: [f32; N],
    cursor: usize,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
    peak: f32,
    bands: [(f32, f32); BANDS],
}
impl Analyzer {
    fn new(rate: u32) -> Self {
        let fft = FftPlanner::<f32>::new().plan_fft_forward(N);
        Self {
            scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
            fft,
            ring: [0.; N],
            cursor: 0,
            peak: INITIAL_PEAK,
            bands: {
                let rate = rate as f32;
                let hi = 16000f32.min(rate * 0.47);
                let mut last = 1.0_f32;
                std::array::from_fn(|i| {
                    let freq = ((1. + hi / 115.).powf((i + 1) as f32 / BANDS as f32) - 1.) * 115.;
                    last = (freq * N as f32 / rate).max(last + 0.05);
                    (last, 3.8 * (freq.max(100.) / 100.).log2())
                })
            },
            window: std::array::from_fn(|i| {
                0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (N - 1) as f32).cos()
            }),
            bins: vec![Complex32::default(); N],
        }
    }
    fn push(&mut self, v: f32) {
        self.ring[self.cursor] = if v.abs() <= 4. { v } else { 0. };
        self.cursor = (self.cursor + 1) % N;
    }
    fn reset(&mut self) {
        self.ring.fill(0.);
        self.cursor = 0;
        self.peak = INITIAL_PEAK;
    }
    fn analyze(&mut self) -> Option<Levels> {
        if self.ring.iter().map(|x| x * x).sum::<f32>() < 1e-10 * N as f32 {
            return None;
        }
        for (i, bin) in self.bins.iter_mut().enumerate() {
            *bin = Complex32::new(self.ring[(self.cursor + i) % N] * self.window[i], 0.);
        }
        self.fft
            .process_with_scratch(&mut self.bins, &mut self.scratch);
        let mut levels = [0.; BANDS];
        let mut last = 1.0_f32;
        let mut top = -110f32;
        for (v, &(end, correction)) in levels.iter_mut().zip(&self.bands) {
            let mut energy = 0.;
            let mut max = 0f32;
            for (k, bin) in self
                .bins
                .iter()
                .enumerate()
                .take(end.ceil() as usize)
                .skip(last as usize)
            {
                let q = bin.norm_sqr() * (16. / (N * N) as f32);
                energy += q * (end.min((k + 1) as f32) - last.max(k as f32));
                max = max.max(q);
            }
            *v = 10. * (1e-15 + 0.65 * max + 0.35 * energy / (end - last).max(1.)).log10()
                + correction;
            top = top.max(*v);
            last = end;
        }
        self.peak = top.max(-79.).max(self.peak - 0.27);
        for v in &mut levels {
            let p = ((*v - self.peak + 40.) / 43.).clamp(0., 1.);
            *v = p * p * 0.76 + p * 0.24;
        }
        Some(levels)
    }
}
struct Format {
    bytes: usize,
    stride: usize,
    channels: usize,
    float: bool,
}
impl Format {
    fn mono(&self, frame: &[u8]) -> f32 {
        let sample = |i: usize| {
            let b = &frame[i * self.bytes..];
            match self.bytes {
                2 => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.,
                3 => i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2147483648.,
                _ if self.float => {
                    let value = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    if value.abs() <= 4. {
                        value
                    } else {
                        0.
                    }
                }
                _ => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2147483648.,
            }
        };
        let mut v = sample(0);
        if self.channels > 1 {
            v = v * 0.55 + sample(1) * 0.45
        }
        if self.channels > 2 {
            // Include center, LFE and surround-only content on 5.1/7.1 endpoints.
            // Keep the summed gain at unity for identical content on all channels.
            let extra = (2..self.channels).map(sample).sum::<f32>();
            v = v * 0.8 + extra * (0.2 / (self.channels - 2) as f32)
        }
        v
    }
}
fn playing(player: &mut Option<Player>) -> bool {
    if player.is_none() {
        *player = Player::RequestAsync().and_then(|op| op.get()).ok();
    }
    player.as_ref().and_then(|p| {
        p.GetCurrentSession()
            .and_then(|s| s.GetPlaybackInfo()?.PlaybackStatus())
            .ok()
    }) == Some(Status::Playing)
}
unsafe fn device_id(d: &IMMDevice) -> Result<Vec<u16>> {
    let p = d.GetId()?;
    let id = p.as_wide().to_vec();
    CoTaskMemFree(Some(p.0.cast()));
    Ok(id)
}
// This thread owns the COM interfaces. Only the derived band magnitudes reach the UI.
unsafe fn capture(shared: &Shared, player: &mut Option<Player>) -> Result<()> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
    let id = device_id(&device)?;
    let stream: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let p = stream.GetMixFormat()?;
    let rate = (*p).nSamplesPerSec;
    let mut tag = (*p).wFormatTag as u32;
    if tag == 65534 && (*p).cbSize >= 22 {
        tag = (*p.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat.data1;
    }
    let format = Format {
        bytes: ((*p).wBitsPerSample / 8) as usize,
        stride: (*p).nBlockAlign as usize,
        channels: (*p).nChannels as usize,
        float: tag == 3,
    };
    let result = stream.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        1_200_000,
        0,
        p,
        None,
    );
    CoTaskMemFree(Some(p.cast()));
    result?;
    if format.channels == 0
        || format.stride < format.bytes * format.channels
        || !(8000..=384000).contains(&rate)
        || !matches!((tag, format.bytes), (1, 2..=4) | (3, 4))
    {
        return Ok(());
    }
    let samples: IAudioCaptureClient = stream.GetService()?;
    let mut dsp = Analyzer::new(rate);
    stream.Start()?;
    {
        let mut state = shared.lock().unwrap();
        state.ready = true;
        state.error = None;
    }
    let mut last_device = Instant::now();
    let mut last_player = Instant::now();
    let mut last_input = Instant::now();
    let mut since = None;
    loop {
        let cfg = *shared.lock().unwrap();
        if !cfg.enabled || Arc::strong_count(shared) == 1 {
            break;
        }
        if last_device.elapsed().as_millis() > 1800 {
            if device_id(&devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?)? != id {
                break;
            }
            last_device = Instant::now();
        }
        if cfg.media && last_player.elapsed().as_millis() > 250 {
            if !playing(player) {
                break;
            }
            last_player = Instant::now();
        }
        let mut count = 0;
        while count < rate / 4 && samples.GetNextPacketSize()? > 0 {
            let (mut p, mut n, mut flags) = (null_mut(), 0, 0);
            samples.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                dsp.reset();
                since = None;
                shared.lock().unwrap().levels.fill(0.);
            }
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                for _ in 0..n {
                    dsp.push(0.)
                }
            } else {
                // WASAPI guarantees n interleaved frames until ReleaseBuffer.
                let raw = std::slice::from_raw_parts(p, n as usize * format.stride);
                for frame in raw.chunks_exact(format.stride) {
                    dsp.push(format.mono(frame))
                }
            }
            samples.ReleaseBuffer(n)?;
            count += n;
            if n == 0 {
                break;
            }
        }
        if count > 0 {
            last_input = Instant::now()
        }
        if count > 0 || last_input.elapsed().as_millis() > 65 {
            if let Some(levels) = (count > 0).then(|| dsp.analyze()).flatten() {
                if since.get_or_insert_with(Instant::now).elapsed().as_millis() >= 180 || cfg.media
                {
                    shared.lock().unwrap().levels = levels
                }
            } else if since.take().is_some() {
                dsp.reset();
                shared.lock().unwrap().levels = [0.; BANDS];
            }
        }
        thread::sleep(Duration::from_millis(if since.is_some() { 17 } else { 45 }));
    }
    stream.Stop()
}
pub fn start(enabled: bool, media: bool) -> Shared {
    let state = Arc::new(Mutex::new(State {
        error: None,
        ready: false,
        enabled,
        media,
        levels: [0.; BANDS],
    }));
    let shared = state.clone();
    thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        let mut player = None;
        while Arc::strong_count(&shared) > 1 {
            let cfg = *shared.lock().unwrap();
            if cfg.enabled && (!cfg.media || playing(&mut player)) {
                let result = capture(&shared, &mut player);
                {
                    let mut state = shared.lock().unwrap();
                    state.ready = false;
                    state.levels.fill(0.);
                    state.error = result.as_ref().err().map(|e| e.code().0);
                }
                if result.is_err() {
                    thread::sleep(Duration::from_secs(3));
                }
            }
            thread::sleep(Duration::from_millis(320));
        }
        drop(player);
        CoUninitialize();
    });
    state
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_surround_channels_contribute_without_amplifying_the_mix() {
        for channels in [1, 2, 3, 6, 8] {
            let f = Format {
                bytes: 4,
                stride: channels * 4,
                channels,
                float: true,
            };
            for channel in 0..channels {
                let mut frame = vec![0u8; f.stride];
                frame[channel * 4..][..4].copy_from_slice(&0.5f32.to_le_bytes());
                assert!(f.mono(&frame) > 0.);
            }
            let mut frame = 0.5f32.to_le_bytes().repeat(channels);
            assert!((f.mono(&frame) - 0.5).abs() < 1e-6);
            if channels > 1 {
                frame[..4].copy_from_slice(&f32::NAN.to_le_bytes());
                assert!(f.mono(&frame) > 0.);
            }
        }
    }

    #[test]
    fn discontinuity_drops_old_samples_and_loudness_history() {
        let mut dsp = Analyzer::new(48000);
        for i in 0..N {
            dsp.push((i as f32 * 0.05).sin());
        }
        assert!(dsp.analyze().is_some());
        assert!(dsp.peak > INITIAL_PEAK);
        dsp.reset();
        assert!(dsp.analyze().is_none());
        assert_eq!(dsp.peak, INITIAL_PEAK);
    }
    #[test]
    fn silence_and_tone() {
        let mut dsp = Analyzer::new(48000);
        assert!(dsp.analyze().is_none());
        for i in 0..N {
            dsp.push((i as f32 * 440. * std::f32::consts::TAU / 48000.).sin())
        }
        let bands = dsp.analyze().unwrap();
        let (peak, value) = bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert!((20..=23).contains(&peak) && *value > 0.8);
    }
    #[test]
    fn ordered_bands() {
        for rate in [8000, 44100, 48000, 96000, 192000, 384000] {
            let a = Analyzer::new(rate);
            let mut last = 1.0_f32;
            for (end, correction) in a.bands {
                assert!(end > last && end < N as f32 / 2. && correction.is_finite());
                last = end;
            }
        }
    }

    #[test]
    fn signed_samples() {
        let f = Format {
            bytes: 3,
            stride: 3,
            channels: 1,
            float: false,
        };
        assert_eq!(f.mono(&[0, 0, 128]), -1.);
    }
    #[test]
    #[ignore = "requires a Windows output device"]
    fn device() {
        let state = start(true, false);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if state.lock().unwrap().ready {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let code = state.lock().unwrap().error;
        panic!("Windows audio initialization timed out. Last HRESULT: {code:X?}");
    }
}
