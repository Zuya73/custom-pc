//! HWiNFO Shared Memory v2, packed little-endian records.
//! <https://hwinfo.com/forum/threads/shared-memory-interface-v2.1032/>
use super::shared;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const NAME: &str = r"Global\HWiNFO_SENS_SM2";
const HEADER: usize = 44;
const MAX_BYTES: usize = 8 * 1024 * 1024;
pub(super) const MAX_AGE: u64 = 15;

pub(super) fn read() -> Option<(i32, Duration)> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    snapshot_with_age(now, |len| shared::copy(NAME, len))
}

#[cfg(test)]
fn snapshot(now: u64, copy: impl Fn(usize) -> Option<Vec<u8>>) -> Option<i32> {
    snapshot_with_age(now, copy).map(|(t, _)| t)
}

// The provider can stop, change offsets or republish during a read. Never
// retain its mapping across polls. Only parse matching, owned snapshots.
fn snapshot_with_age(now: u64, copy: impl Fn(usize) -> Option<Vec<u8>>) -> Option<(i32, Duration)> {
    let header = copy(HEADER)?;
    let layout = Layout::parse(&header, now)?;
    let bytes = copy(layout.readings.end)?;
    if bytes.get(..HEADER)? != header || bytes != copy(layout.readings.end)? {
        return None;
    }
    Some((layout.hottest(&bytes)?, layout.age))
}

fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?) as usize)
}

struct Table {
    start: usize,
    stride: usize,
    end: usize,
}

impl Table {
    fn parse(header: &[u8], offset: usize, minimum: usize) -> Option<Self> {
        let start = word(header, offset)?;
        let stride = word(header, offset + 4)?;
        let count = word(header, offset + 8)?;
        let end = start.checked_add(stride.checked_mul(count)?)?;
        (start >= HEADER && stride >= minimum && count > 0 && end <= MAX_BYTES).then_some(Self {
            start,
            stride,
            end,
        })
    }
}

struct Layout {
    age: Duration,
    sensors: Table,
    readings: Table,
    utf8: bool,
}

impl Layout {
    fn parse(header: &[u8], now: u64) -> Option<Self> {
        let poll = u64::from_le_bytes(header.get(12..20)?.try_into().ok()?);
        if header.get(..4)? != b"HWiS" || poll == 0 || now.checked_sub(poll)? > MAX_AGE {
            return None;
        }
        // Same mapping name before and after the UTF-8 extensions in 7.33.
        let (sensor_size, reading_size) = match word(header, 4)? {
            1 => (264, 316),
            2 => (392, 460),
            _ => return None,
        };
        let sensors = Table::parse(header, 20, sensor_size)?;
        let readings = Table::parse(header, 32, reading_size)?;
        (sensors.end <= readings.start).then_some(Self {
            age: Duration::from_secs(now - poll),
            sensors,
            readings,
            utf8: sensor_size == 392,
        })
    }

    fn hottest(&self, bytes: &[u8]) -> Option<i32> {
        let sensors = bytes.get(self.sensors.start..self.sensors.end)?;
        let readings = bytes.get(self.readings.start..self.readings.end)?;
        readings
            .chunks_exact(self.readings.stride)
            .filter_map(|row| {
                if word(row, 0)? != 1 {
                    // SENSOR_TYPE_TEMP
                    return None;
                }
                let start = word(row, 4)?.checked_mul(self.sensors.stride)?;
                let sensor = sensors.get(start..)?.get(..self.sensors.stride)?;
                // Use the original names, never user aliases or translations.
                let group = field(&sensor[8..136])?;
                let label = field(&row[12..140])?;
                if !cpu_source(group, label) {
                    return None;
                }
                let unit = field(if self.utf8 {
                    &row[444..460]
                } else {
                    &row[268..284]
                })?;
                let value = f64::from_le_bytes(row[284..292].try_into().ok()?);
                let celsius = match unit {
                    b"\xc2\xb0C" => value,
                    b"\xc2\xb0F" => (value - 32.) / 1.8,
                    b"\xb0C" if !self.utf8 => value,
                    b"\xb0F" if !self.utf8 => (value - 32.) / 1.8,
                    _ => return None,
                };
                (1.0..=125.0)
                    .contains(&celsius)
                    .then(|| celsius.round() as i32)
            })
            .max()
    }
}

fn field(data: &[u8]) -> Option<&[u8]> {
    Some(&data[..data.iter().position(|&b| b == 0)?])
}

