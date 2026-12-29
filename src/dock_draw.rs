use crate::{
    dock_apps::App,
    draw::{
        edge, fill, gradient, line, local, round, solid, text, Fonts, ICE, LILAC, PALE, PINK, WHITE,
    },
};
use tiny_skia::{PathBuilder, Pixmap, PixmapPaint, Transform};

#[path = "dock_style.rs"]
mod style;
pub(crate) use style::styled;
fn plate(width: u32, height: f32) -> Pixmap {
    let mut b = Pixmap::new(width, 48).unwrap();
    let w = width as f32;
    let t = Transform::identity();
    let p = round(2., 2. + (48. - height) / 2., w - 4., height - 4., 16.);
    line(&mut b, &p, &solid([187, 108, 239, 53]), 4., t);
    fill(
        &mut b,
        &p,
        &gradient(
            0.,
            0.,
            w,
            48.,
            &[
                [39, 23, 55, 246],
                [26, 16, 40, 246],
                [35, 18, 44, 246],
                [18, 13, 31, 246],
            ],
        ),
        t,
    );
    fill(
        &mut b,
        &p,
        &gradient(
            0.,
            2.,
            0.,
            44.,
            &[[233, 199, 255, 12], [0, 0, 0, 0], [7, 4, 19, 55]],
        ),
        t,
    );
    line(&mut b, &p, &edge(w, 48.), 1.6, t);
    b
}

