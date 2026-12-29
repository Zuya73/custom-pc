use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::WindowFromPoint;

#[derive(Default)]
pub(super) struct Tip {
    layer: Option<Layer>,
    target: Option<(usize, Instant)>,
    probe: Option<Instant>,
    redraw: Option<Instant>,
}
fn hint(i: usize, s: &Snapshot) -> String {
    match i {
        0 => "Клик · календарь, события и таймер".into(),
        1 => format!(
            "Клик · графики за 60 с   /   Плата {}",
            s.board.map_or_else(|| "—".into(), |v| format!("{v} °C"))
        ),
        2 => "Заголовок · часы, осадки, неделя".into(),
        3 => "Линия времени · перемотка трека".into(),
        4 => {
            let mut k = 0;
            let (mut a, mut b) = (0., 0.);
            for pair in s.traffic.iter().flatten() {
                k += 1;
                a += pair[0];
                b += pair[1]
            }
            if k == 0 {
                "Клик · история задержек до шлюза".into()
            } else {
                format!(
                    "Клик · пинг   /   60 с   ↓ {:.1}   ↑ {:.1} КБ/с",
                    a / k as f32,
                    b / k as f32
                )
                .replace('.', ",")
            }
        }
        5 => "Клик · нагрев и активность дисков".into(),
        6 => "Клик · устройства и заряд ПК".into(),
        7 => "Заголовок · сводка   /   Файлы · папка".into(),
        8 => "Заголовок · FPS и серверы Squad / PZ".into(),
        9 => "Клик · редактировать заметки".into(),
        10 => "Заголовок · топ   /   Игра · запуск".into(),
        11 => "Клик · микшер приложений Windows".into(),
        12 => "25 минут фокуса · 5 минут отдыха".into(),
        13 => "Клик · открыть системный раздел".into(),
        14 => "Клик · листать последние 30 треков".into(),
        15 => "Клик · открыть корзину".into(),
        16 => "Клик · сортировать по CPU или памяти".into(),
        17 => s.power[0].zip(s.power[1]).map_or_else(
            || "Клик · температуры и напряжения".into(),
            |(a, b)| format!("Клик · датчики    /   CPU + GPU   ·   {} Вт", a + b),
        ),
        _ => "Клик · история FPS и энергии за час".into(),
    }
}
fn picture(fonts: &Fonts, i: usize, s: &Snapshot, textual: &str) -> Pixmap {
    let h = if i == 4 { 89 } else { 39 };
    let mut b = Pixmap::new(334, h).unwrap();
    let t = Transform::identity();
    let pill = round(1., 1., 332., h as f32 - 2., 11.);
    fill(&mut b, &pill, &solid([17, 11, 30, 252]), t);
    line(&mut b, &pill, &crate::draw::edge(333., h as f32), 1.2, t);
    let width = textual
        .chars()
        .map(|ch| crate::draw::advance(&fonts.semibold, ch, 14.))
        .sum::<f32>();
    text(
        &mut b,
        &fonts.semibold,
        textual,
        (167., 19.),
        14. * (306. / width.max(306.)),
        0.,
        PALE,
    );
    if i == 4 {
        for (j, ink) in [ICE, PINK].into_iter().enumerate() {
            let peak = s.traffic.iter().flatten().map(|v| v[j]).fold(1., f32::max);
            for (p, sample) in s.traffic.iter().enumerate() {
                if let Some(pair) = sample {
                    let h = 1. + (pair[j] / peak).clamp(0., 1.) * 18.;
                    let x = 20. + p as f32 * 10.;
                    let y = if j == 0 { 57. - h } else { 60. };
                    fill(&mut b, &round(x, y, 7., h, 2.), &solid(ink), t);
                }
            }
        }
    }
    b
}
impl Extras {
    pub(crate) fn hide_details(&mut self) {
        if let Some(w) = &mut self.tip.layer {
            w.hide()
        }
        self.tip.target = None;
        self.tip.redraw = None;
    }
    pub(crate) fn details(
        &mut self,
        cfg: &Settings,
        fonts: &Fonts,
        stats: &Snapshot,
        widgets: &[Layer; 4],
        drag: bool,
    ) {
        if !cfg.widget_details || drag {
            if self.tip.target.is_some() {
                self.hide_details()
            }
            return;
        }
        let now = Instant::now();
        if self.tip.probe.is_some_and(|at| at > now) {
            return;
        }
        self.tip.probe = Some(now + Duration::from_millis(85));
        let p = crate::layer::cursor();
        let h = unsafe { WindowFromPoint(p) };
        let next = widgets
            .iter()
            .position(|v| v.hwnd == h)
            .or_else(|| self.index(h))
            .filter(|&i| !self.hidden(cfg, i));
        if self.tip.target.map(|v| v.0) != next {
            self.hide_details();
            self.tip.target = next.map(|i| (i, now));
            return;
        }
        let Some((i, at)) = self.tip.target else {
            return;
        };
        if now.duration_since(at) < Duration::from_millis(450)
            || self.tip.redraw.is_some_and(|due| due > now)
        {
            return;
        }
        self.tip.redraw = Some(now + Duration::from_secs(2));
        let Some(r) = crate::layer::bounds(h) else {
            return;
        };
        let work = work_for(r);
        let caption = if cfg.stacks[i] != 0 && !cfg.column[i] {
            "Колесо мыши · листать стопку".into()
        } else {
            hint(i, stats)
        };
        let image = picture(fonts, i, stats, &caption);
        let (w, h) = (image.width() as i32, image.height() as i32);
        let (x, y) = if r.x - w - 6 >= work.x {
            (r.x - w - 6, r.y + (r.h - h) / 2)
        } else if r.right() + 6 + w <= work.right() {
            (r.right() + 6, r.y + (r.h - h) / 2)
        } else {
            (
                r.x + (r.w - w) / 2,
                if r.y - h - 6 >= work.y {
                    r.y - h - 6
                } else {
                    r.bottom() + 6
                },
            )
        };
        let pos = Rect::new(x, y, w, h).fit(work);
        let layer = self
            .tip
            .layer
            .get_or_insert_with(|| Layer::new("Neon · Подробности", false));
        if layer.upload(pos, &image, 255) {
            layer.place(pos, HWND_TOP)
        }
    }
}