fn cpu_source(group: &[u8], label: &[u8]) -> bool {
    let Some(rest) = group.strip_prefix(b"CPU [#") else {
        return false;
    };
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    let Some(model) = rest[digits..].strip_prefix(b"]: ") else {
        return false;
    };
    digits > 0
        && match label {
            b"CPU (Tctl/Tdie)" => model.starts_with(b"AMD "),
            b"CPU Package" => model
                .split(|b| !b.is_ascii_alphanumeric())
                .any(|s| s == b"Intel"),
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(dst: &mut [u8], offset: usize, value: &[u8]) {
        dst[offset..offset + value.len()].copy_from_slice(value);
    }

    fn frame() -> Vec<u8> {
        // Padded strides, two groups, the CPU is deliberately not first.
        let mut b = vec![0; 1328];
        put(&mut b, 0, b"HWiS");
        put(&mut b, 4, &2u32.to_le_bytes());
        put(&mut b, 12, &100u64.to_le_bytes());
        for (i, n) in [48u32, 400, 2, 856, 472, 1].iter().enumerate() {
            put(&mut b, 20 + i * 4, &n.to_le_bytes());
        }
        put(&mut b, 56, b"GPU [#0]: AMD Radeon");
        put(&mut b, 456, b"CPU [#0]: AMD Ryzen 7 7800X3D: Enhanced");
        let r = &mut b[856..];
        r[0] = 1;
        r[4] = 1;
        put(r, 12, b"CPU (Tctl/Tdie)");
        put(r, 140, b"Renamed");
        put(r, 284, &63.7f64.to_le_bytes());
        put(r, 444, "°C".as_bytes());
        b
    }

    fn temp(b: &[u8]) -> Option<i32> {
        snapshot(104, |n| Some(b.get(..n)?.to_vec()))
    }

    #[test]
    fn intel_package_from_a_private_windows_mapping() {
        let mut b = frame();
        put(&mut b, 456, b"CPU [#0]: Intel(R) Core(TM) Ultra 7: DTS\0");
        put(&mut b, 868, b"CPU Package\0");
        put(&mut b, 1140, &67.25f64.to_le_bytes());
        shared::with_publisher(&b, |name| {
            assert_eq!(
                snapshot_with_age(105, |n| shared::copy(name, n)),
                Some((67, Duration::from_secs(5)))
            );
            assert_eq!(snapshot(105, |n| shared::copy(name, n)), Some(67));
            assert_eq!(snapshot(116, |n| shared::copy(name, n)), None);
        });
    }

    #[test]
    fn amd_and_intel_original_names_and_units() {
        let mut b = frame();
        assert_eq!(temp(&b), Some(64));
        put(&mut b, 456, b"CPU [#1]: 13th Gen Intel(R) Core i7: DTS\0");
        assert_eq!(temp(&b), None);
        put(&mut b, 868, b"CPU Package\0");
        put(&mut b, 1300, "°F".as_bytes());
        put(&mut b, 1140, &149f64.to_le_bytes());
        assert_eq!(temp(&b), Some(65));
        b[4] = 1;
        put(&mut b, 1124, b"\xb0C");
        put(&mut b, 1140, &58f64.to_le_bytes());
        assert_eq!(temp(&b), Some(58));
    }

    #[test]
    fn rejects_other_sources_units_invalid_floats_and_expired_data() {
        for (i, v) in [
            (0, 0),
            (4, 3),
            (12, 88),
            (12, 105),
            (856, 2),
            (860, 0),
            (860, 2),
            (868, 0),
            (456, b'G'),
            (1302, b'W'),
        ] {
            let mut b = frame();
            b[i] = v;
            assert_eq!(temp(&b), None, "byte {i} => {v}");
        }
        for v in [f64::NAN, f64::INFINITY, 0., 126.] {
            let mut b = frame();
            put(&mut b, 1140, &v.to_le_bytes());
            assert_eq!(temp(&b), None);
        }
    }

    #[test]
    fn malformed_tables_and_racing_publications() {
        let original = frame();
        assert_eq!(temp(&original[..1327]), None);
        for (i, v) in [
            (20, 43u32),
            (24, 391),
            (28, 0),
            (32, 847),
            (36, 459),
            (40, u32::MAX),
        ] {
            let mut b = original.clone();
            put(&mut b, i, &v.to_le_bytes());
            assert!(Layout::parse(&b, 104).is_none());
        }
        let reads = std::cell::Cell::new(0);
        let result = snapshot(104, |n| {
            let mut b = original[..n].to_vec();
            reads.set(reads.get() + 1);
            if reads.get() == 3 {
                b[1140] ^= 1;
            }
            Some(b)
        });
        assert_eq!(result, None);
    }
}
