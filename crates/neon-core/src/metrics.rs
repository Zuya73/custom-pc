#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}
pub fn memory_usage(mem: Option<Memory>) -> Option<u32> {
    let m = mem.filter(|m| m.total > 0 && m.used <= m.total)?;
    Some((100. * m.used as f64 / m.total as f64).round() as u32)
}
impl Snapshot {
    pub fn loads(&self) -> [Option<u32>; 4] {
        let [cpu, gpu, ram] = self.usage;
        [cpu, gpu, ram, memory_usage(self.vram)]
    }
}
pub fn gb(bytes: u64) -> String {
    let gib = bytes as f64 / 1_073_741_824.;
    format!("{gib:.1}").trim_end_matches(".0").replace('.', ",")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuTemperatureSource {
    HwInfo,
    CoreTemp,
    RyzenMaster,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Snapshot {
    pub cpu_c: Option<i32>,
    pub cpu_source: Option<CpuTemperatureSource>,
    pub gpu_c: Option<i32>,
    pub ram_c: Option<i32>,
    pub dimms: [Option<i32>; 2],
    pub usage: [Option<u32>; 3],
    pub ghz: Option<f64>,
    pub vram: Option<Memory>,
    pub ram: Option<Memory>,
    pub installed: Option<u64>,
    pub board: Option<i32>,
    pub fps: Option<u32>,
    pub frames: [Option<u16>; 30],
    pub frametime_ms: Option<f32>,
    pub low_one: Option<u32>,
    pub silicon: [Option<i32>; 4],
    pub volts: [Option<f32>; 4],
    pub gpu_fans: [Option<u32>; 2],
    pub clocks: [Option<u32>; 2],
    pub gpu_clock: Option<u32>,
    pub gpu_hot: Option<i32>,
    pub drives: [Option<i32>; 4],
    pub disk_activity: [Option<u32>; 4],
    pub drive_secondary: [Option<i32>; 4],
    pub battery: Option<u32>,
    pub power: [Option<u32>; 2],
    pub fans: [Option<u32>; 4],
    pub volumes: [Option<(char, u32, u32)>; 4],
    pub network: Option<(f64, f64)>,
    pub uptime: u64,
    pub traffic: [Option<[f32; 2]>; 30],
    pub thermal: Thermal,
    pub history: [[Option<u8>; 4]; 30],
}

// Per-minute maxima, oldest first. Zero means missing. Encode °C+41
// so missing samples (including system sleep) never look like cold sensors.
#[derive(Clone, Copy, Debug)]
pub struct Thermal(pub [[u8; 3]; 60]);
impl Default for Thermal {
    fn default() -> Self {
        Self([[0; 3]; 60])
    }
}
impl Thermal {
    pub fn record(&mut self, elapsed: u64, values: [Option<i32>; 3]) {
        let shift = elapsed.min(60) as usize;
        self.0.rotate_left(shift);
        self.0[60 - shift..].fill([0; 3]);
        for (v, c) in self.0[59].iter_mut().zip(values) {
            if let Some(temp) = c.filter(|t| (-40..=150).contains(t)) {
                *v = (*v).max((temp + 41) as u8)
            }
        }
    }
}
#[test]
fn hour_peaks_skip_missing_minutes() {
    let mut t = Thermal::default();
    t.record(0, [Some(50), None, Some(40)]);
    t.record(0, [Some(40), Some(70), None]);
    t.record(2, [None; 3]);
    assert_eq!(t.0[57], [91, 111, 81]);
    assert_eq!(t.0[58], [0; 3]);
    t.record(60, [None; 3]);
    assert_eq!(t.0, [[0; 3]; 60]);
}
