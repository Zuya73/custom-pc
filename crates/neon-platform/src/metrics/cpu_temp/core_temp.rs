//! Read the common prefix of Core Temp's two shared-memory formats.
//! <https://www.alcpu.com/CoreTemp/developers.html>
use super::shared;

const TJ_MAX: usize = 256 * 4; // skip uiLoad
const CORES: usize = TJ_MAX + 128 * 4;
const CPUS: usize = CORES + 4;
const TEMPS: usize = CPUS + 4;
const FAHRENHEIT: usize = TEMPS + 256 * 4 + 4 * 4 + 100;
const DELTA: usize = FAHRENHEIT + 1;
type Prefix = [u8; DELTA + 1];

pub(super) fn read() -> Option<i32> {
    from_mapping("CoreTempMappingObjectEx").or_else(|| from_mapping("CoreTempMappingObject"))
}

fn from_mapping(name: &str) -> Option<i32> {
    let data = shared::copy(name, size_of::<Prefix>())?;
    let value = hottest(data.as_slice().try_into().ok()?)?;
    // The legacy protocol has no sequence number. Ignore a torn sample.
    (shared::copy(name, data.len())? == data).then_some(value)
}

fn hottest(data: &Prefix) -> Option<i32> {
    let word = |i| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    let cores = word(CORES) as usize;
    let cpus = word(CPUS) as usize;
    if !(1..=128).contains(&cpus) || !(1..=256 / cpus).contains(&cores) {
        return None;
    }
    if data[FAHRENHEIT] > 1 || data[DELTA] > 1 {
        return None;
    }
    let celsius = |v: f32| {
        if data[FAHRENHEIT] == 1 {
            (v - 32.0) / 1.8
        } else {
            v
        }
    };
    let mut peak = None::<f32>;
    for cpu in 0..cpus {
        let limit = word(TJ_MAX + cpu * 4) as f32;
        let delta = data[DELTA] == 1;
        // Reject older mixed-unit TjMax exports rather than guessing units.
        if delta && !(60.0..=125.0).contains(&celsius(limit)) {
            return None;
        }
        for core in 0..cores {
            let raw = f32::from_bits(word(TEMPS + (cpu * cores + core) * 4));
            if raw == 0.0 && !delta {
                continue; // unpopulated slot
            }
            if !raw.is_finite() || raw < 0.0 {
                return None;
            }
            // A Fahrenheit distance is an interval. Apply the offset once,
            // after subtracting it from the absolute limit.
            let temp = celsius(if delta { limit - raw } else { raw });
            if !(1.0..=125.0).contains(&temp) {
                return None;
            }
            peak = Some(peak.map_or(temp, |p| p.max(temp)));
        }
    }
    peak.map(|t| t.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(cores: u32, cpus: u32, temps: &[f32]) -> Prefix {
        // Literal offsets intentionally pin the published byte layout.
        let mut data = [0; 2686];
        data[1536..1540].copy_from_slice(&cores.to_le_bytes());
        data[1540..1544].copy_from_slice(&cpus.to_le_bytes());
        for (i, temp) in temps.iter().enumerate() {
            data[1544 + 4 * i..1548 + 4 * i].copy_from_slice(&temp.to_le_bytes());
        }
        data
    }

    #[test]
    fn core_values_from_a_private_windows_mapping() {
        let data = sample(6, 1, &[45., 48., 47., 53., 40., 42.]);
        shared::with_publisher(&data, |name| {
            assert_eq!(from_mapping(name), Some(53));
        });
    }

    #[test]
    fn absolute_readings_ignore_unused_slots() {
        assert_eq!(hottest(&sample(8, 1, &[55.7])), Some(56));
        assert_eq!(hottest(&sample(2, 1, &[44.0, 62.3, 99.0])), Some(62));
        let mut last = [32.0; 256];
        last[255] = 87.0;
        assert_eq!(hottest(&sample(2, 128, &last)), Some(87));
        let mut data = sample(1, 1, &[149.0]);
        data[2684] = 1;
        assert_eq!(hottest(&data), Some(65));
    }

    #[test]
    fn distance_uses_limits_per_socket_and_correct_units() {
        let mut data = sample(2, 2, &[50.0, 32.0, 25.0, 23.0]);
        data[2685] = 1;
        data[1024..1028].copy_from_slice(&89u32.to_le_bytes());
        data[1028..1032].copy_from_slice(&100u32.to_le_bytes());
        assert_eq!(hottest(&data), Some(77));
        data[1544..1548].fill(0); // zero distance means the core reached TjMax
        assert_eq!(hottest(&data), Some(89));
        let mut data = sample(1, 1, &[72.0]);
        data[2684..].fill(1);
        data[1024..1028].copy_from_slice(&100u32.to_le_bytes());
        assert_eq!(hottest(&data), None);
        data[1024..1028].copy_from_slice(&212u32.to_le_bytes());
        assert_eq!(hottest(&data), Some(60));
    }

    #[test]
    fn invalid_headers_and_readings_are_unavailable() {
        for (cores, cpus) in [(0, 1), (1, 0), (1, 129), (129, 2), (u32::MAX, u32::MAX)] {
            assert_eq!(hottest(&sample(cores, cpus, &[65.0])), None);
        }
        for bad in [0.0, -1.0, 500.0, f32::NAN, f32::INFINITY] {
            assert_eq!(hottest(&sample(1, 1, &[bad])), None);
        }
        for flag in [2684, 2685] {
            let mut data = sample(1, 1, &[58.0]);
            data[flag] = 2;
            assert_eq!(hottest(&data), None);
        }
        let mut data = sample(1, 1, &[35.0]);
        data[2685] = 1;
        assert_eq!(hottest(&data), None);
    }
}
