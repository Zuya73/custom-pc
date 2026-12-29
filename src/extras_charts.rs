use super::*;

fn label(b: &mut Pixmap, f: &Fonts, x: f32, y: f32, txt: &str, ink: crate::draw::Ink) {
    let s = b.width() as f32 / 412.;
    text(b, &f.semibold, txt, (x * s, y * s), 14. * s, 0., ink)
}
fn graph(b: &mut Pixmap, t: Transform, values: &[Option<u32>], loss: bool) {
    let max = values.iter().flatten().copied().max().unwrap_or(1).max(1) as f32;
    let paint = gradient(0., 132., 0., -44., &[ICE, LILAC, PINK]);
    for i in 0usize..30 {
        let x = 28. + 12. * i as f32;
        fill(
            b,
            &round(x, 88., 8., 44., 4.),
            &solid([132, 116, 188, 30]),
            t,
        );
        let Some(n) = i.checked_sub(30 - values.len()) else {
            continue;
        };
        if let Some(v) = values[n] {
            let h = (v as f32 / max * 44.).max(3.);
            fill(b, &round(x, 132. - h, 8., h, 4.), &paint, t)
        } else if loss {
            fill(b, &round(x, 127., 8., 5., 2.), &solid(PINK), t)
        }
    }
}
pub(super) fn ping(b: &mut Pixmap, f: &Fonts, t: Transform, probe: &Probe) {
    let samples = probe.replies.iter().copied().collect::<Vec<_>>();
    if samples.is_empty() {
        label(b, f, 206., 95., "Нет данных о задержке до шлюза", PALE);
        return;
    }
    let received = samples.iter().flatten().copied().collect::<Vec<_>>();
    let ms = |v: Option<u32>| match v {
        Some(0) => "<1".into(),
        Some(v) => v.to_string(),
        None => "—".into(),
    };
    let average = (!received.is_empty())
        .then(|| (received.iter().map(|n| *n as u64).sum::<u64>() / received.len() as u64) as u32);
    label(b, f, 92., 68., &format!("Сред. {} мс", ms(average)), ICE);
    label(
        b,
        f,
        206.,
        68.,
        &format!("Пик {} мс", ms(received.iter().copied().max())),
        LILAC,
    );
    label(
        b,
        f,
        321.,
        68.,
        &format!("Ответы {}/{}", received.len(), samples.len()),
        PALE,
    );
    graph(b, t, &samples, true)
}
fn frametime(s: &Snapshot) -> String {
    match (s.frametime_ms, s.fps) {
        (Some(t), _) => format!("{t:.1} мс"),
        (_, Some(v)) if v > 0 => format!("≈ {:.1} мс", 1000. / v as f32),
        _ => "—".into(),
    }
    .replace('.', ",")
}
pub(super) fn frames(b: &mut Pixmap, f: &Fonts, t: Transform, s: &Snapshot) {
    label(b, f, 66., 68., "60 с", ICE);
    label(b, f, 178., 68., &format!("Кадр {}", frametime(s)), PALE);
    label(
        b,
        f,
        325.,
        68.,
        &format!(
            "1% Low   {}",
            s.low_one.map_or_else(|| "—".into(), |v| v.to_string())
        ),
        LILAC,
    );
    if s.frames.iter().all(Option::is_none) {
        label(b, f, 206., 111., "Нет показаний FPS из AIDA64", PALE);
    } else {
        graph(b, t, &s.frames.map(|n| n.map(u32::from)), false);
    }
}
pub(super) fn sensors(b: &mut Pixmap, f: &Fonts, s: &Snapshot, page: u8) {
    let val = |v: Option<u32>, u: &str| v.map_or_else(|| "—".into(), |n| format!("{n} {u}"));
    let names = match page {
        1 => ["CCD 1", "MOS", "Чипсет", "VRAM", "GPU 1", "GPU 2"],
        _ => ["CPU", "SoC", "GPU", "+12 V", "RAM", "VRAM"],
    };
    for (i, key) in names.into_iter().enumerate() {
        let x = 67. + 181. * (i % 2) as f32;
        let y = 69. + 28. * (i / 2) as f32;
        let v = match (page, i) {
            (1, 0..=3) => s.silicon[i].map_or_else(|| "—".into(), |n| format!("{n} °C")),
            (1, _) => val(s.gpu_fans[i - 4], "об/м"),
            (_, 0..=3) => {
                s.volts[i].map_or_else(|| "—".into(), |v| format!("{v:.3} В").replace('.', ","))
            }
            _ => val(s.clocks[i - 4], "МГц"),
        };
        label(b, f, x, y, key, [ICE, LILAC, PINK][i / 2]);
        label(b, f, x + 89., y, &v, WHITE)
    }
}
#[test]
fn distinguishes_average_from_frame_sensor() {
    let mut s = Snapshot::default();
    assert_eq!(frametime(&s), "—");
    s.fps = Some(100);
    assert_eq!(frametime(&s), "≈ 10,0 мс");
    s.frametime_ms = Some(8.4);
    assert_eq!(frametime(&s), "8,4 мс");
}