fn highlight(b: &mut Pixmap, x: f32, w: f32, k: f32) {
    if k <= 0. {
        return;
    }
    let t = Transform::identity();
    let path = round(x - w / 2., 6., w, 36., 11.);
    fill(
        b,
        &path,
        &gradient(
            x,
            6.,
            0.,
            36.,
            &[
                [199, 171, 255, (59. * k) as u8],
                [203, 108, 222, (26. * k) as u8],
            ],
        ),
        t,
    );
    line(b, &path, &solid([232, 193, 255, (48. * k) as u8]), 1., t);
}
fn indicator(b: &mut Pixmap, x: f32, active: bool, inset: f32, alpha: f32) {
    let t = Transform::from_translate(0., -inset);
    if active {
        fill(
            b,
            &round(x - 12., 39., 24., 5., 2.5),
            &solid([233, 92, 213, (45. * alpha) as u8]),
            t,
        );
        fill(
            b,
            &round(x - 10., 40., 20., 3., 1.5),
            &gradient(
                x - 10.,
                40.,
                20.,
                0.,
                &[ICE, LILAC, PINK].map(|mut c| {
                    c[3] = (255. * alpha) as u8;
                    c
                }),
            ),
            t,
        )
    } else {
        fill(
            b,
            &round(x - 3., 40., 6., 2.5, 1.25),
            &solid([210, 193, 243, 185]),
            t,
        )
    }
}
fn hover_value(hover: Option<usize>, progress: f32, i: usize) -> f32 {
    if hover == Some(i) {
        progress.clamp(0., 1.)
    } else {
        0.
    }
}
// Saturated opaque pixels model the foreground colour of each icon.
fn accent(icon: Option<&Pixmap>) -> [u8; 3] {
    let mut sum = [0u32; 3];
    let mut weights = 0;
    if let Some(icon) = icon {
        for p in icon.data().as_chunks::<4>().0.iter().step_by(3) {
            if p[3] < 185 {
                continue;
            }
            let delta = p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
            if delta < 30 {
                continue;
            }
            for c in 0..3 {
                sum[c] += p[c] as u32 * delta as u32;
            }
            weights += delta as u32;
        }
    }
    if weights == 0 {
        return [LILAC[0], LILAC[1], LILAC[2]];
    }
    sum.map(|v| ((v / weights) as u8).saturating_add(12))
}
fn glow(b: &mut Pixmap, x: f32, y: f32, color: [u8; 3], k: f32) {
    let [r, g, blue] = color;
    for (radius, a) in [(19., 16.), (16., 21.), (13., 31.)] {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(r, g, blue, (k * a) as u8);
        fill(
            b,
            &PathBuilder::from_circle(x, y, radius).unwrap(),
            &paint,
            Transform::identity(),
        );
    }
}
struct Transition {
    start: std::time::Instant,
    entering: Vec<bool>,
    leaving: Vec<(usize, Pixmap)>,
}
pub struct Motion {
    effects: bool,
    pub zoom: bool,
    pub dividers: bool,
    pub icon_style: u8,
    pub progress: bool,
    pub counts: bool,
    pub halo: u8,
    pub subdued: f32,
    halo_x: f32,
    halo_strength: f32,
    shift: style::Slide,
    styled_icons: Vec<Option<Pixmap>>,
    borders: Vec<bool>,
    pressed: Option<usize>,
    compression: Vec<f32>,
    transition: Option<Transition>,
    colors: Vec<[u8; 3]>,
    cursor: Option<f32>,
    opacity: f32,
    pitch: f32,
    height: f32,
    plate: Option<Pixmap>,
    target: Option<usize>,
    levels: Vec<f32>,
    last: std::time::Instant,
    pulse: Option<(usize, std::time::Instant)>,
}
impl Motion {
    pub fn new() -> Self {
        Self {
            transition: None,
            colors: Vec::new(),
            cursor: None,
            opacity: 0.,
            pitch: 44.,
            height: 48.,
            plate: None,
            effects: true,
            zoom: true,
            dividers: true,
            icon_style: 0,
            progress: true,
            counts: true,
            halo: 50,
            subdued: 0.,
            halo_x: 0.,
            halo_strength: 0.,
            shift: Default::default(),
            styled_icons: vec![],
            borders: vec![],
            pressed: None,
            compression: Vec::new(),
            target: None,
            levels: Vec::new(),
            last: std::time::Instant::now(),
            pulse: None,
        }
    }
    pub fn set_effects(&mut self, value: bool) {
        self.effects = value;
    }
    pub fn reorder(&mut self, from: usize, to: usize, count: usize) {
        if self.effects {
            self.shift.shift(from, to, count);
        }
        self.icons_changed()
    }
    pub fn lighting(&mut self, x: Option<f32>, quiet: bool, animate: bool) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.035);
        let t = if animate { 1. - (-dt * 20.).exp() } else { 1. };
        let settle = |v: &mut f32, goal: f32, tol: f32| {
            if *v == goal {
                return false;
            }
            *v += t * (goal - *v);
            if (*v - goal).abs() < tol {
                *v = goal
            }
            true
        };
        let mut changed = settle(&mut self.subdued, if quiet { 1. } else { 0. }, 0.01);
        if let Some(pos) = x.filter(|_| self.halo > 0) {
            if self.halo_strength < 0.01 {
                self.halo_x = pos;
            }
            changed |= settle(&mut self.halo_x, pos, 0.5)
        }
        changed |= settle(
            &mut self.halo_strength,
            if x.is_some() {
                self.halo as f32 / 100.
            } else {
                0.
            },
            0.01,
        );
        changed
    }
    pub fn invalidate(&mut self) {
        self.plate = None;
        self.colors.clear();
    }
    pub fn icons_changed(&mut self) {
        self.colors.clear();
    }
    pub fn replace(&mut self, old: &[App], new: &[App]) {
        if !self.effects || !crate::ui::animations_enabled() {
            self.transition = None;
            return;
        }
        let entering: Vec<_> = new
            .iter()
            .map(|app| !old.iter().any(|a| a.same_slot(app)))
            .collect();
        let leaving: Vec<_> = old
            .iter()
            .enumerate()
            .filter(|(_, app)| !new.iter().any(|a| a.same_slot(app)))
            .filter_map(|(i, a)| Some((i, a.icon.clone()?)))
            .collect();
        if entering.contains(&true) || !leaving.is_empty() {
            self.transition = Some(Transition {
                start: std::time::Instant::now(),
                entering,
                leaving,
            });
        }
    }
    fn transition_progress(&self) -> f32 {
        self.transition.as_ref().map_or(1., |tr| {
            crate::motion::fraction(tr.start.elapsed().as_secs_f32() / 0.18)
        })
    }
    fn center(&self, i: usize) -> f32 {
        98. + self.pitch * (i as f32 + 0.5)
    }
    pub fn configure(&mut self, pitch: i32, height: i32) {
        self.shift = Default::default();
        self.pitch = pitch as f32;
        self.height = height as f32;
        self.cursor = None;
        self.invalidate();
    }
    pub fn activity(&mut self, apps: &[App], open: bool, animate: bool) -> bool {
        let goal = if open {
            Some(32.)
        } else {
            apps.iter()
                .position(|a| a.active && (!self.progress || a.progress.is_none()))
                .map(|i| self.center(i))
        };
        let t = if animate {
            1. - (-self.last.elapsed().as_secs_f32().min(0.03) * 22.).exp()
        } else {
            1.
        };
        let target = if goal.is_some() { 1. } else { 0. };
        let mut moving = false;
        self.opacity += (target - self.opacity) * t;
        if (self.opacity - target).abs() < 0.01 {
            self.opacity = target;
        } else {
            moving = true;
        }
        if let Some(goal) = goal {
            let x = self.cursor.get_or_insert(goal);
            *x += (goal - *x) * t;
            if (*x - goal).abs() < 0.15 {
                *x = goal
            } else {
                moving = true
            }
        } else if self.opacity == 0. {
            self.cursor = None;
        }
        moving
    }
    pub fn press(&mut self, slot: Option<usize>) {
        self.pressed = slot;
    }
    fn pressure(&self, i: usize) -> f32 {
        self.compression.get(i).copied().unwrap_or_default()
    }
    fn zoom_level(&self, i: usize) -> f32 {
        if self.effects && self.zoom {
            self.level(i)
        } else {
            0.
        }
    }
    pub fn launch(&mut self, slot: usize) {
        if self.effects && crate::ui::animations_enabled() {
            self.pulse = Some((slot, std::time::Instant::now()));
        }
    }
    pub fn advance(&mut self, hover: Option<usize>, count: usize, animate: bool) -> bool {
        let now = std::time::Instant::now();
        // A new hover should not inherit idle time. Subsequent frames use real elapsed time.
        let dt = (now - self.last)
            .as_secs_f32()
            .min(if self.target == hover { 0.1 } else { 0.012 });
        self.target = hover;
        self.last = now;
        self.levels.resize(count + 2, 0.);
        let mut moving = false;
        self.compression.resize(count + 2, 0.);
        for (i, v) in self.compression.iter_mut().enumerate() {
            let goal = if animate && self.pressed == Some(i) && hover == Some(i) {
                1.
            } else {
                0.
            };
            if *v != goal {
                *v = if !animate || (*v - goal).abs() < 0.01 {
                    goal
                } else {
                    *v + (goal - *v) * (1. - (-dt * 39.).exp())
                };
                moving = true;
            }
        }
        for (i, v) in self.levels.iter_mut().enumerate() {
            let goal = match hover {
                Some(j) if j == i => 1.,
                Some(j) if animate && j >= 2 && i >= 2 && j.abs_diff(i) == 1 => 0.17,
                _ => 0.,
            };
            if animate && (*v - goal).abs() > 0.005 {
                let speed = if goal > *v { 26. } else { 18. };
                *v += (goal - *v) * (1. - (-dt * speed).exp());
                moving = true;
            } else {
                *v = goal;
            }
        }
        if !animate
            || self.pulse.is_some_and(|(i, start)| {
                i >= count + 2 || now.duration_since(start).as_millis() >= 440
            })
        {
            self.pulse = None;
        }
        if !animate || self.transition_progress() >= 1. {
            self.transition = None;
        }
        self.shift.advance(count, animate)
            || moving
            || self.pulse.is_some()
            || self.transition.is_some()
    }
    fn level(&self, i: usize) -> f32 {
        self.levels.get(i).copied().unwrap_or_default()
    }
    fn bounce(&self, i: usize) -> f32 {
        let Some((j, t)) = self.pulse else { return 0. };
        if i != j {
            return 0.;
        }
        let u = (t.elapsed().as_secs_f32() / 0.44).min(1.);
        (u * std::f32::consts::TAU).sin().powi(2) * (1. - u)
    }
}
#[test]
fn launch_emphasis_stays_on_the_clicked_slot() {
    let mut m = Motion::new();
    m.pulse = Some((
        3,
        std::time::Instant::now() - std::time::Duration::from_millis(110),
    ));
    assert!(m.bounce(3) > 0.5);
    assert_eq!(m.bounce(2), 0.);
    m.set_effects(false);
    assert!(!m.advance(None, 3, false));
    assert_eq!(m.bounce(3), 0.);
}
#[test]
fn active_mark_fades_and_color_comes_from_icon() {
    let mut m = Motion::new();
    m.last -= std::time::Duration::from_millis(12);
    assert!(m.activity(&[], true, true));
    assert!(m.opacity > 0. && m.opacity < 1.);
    assert_eq!(m.cursor, Some(32.));
    assert!(!m.activity(&[], false, false));
    assert!(m.cursor.is_none());
    let mut p = Pixmap::new(32, 32).unwrap();
    p.fill(tiny_skia::Color::from_rgba8(25, 203, 72, 255));
    let [r, g, b] = accent(Some(&p));
    assert!(g > r && g > b);
}
#[test]
fn dock_motion_respects_reduced_motion() {
    let mut m = Motion::new();
    m.last -= std::time::Duration::from_millis(15);
    assert!(m.advance(Some(3), 4, true));
    assert!(m.level(2) > 0. && m.level(2) < m.level(3) && m.level(3) < 1.);
    assert!(!m.advance(Some(2), 4, false));
    assert_eq!((m.level(2), m.level(3)), (1., 0.));
}
pub fn dock(fonts: &Fonts, apps: &[App], motion: &mut Motion, open: bool) -> Pixmap {
    paint_dock(
        fonts,
        apps,
        motion,
        open,
        crate::dock_apps::badges_enabled(),
    )
}
fn paint_dock(
    fonts: &Fonts,
    apps: &[App],
    motion: &mut Motion,
    open: bool,
    show_badges: bool,
) -> Pixmap {
    let width = 108 + motion.pitch as u32 * apps.len() as u32;
    if motion.colors.len() != apps.len() {
        motion.colors = apps.iter().map(|a| accent(a.icon.as_ref())).collect();
        motion.styled_icons = apps
            .iter()
            .map(|a| styled(a.icon.as_ref()?, motion.icon_style))
            .collect();
        motion.borders.clear();
        if motion.dividers {
            let mut last = None;
            for a in apps {
                let key = if a.pinned() {
                    crate::dock_apps::groups::group(a)
                } else {
                    usize::MAX
                };
                motion.borders.push(last.is_some_and(|prev| prev != key));
                last = Some(key);
            }
        }
    }
    let inset = (48. - motion.height) / 2.;
    if motion.plate.as_ref().is_some_and(|p| p.width() != width) {
        motion.plate = None;
    }
    let mut b = motion
        .plate
        .get_or_insert_with(|| plate(width, motion.height))
        .clone();
    let t = Transform::identity();
    if motion.halo_strength > 0.01 {
        let center = tiny_skia::Point::from_xy(motion.halo_x, 24.);
        let stop = |offset, alpha: f32| {
            let mut ink = LILAC;
            ink[3] = (motion.halo_strength * alpha).round() as u8;
            tiny_skia::GradientStop::new(offset, crate::draw::color(ink))
        };
        if let Some(shader) = tiny_skia::RadialGradient::new(
            center,
            center,
            53.,
            vec![stop(0., 87.), stop(0.52, 28.), stop(1., 0.)],
            tiny_skia::SpreadMode::Pad,
            t,
        ) {
            let paint = tiny_skia::Paint {
                shader,
                ..Default::default()
            };
            fill(
                &mut b,
                &round(3., 3. + inset, width as f32 - 6., motion.height - 6., 15.),
                &paint,
                t,
            )
        }
    }
    if motion.dividers {
        for j in 0..apps.len() {
            if j == 0 || motion.borders.get(j) == Some(&true) {
                let x = 98. + motion.pitch * j as f32;
                fill(
                    &mut b,
                    &round(x - 0.7, 13., 1.4, 22., 0.7),
                    &solid([196, 168, 250, 109]),
                    t,
                );
            }
        }
    }
    let k = motion.level(0);
    highlight(&mut b, 32., 38., if open { 1. } else { k });
    let zoom = 0.14 * motion.zoom_level(0) - 0.16 * motion.pressure(0);
    let win = Transform::from_scale(1. + zoom, 1. + zoom).post_translate(-32. * zoom, -38. * zoom);
    let paint = gradient(
        20.,
        12.,
        24.,
        24.,
        &[[222, 199, 255, 255], LILAC, [230, 120, 238, 255], PINK],
    );
    for x in [18., 33.] {
        for y in [9., 24.] {
            fill(&mut b, &round(x, y, 13., 13., 0.9), &paint, win)
        }
    }

    let k = motion.level(1);
    highlight(&mut b, 76., 38., k);
    let zoom = 0.14 * motion.zoom_level(1) - 0.16 * motion.pressure(1);
    let lift = Transform::from_scale(1. + zoom, 1. + zoom).post_translate(-76. * zoom, -38. * zoom);
    let ink = solid(PALE);
    line(
        &mut b,
        &PathBuilder::from_circle(74., 22., 7.).unwrap(),
        &ink,
        2.,
        lift,
    );
    let mut handle = PathBuilder::new();
    handle.move_to(79., 27.);
    handle.line_to(85., 33.);
    line(&mut b, &handle.finish().unwrap(), &ink, 2.4, lift);
    let t_in = motion.transition_progress();
    if let Some(tr) = &motion.transition {
        for (i, icon) in &tr.leaving {
            let x = motion.center(*i).min(width as f32 - 29.);
            let size = 32. - inset - 10. * t_in;
            let scale = Transform::from_scale(size / 32., size / 32.)
                .post_translate(x - size / 2., 23. - size / 2. + t_in * 3.);
            b.draw_pixmap(
                0,
                0,
                icon.as_ref(),
                &PixmapPaint {
                    opacity: 1. - t_in,
                    quality: tiny_skia::FilterQuality::Bilinear,
                    ..Default::default()
                },
                scale,
                None,
            );
        }
    }
    for (i, app) in apps.iter().enumerate() {
        let opacity = if motion
            .transition
            .as_ref()
            .is_some_and(|tr| tr.entering.get(i) == Some(&true))
        {
            t_in
        } else {
            1.
        };
        let x = motion.center(i) + motion.shift.get(i) * motion.pitch;
        let k = motion.level(i + 2);
        let pulse = motion.bounce(i + 2);
        highlight(&mut b, x, 38., if app.active { 0.63 + 0.37 * k } else { k });
        let zoom = motion.zoom_level(i + 2);
        let press = motion.pressure(i + 2);
        let y = 23. - 1.8 * zoom - 1.2 * pulse + 1.6 * press;
        let intensity = if app.active { 0.58 + 0.42 * k } else { k };
        if intensity > 0.01 {
            glow(&mut b, x, y, motion.colors[i], intensity);
        }
        if let Some(icon) = motion.styled_icons[i].as_ref().or(app.icon.as_ref()) {
            let size = (32. + zoom * 5. + pulse * 3.5 - press * 5.)
                .min(motion.pitch - 1.)
                .min(38.)
                - inset
                - 8. * (1. - opacity);
            let scale = Transform::from_scale(size / 32., size / 32.)
                .post_translate(x - size / 2., y - size / 2.);
            b.draw_pixmap(
                0,
                0,
                icon.as_ref(),
                &PixmapPaint {
                    opacity,
                    quality: tiny_skia::FilterQuality::Bicubic,
                    ..Default::default()
                },
                scale,
                None,
            )
        } else {
            fill(
                &mut b,
                &round(x - 12., y - 12., 24., 24., 7.),
                &gradient(
                    x - 12.,
                    y - 12.,
                    24.,
                    24.,
                    &[[95, 77, 165, 255], [154, 53, 133, 255]],
                ),
                t,
            );
            let initial = app
                .name
                .trim()
                .chars()
                .next()
                .unwrap_or('·')
                .to_uppercase()
                .take(1)
                .collect::<String>();
            text(&mut b, &fonts.semibold, &initial, (x, y), 14., 0., WHITE)
        }
        if let Some(v) = app.progress.filter(|_| motion.progress) {
            fill(
                &mut b,
                &round(x - 16., 41. - inset, 32., 3., 1.5),
                &solid([90, 70, 116, 255]),
                t,
            );
            if v > 0 {
                fill(
                    &mut b,
                    &round(x - 16., 41. - inset, (0.32 * v as f32).max(3.), 3., 1.5),
                    &gradient(x - 16., 41., 32., 0., &[ICE, PINK]),
                    t,
                )
            }
        } else if (app.running || app.active) && (!app.active || open) {
            indicator(&mut b, x, false, inset, 1.);
        }
        // A neutral lavender count represents grouped windows, not unread items.
        let alert = show_badges && app.notifications > 0;
        let count = if alert {
            app.notifications as usize
        } else {
            if motion.counts {
                app.group_count()
            } else {
                0
            }
        };
        if motion.subdued < 1. && (alert || count > 1) {
            let alpha = (255. * (1. - motion.subdued) * opacity) as u8;
            let value = if count > 9 {
                "9+".to_string()
            } else {
                count.to_string()
            };
            let cx = x + 11.;
            let cy = 11.;
            let bubble = round(cx - 8., cy - 7., 16., 14., 7.);
            let mut tint = if alert { PINK } else { PALE };
            tint[3] = alpha;
            line(&mut b, &bubble, &solid([26, 16, 40, alpha]), 3., t);
            fill(&mut b, &bubble, &solid(tint), t);
            text(
                &mut b,
                &fonts.semibold,
                &value,
                (cx, cy),
                10.,
                0.,
                [35, 19, 55, alpha],
            );
        }
    }
    if let Some(x) = motion.cursor {
        indicator(
            &mut b,
            x.clamp(32., width as f32 - 22.),
            true,
            inset,
            motion.opacity,
        );
    }
    b
}

