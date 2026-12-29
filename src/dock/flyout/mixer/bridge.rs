//! The widget has no setters or access to COM handles.
use super::*;
#[derive(Default)]
pub struct MixFeed(Option<Mixer>);
impl MixFeed {
    pub fn sync(&mut self, enabled: bool) -> bool {
        if !enabled {
            return self.0.take().is_some();
        }
        self.0.get_or_insert_with(Mixer::new).tick()
    }
    pub fn rows(&self) -> &[Row] {
        self.0.as_ref().map_or(&[], |m| m.rows.as_slice())
    }
}

#[derive(Default)]
pub struct GameAudio {
    worker: Option<(Sender<bool>, std::thread::JoinHandle<()>)>,
    active: bool,
}
impl GameAudio {
    pub fn sync(&mut self, enabled: bool) {
        if enabled == self.active {
            return;
        }
        if self.worker.is_none() {
            let (tx, rx) = channel();
            let Ok(thread) = std::thread::Builder::new()
                .name("neon-game-audio".into())
                .spawn(move || unsafe {
                    if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                        profile_worker(rx);
                        CoUninitialize();
                    }
                })
            else {
                return;
            };
            self.worker = Some((tx, thread));
        }
        if let Some((tx, _)) = &self.worker {
            if tx.send(enabled).is_ok() {
                self.active = enabled;
            }
        }
    }
}
impl Drop for GameAudio {
    fn drop(&mut self) {
        if let Some((tx, thread)) = self.worker.take() {
            drop(tx);
            let _ = thread.join();
        }
    }
}
type Levels = std::collections::BTreeMap<String, u8>;
fn intended(row: &Row, current: &Levels, preset: &Levels) -> Option<f32> {
    let key = row.identity.as_ref()?;
    if !current.contains_key(key) {
        return None;
    }
    let value = *preset.get(key)?;
    (value <= 100).then_some(value as f32 / 100.)
}
fn unchanged(now: f32, set: f32) -> bool {
    (now - set).abs() < 0.0001
}
#[derive(Default)]
struct Applied(HashMap<String, (ISimpleAudioVolume, f32, f32)>);
impl Applied {
    fn refresh(&mut self, preset: &Levels) {
        let Ok((rows, controls)) = scan() else { return };
        let current = profiles::capture(&rows);
        for row in rows {
            let Some(target) = intended(&row, &current, preset) else {
                continue;
            };
            if self.0.contains_key(&row.id) {
                continue;
            }
            let Some(volume) = controls.get(&row.id) else {
                continue;
            };
            unsafe {
                let Ok(before) = volume.GetMasterVolume() else {
                    continue;
                };
                if unchanged(before, target) || volume.SetMasterVolume(target, null()).is_ok() {
                    self.0.insert(row.id, (volume.clone(), before, target));
                }
            }
        }
    }
    fn restore(&mut self) {
        // Preserve a manual adjustment made by the user after applying the preset.
        for (_, (v, old, set)) in self.0.drain() {
            unsafe {
                if old != set && v.GetMasterVolume().is_ok_and(|n| unchanged(n, set)) {
                    let _ = v.SetMasterVolume(old, null());
                }
            }
        }
    }
}
impl Drop for Applied {
    fn drop(&mut self) {
        self.restore()
    }
}
fn profile_worker(rx: Receiver<bool>) {
    let mut applied = Applied::default();
    let mut preset = Levels::new();
    loop {
        let command = if preset.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(Duration::from_secs(2))
        };
        match command {
            Ok(true) => {
                preset = std::fs::read(profiles::path(1))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default();
            }
            Ok(false) => {
                preset.clear();
                applied.restore();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !preset.is_empty() {
            applied.refresh(&preset);
        }
    }
}
#[test]
fn game_audio_only_uses_exact_session_and_preserves_manual_changes() {
    let row = Row {
        id: "instance".into(),
        identity: Some("device1/music".into()),
        name: "Example".into(),
        active: true,
        level: 75,
        muted: true,
    };
    let base = profiles::capture(std::slice::from_ref(&row));
    let preset = Levels::from([("device1/music".into(), 40)]);
    assert_eq!(intended(&row, &base, &preset), Some(0.4));
    assert_eq!(intended(&row, &Levels::new(), &preset), None);
    assert!(!unchanged(0.57, 0.4));
    assert!(unchanged(0.4, 0.4));
    let mut feed = MixFeed::default();
    assert!(!feed.sync(false) && feed.rows().is_empty());
}