#[test]
fn dock_preview_effects() {
    let f = Fonts::load().unwrap();
    let mut apps: Vec<_> = (0..4).map(crate::dock_apps::test_pin).collect();
    for (i, a) in apps.iter_mut().enumerate() {
        let mut p = Pixmap::new(32, 32).unwrap();
        fill(
            &mut p,
            &round(1., 1., 30., 30., 8.),
            &gradient(
                0.,
                0.,
                32.,
                32.,
                &[[ICE, LILAC, PINK, ICE][i], [76, 43, 122, 255]],
            ),
            Transform::identity(),
        );
        text(
            &mut p,
            &f.semibold,
            ["A", "B", "C", "D"][i],
            (16., 16.),
            18.,
            0.,
            WHITE,
        );
        a.icon = Some(p);
    }
    apps[0].active = true;
    apps[2].notifications = 13;
    let mut m = Motion::new();
    m.activity(&apps, false, false);
    let mut out = Pixmap::new(378, 144).unwrap();
    let mut previous = None;
    for i in 0..3 {
        m.advance(None, apps.len(), false);
        if i > 0 {
            m.levels[3] = 1.;
        }
        if i == 2 {
            m.compression[3] = 1.;
        }
        let frame = paint_dock(&f, &apps, &mut m, false, true);
        let without = paint_dock(&f, &apps, &mut m, false, false);
        assert!(frame.data() != without.data());
        assert!(previous
            .as_ref()
            .is_none_or(|p: &Pixmap| p.data() != frame.data()));
        let temp = thermal(
            &f,
            if i == 0 {
                [None, None]
            } else {
                [Some(57), Some(64)]
            },
        );
        out.draw_pixmap(
            0,
            i * 48,
            frame.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        out.draw_pixmap(
            292,
            i * 48,
            temp.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        previous = Some(frame);
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        out.save_png(std::path::PathBuf::from(dir).join("dock-effects.png"))
            .unwrap();
    }
}
pub fn side_button(b: &mut Pixmap, x: f32, y: f32, favorite: bool, hot: bool) {
    let t = Transform::identity();
    let rect = round(x - 16., y - 17., 32., 34., 12.);
    fill(
        b,
        &rect,
        &solid([114, 78, 149, if hot { 155 } else { 54 }]),
        t,
    );
    line(
        b,
        &rect,
        &solid(if hot { LILAC } else { [179, 142, 255, 86] }),
        1.,
        t,
    );
    let mut path = PathBuilder::new();
    if favorite {
        for i in 0..10 {
            let r = if i % 2 == 0 { 9.5 } else { 4.5 };
            let angle = std::f32::consts::PI * (i as f32 / 5. - 0.5);
            let (a, b) = (x + r * angle.cos(), y + r * angle.sin());
            if i == 0 {
                path.move_to(a, b)
            } else {
                path.line_to(a, b)
            }
        }
        path.close();
    } else {
        for y in [y - 4., y + 2.] {
            path.move_to(x - 6., y + 3.);
            path.line_to(x, y - 2.);
            path.line_to(x + 6., y + 3.);
        }
    }
    let p = path.finish().unwrap();
    if favorite && hot {
        fill(b, &p, &solid(PINK), t)
    }
    line(b, &p, &solid(if hot { WHITE } else { PALE }), 1.5, t);
}
pub fn thermal(fonts: &Fonts, values: [Option<i32>; 2]) -> Pixmap {
    let count = values.iter().flatten().count();
    if count == 0 {
        return Pixmap::new(82, 48).unwrap();
    }
    let mut b = plate(82, 46.);
    for (i, value) in values.into_iter().enumerate() {
        let Some(value) = value else { continue };
        let y = if count == 1 {
            24.
        } else {
            16. + i as f32 * 16.
        };
        text(
            &mut b,
            &fonts.semibold,
            ["CPU", "GPU"][i],
            (22., y),
            11.,
            0.,
            [ICE, LILAC][i],
        );
        let s = format!("{value}°");
        text(&mut b, &fonts.semibold, &s, (57., y), 13., 0., WHITE);
    }
    b
}
#[test]
fn tray_temperature_follows_available_sources() {
    let fonts = Fonts::load().unwrap();
    let empty = thermal(&fonts, [None; 2]);
    assert!(empty.data().iter().all(|n| *n == 0));
    let gpu = thermal(&fonts, [None, Some(62)]);
    let cpu = thermal(&fonts, [Some(62), None]);
    assert!(gpu != cpu && cpu != empty && gpu != empty);
    assert!(gpu != thermal(&fonts, [Some(54), Some(62)]));
}
#[test]
fn pressure_is_local_and_released() {
    let mut m = Motion::new();
    m.press(Some(2));
    m.last -= std::time::Duration::from_millis(12);
    assert!(m.advance(Some(2), 2, true));
    assert!(m.pressure(2) > 0. && m.pressure(3) == 0.);
    m.zoom = false;
    assert_eq!(m.zoom_level(2), 0.);
    m.press(None);
    m.advance(None, 2, false);
    assert_eq!(m.pressure(2), 0.);
}
pub fn tray(
    fonts: &Fonts,
    hover: Option<usize>,
    progress: f32,
    language: &str,
    expanded: bool,
) -> Pixmap {
    tray_at(fonts, hover, progress, language, expanded, local())
}
pub(crate) fn tray_at(
    fonts: &Fonts,
    hover: Option<usize>,
    progress: f32,
    language: &str,
    expanded: bool,
    now: chrono::NaiveDateTime,
) -> Pixmap {
    let mut b = plate(254, 48.);
    let t = Transform::identity();
    fill(
        &mut b,
        &round(177., 11., 1., 26., 0.5),
        &solid([191, 150, 230, 76]),
        t,
    );
    for (i, x) in [20., 55., 90., 125., 214., 160.].into_iter().enumerate() {
        let k = if expanded && i == 0 {
            1.
        } else {
            hover_value(hover, progress, i)
        };
        highlight(&mut b, x, if i == 4 { 70. } else { 34. }, k);
        if i == 5 {
            text(
                &mut b,
                &fonts.semibold,
                language,
                (x, 24. - k),
                12.,
                0.,
                PALE,
            );
            continue;
        }
        if i == 4 {
            text(
                &mut b,
                &fonts.semibold,
                &now.format("%H:%M").to_string(),
                (x, 16. - k),
                14.,
                0.3,
                WHITE,
            );
            text(
                &mut b,
                &fonts.semibold,
                &now.format("%d.%m.%Y").to_string(),
                (x, 32. - k),
                11.,
                0.1,
                PALE,
            );
            continue;
        }
        let tr = Transform::from_translate(x, 24. - 2. * k);
        let ink = solid(if k > 0.5 { WHITE } else { PALE });
        let mut p = PathBuilder::new();
        match i {
            0 => {
                let dir = if expanded { -1. } else { 1. };
                p.move_to(-5., 2. * dir);
                p.line_to(0., -3. * dir);
                p.line_to(5., 2. * dir);
            }
            1 => {
                line(&mut b, &round(-8., -7., 16., 11., 2.), &ink, 1.55, tr);
                p.move_to(0., 4.);
                p.line_to(0., 7.);
                p.move_to(-4., 7.);
                p.line_to(4., 7.);
            }
            2 => {
                p.move_to(-8., -3.);
                p.line_to(-5., -3.);
                p.line_to(-1., -7.);
                p.line_to(-1., 7.);
                p.line_to(-5., 3.);
                p.line_to(-8., 3.);
                p.close();
                p.move_to(2., -3.);
                p.cubic_to(4., -1.6, 4., 1.6, 2., 3.);
                p.move_to(5., -6.);
                p.cubic_to(9., -3., 9., 3., 5., 6.);
            }
            _ => {
                p.move_to(-7., 5.);
                p.cubic_to(-3., 0., -8., -7., 0., -7.);
                p.cubic_to(8., -7., 3., 0., 7., 5.);
                p.close();
                p.move_to(-1.7, 7.5);
                p.quad_to(0., 9., 1.7, 7.5);
                p.move_to(0., -8.5);
                p.line_to(0., -7.);
            }
        }
        line(
            &mut b,
            &p.finish().unwrap(),
            &ink,
            if i == 0 { 1.9 } else { 1.55 },
            tr,
        );
    }
    b
}

fn sky_icon(b: &mut Pixmap, condition: &str) {
    use crate::draw::circle;
    let t = Transform::identity();
    let c = condition.to_lowercase();
    let snow = c.contains("снег") || c.contains("метел");
    let rain = c.contains("дожд") || c.contains("лив") || c.contains("морос");
    let storm = c.contains("гроз");
    let clear = c.contains("ясно") || c.contains("малообл") || c.contains("проясн");
    if clear {
        let (x, y) = if c.contains("ясно") {
            (31., 24.)
        } else {
            (35., 20.)
        };
        let sun = [255, 197, 121, 255];
        circle(b, x, y, 6., sun, t);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            circle(b, x + a.cos() * 9.7, y + a.sin() * 9.7, 1.3, sun, t);
        }
        if c.contains("ясно") {
            return;
        }
    }
    let wet = rain || snow || storm;
    let y = if wet { 28. } else { 31. };
    let mut p = PathBuilder::new();
    p.move_to(24., y);
    p.cubic_to(16., y, 17., y - 10., 24., y - 10.);
    p.cubic_to(26., y - 19., 38., y - 17., 38., y - 10.);
    p.cubic_to(46., y - 10., 46., y, 38., y);
    p.close();
    fill(
        b,
        &p.finish().unwrap(),
        &gradient(25., y - 14., 7., 14., &[PALE, ICE]),
        t,
    );
    if storm {
        let mut p = PathBuilder::new();
        p.move_to(31., 26.);
        p.line_to(35., 26.);
        p.line_to(32., 30.);
        p.line_to(35., 30.);
        p.line_to(28., 38.);
        p.line_to(30., 32.);
        p.line_to(27., 32.);
        p.close();
        fill(b, &p.finish().unwrap(), &solid([255, 205, 120, 255]), t);
    } else if wet {
        for x in [25., 31., 37.] {
            if snow {
                circle(b, x, 32.5, 1.35, WHITE, t)
            } else {
                let mut p = PathBuilder::new();
                p.move_to(x + 0.8, 31.);
                p.line_to(x - 0.8, 34.);
                line(
                    b,
                    &p.finish().unwrap(),
                    &solid([124, 213, 255, 255]),
                    1.8,
                    t,
                );
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherChip {
    pub city: String,
    pub temp: Option<i32>,
    pub condition: String,
    pub cached: bool,
    pub url: String,
}
impl WeatherChip {
    pub fn from_forecast(f: Option<&crate::weather::Forecast>) -> Self {
        Self {
            city: f.map_or("", |v| v.city.trim()).to_owned(),
            temp: f.map(|v| v.temp),
            condition: f.map_or("", |v| v.condition.as_str()).to_owned(),
            cached: f.is_some_and(|v| v.from_cache),
            url: f.map_or_else(|| crate::weather::URL.to_owned(), |v| v.url()),
        }
    }

    pub fn title(&self) -> &str {
        if self.city.is_empty() {
            "Погода"
        } else {
            &self.city
        }
    }
}

// Match the renderer's glyph advances, leaving room for the temperature.
fn city_label(fonts: &Fonts, city: &str) -> (String, f32) {
    let font = &fonts.semibold;
    const LIMIT: f32 = 95.;
    for size in [14., 13., 12., 11.] {
        let mut width = 0.;
        let mut cut = 0;
        let dots = font.metrics('…', size).advance_width;
        for (i, ch) in city.char_indices() {
            width += font.metrics(ch, size).advance_width;
            if width + dots <= LIMIT {
                cut = i + ch.len_utf8();
            }
            if width > LIMIT {
                break;
            }
        }
        if width <= LIMIT {
            return (city.into(), size);
        }
        if size == 11. {
            return (format!("{}…", city[..cut].trim_end()), size);
        }
    }
    unreachable!()
}

#[test]
fn weather_chip_long_city_stays_inside_pill() {
    let fonts = Fonts::load().unwrap();
    let mut chip = WeatherChip::from_forecast(None);
    chip.city = "Петропавловск-Камчатский".into();
    chip.temp = Some(-39);
    let (label, size) = city_label(&fonts, chip.title());
    assert!(label.ends_with('…'));
    assert!(
        label
            .chars()
            .map(|ch| fonts.semibold.metrics(ch, size).advance_width)
            .sum::<f32>()
            <= 95.
    );
    assert_eq!(city_label(&fonts, "Омск"), ("Омск".to_string(), 14.));
    let plain = background(920, &fonts, None, false);
    let current = background(920, &fonts, Some(&chip), false);
    chip.cached = true;
    let cached = background(920, &fonts, Some(&chip), false);
    assert_ne!(current.data(), cached.data());
    for (a, b) in plain
        .data()
        .as_chunks::<{ 920 * 4 }>()
        .0
        .iter()
        .zip(cached.data().as_chunks::<{ 920 * 4 }>().0)
    {
        assert_eq!(&a[200 * 4..], &b[200 * 4..]);
    }
    assert_eq!(
        background(919, &fonts, None, false).data(),
        background(919, &fonts, Some(&chip), false).data()
    );
}

pub fn background(
    width: i32,
    fonts: &Fonts,
    weather: Option<&WeatherChip>,
    highlight: bool,
) -> Pixmap {
    let w = width.max(1) as u32;
    let mut b = Pixmap::new(w, 48).unwrap();
    let t = Transform::identity();
    b.fill(crate::draw::color([17, 11, 26, 255]));
    b.fill_rect(
        tiny_skia::Rect::from_xywh(0., 0., w as f32, 48.).unwrap(),
        &gradient(
            0.,
            0.,
            w as f32,
            0.,
            &[
                [28, 18, 40, 255],
                [18, 11, 29, 255],
                [34, 18, 41, 255],
                [17, 12, 28, 255],
            ],
        ),
        t,
        None,
    );
    b.fill_rect(
        tiny_skia::Rect::from_xywh(0., 0., w as f32, 1.).unwrap(),
        &gradient(
            0.,
            0.,
            w as f32,
            0.,
            &[
                [108, 74, 148, 255],
                [64, 42, 90, 255],
                [129, 55, 109, 255],
                [84, 59, 114, 255],
            ],
        ),
        t,
        None,
    );
    if let Some(weather) = weather.filter(|_| width >= 920) {
        let p = round(8., 5., 190., 38., 16.);
        fill(
            &mut b,
            &p,
            &gradient(8., 5., 190., 38., &[[52, 35, 74, 255], [34, 21, 49, 255]]),
            t,
        );
        if highlight {
            fill(&mut b, &p, &solid([214, 164, 255, 32]), t);
        }
        line(
            &mut b,
            &p,
            &if highlight {
                edge(198., 38.)
            } else {
                solid([126, 89, 167, 175])
            },
            1.2,
            t,
        );
        sky_icon(&mut b, &weather.condition);
        if let Some(temp) = weather.temp {
            let degrees = format!(
                "{}{}°",
                if temp < 0 { "−" } else { "" },
                temp.unsigned_abs()
            );
            text(
                &mut b,
                &fonts.semibold,
                &degrees,
                (71., 24.),
                17.,
                0.,
                WHITE,
            );
            let (label, size) = city_label(fonts, weather.title());
            if weather.cached {
                text(
                    &mut b,
                    &fonts.semibold,
                    &label,
                    (141., 17.),
                    size.min(13.),
                    0.,
                    PALE,
                );
                text(&mut b, &fonts.semibold, "кэш", (141., 31.), 11., 0., LILAC);
            } else {
                text(&mut b, &fonts.semibold, &label, (141., 24.), size, 0., PALE);
            }
        } else {
            text(
                &mut b,
                &fonts.semibold,
                "Погода",
                (115., 17.),
                13.,
                0.,
                WHITE,
            );
            text(
                &mut b,
                &fonts.semibold,
                "Нет данных",
                (115., 31.),
                11.,
                0.,
                PALE,
            );
        }
    }
    b
}

pub fn tip(fonts: &Fonts, label: &str) -> Pixmap {
    let font = &fonts.semibold;
    let size = 13.;
    let mut title = String::new();
    let mut width = 0.;
    let ellipsis = font.metrics('…', size).advance_width;
    for ch in label.trim().chars().filter(|c| !c.is_control()) {
        let advance = font.metrics(ch, size).advance_width;
        if width + advance + ellipsis > 292. || title.len() > 768 {
            title.push('…');
            width += ellipsis;
            break;
        }
        title.push(ch);
        width += advance;
    }
    let w = (width.ceil() + 28.).clamp(48., 320.);
    let mut b = Pixmap::new(w as u32, 36).unwrap();
    let t = Transform::identity();
    let p = round(2., 2., w - 4., 32., 11.);
    line(&mut b, &p, &solid([15, 4, 25, 118]), 4., t);
    fill(
        &mut b,
        &p,
        &gradient(0., 0., w, 36., &[[47, 29, 67, 255], [20, 12, 33, 255]]),
        t,
    );
    line(&mut b, &p, &edge(w, 36.), 1.2, t);
    text(&mut b, font, &title, (w * 0.5, 18.), size, 0., WHITE);
    b
}
