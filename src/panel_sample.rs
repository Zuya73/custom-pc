//! Static settings examples. No shell handles, device queries or saved application names.
use crate::{
    config::{PanelMode, Settings},
    draw::{
        circle, fill, gradient, line, round, solid, text, Fonts, Ink, ICE, LILAC, PALE, PINK, WHITE,
    },
};
use tiny_skia::{PathBuilder, Pixmap, PixmapPaint, Transform};

struct Sample<'a> {
    b: Pixmap,
    f: &'a Fonts,
    c: &'a Settings,
}
pub(super) fn paint(f: &Fonts, cfg: &Settings, kind: usize) -> Pixmap {
    let mut s = Sample {
        b: Pixmap::new(412, 150).unwrap(),
        f,
        c: cfg,
    };
    match kind {
        0 => s.dock(),
        1 => s.start(),
        2 => s.tray(),
        3 => s.switcher(),
        4 => s.volume(),
        _ => s.gallery(),
    }
    s.b
}
const DIM: Ink = [118, 94, 152, 85];
const DARK: Ink = [22, 16, 39, 255];
impl Sample<'_> {
    fn card(&mut self, [x, y, w, h]: [f32; 4], on: bool) {
        let r = round(x, y, w, h, (self.c.radius as f32).min(h / 2.));
        let alpha = if self.c.acrylic { 235 } else { 255 };
        fill(
            &mut self.b,
            &r,
            &gradient(x, y, w, h, &[[46, 28, 66, alpha], [15, 11, 26, alpha]]),
            Transform::identity(),
        );
        if on {
            line(
                &mut self.b,
                &r,
                &gradient(x, y, w, 0., &[LILAC, PINK, LILAC]),
                1.5,
                Transform::identity(),
            )
        }
    }
    fn rect(&mut self, [x, y, w, h]: [f32; 4], r: f32, inks: &[Ink]) {
        let p = if inks.len() == 1 {
            solid(inks[0])
        } else {
            gradient(x, y, w, h, inks)
        };
        fill(
            &mut self.b,
            &round(x, y, w, h, r),
            &p,
            Transform::identity(),
        )
    }
    fn dot(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        circle(&mut self.b, x, y, r, c, Transform::identity())
    }
    fn label(&mut self, x: f32, y: f32, s: &str, size: f32, c: Ink) {
        text(&mut self.b, &self.f.semibold, s, (x, y), size, 0., c)
    }
    fn icon(&mut self, x: f32, y: f32, d: f32, n: usize) {
        let l = x - d / 2.;
        let top = y - d / 2.;
        if n == 0 {
            let a = d / 2. - 1.;
            for i in 0..4 {
                self.rect(
                    [
                        l + (i % 2) as f32 * (a + 2.),
                        top + (i / 2) as f32 * (a + 2.),
                        a,
                        a,
                    ],
                    0.7,
                    &[if self.c.panel_mode == PanelMode::Stock {
                        [48, 172, 255, 255]
                    } else {
                        [PALE, LILAC, LILAC, PINK][i]
                    }],
                );
            }
        } else if n == 1 {
            let mut path = PathBuilder::new();
            path.push_circle(x - 2., y - 2., d * 0.29);
            path.move_to(x + 3., y + 3.);
            path.line_to(x + d * 0.39, y + d * 0.39);
            line(
                &mut self.b,
                &path.finish().unwrap(),
                &solid(PALE),
                2.,
                Transform::identity(),
            )
        } else if n == 2 {
            self.rect(
                [l, top + d * 0.12, d * 0.52, d * 0.4],
                3.,
                &[[255, 170, 45, 255]],
            );
            self.rect(
                [l, top + d * 0.26, d, d * 0.62],
                3.,
                &[[255, 226, 127, 255], [255, 168, 45, 255]],
            );
        } else {
            let ink = [PINK, ICE, LILAC, ICE][n % 4];
            self.rect([l, top, d, d], d * 0.29, &[ink, [86, 48, 160, 255]]);
            match n {
                3 => {
                    let mut p = PathBuilder::new();
                    p.move_to(x, y - d * 0.34);
                    for (a, b) in [
                        (0.09, -0.09),
                        (0.34, 0.),
                        (0.09, 0.09),
                        (0., 0.34),
                        (-0.09, 0.09),
                        (-0.34, 0.),
                        (-0.09, -0.09),
                    ] {
                        p.line_to(x + a * d, y + b * d)
                    }
                    p.close();
                    fill(
                        &mut self.b,
                        &p.finish().unwrap(),
                        &solid(WHITE),
                        Transform::identity(),
                    )
                }
                4 => {
                    let mut p = PathBuilder::new();
                    p.move_to(x - d * 0.12, y - d * 0.23);
                    p.line_to(x + d * 0.24, y);
                    p.line_to(x - d * 0.12, y + d * 0.23);
                    p.close();
                    fill(
                        &mut self.b,
                        &p.finish().unwrap(),
                        &solid(WHITE),
                        Transform::identity(),
                    )
                }
                _ => self.label(x, y, if n == 5 { "</>" } else { "@" }, d * 0.56, WHITE),
            }
        }
    }
    fn packed(&mut self, x: f32, y: f32, size: f32, n: usize) {
        if n < 2 || self.c.dock_icons == 0 || self.c.panel_mode != PanelMode::Custom {
            self.icon(x, y, size, n);
            return;
        }
        let mut sample = Sample {
            b: Pixmap::new(32, 32).unwrap(),
            f: self.f,
            c: self.c,
        };
        sample.icon(16., 16., 30., n);
        if let Some(pic) = crate::dock_draw::styled(&sample.b, self.c.dock_icons) {
            self.b.draw_pixmap(
                0,
                0,
                pic.as_ref(),
                &PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bicubic,
                    ..Default::default()
                },
                Transform::from_scale(size / 32., size / 32.)
                    .post_translate(x - size / 2., y - size / 2.),
                None,
            );
        }
    }
    fn dock(&mut self) {
        let c = self.c;
        let custom = c.panel_mode == PanelMode::Custom;
        let stock = c.panel_mode == PanelMode::Stock;
        let gap = if custom {
            c.dock_margin.clamp(0, 28) as f32
        } else {
            6.
        };
        let h = if custom {
            c.dock_height.clamp(40, 48) as f32
        } else {
            48.
        };
        let pitch = if custom {
            c.dock_width.clamp(
                38,
                if c.dock_favorites || c.dock_second {
                    51
                } else {
                    58
                },
            ) as f32
        } else {
            44.
        };
        let w = if stock { 408. } else { pitch * 6. + 18. };
        let y = 148. - gap - h;
        if !stock && c.audio {
            let levels: Vec<_> = (0..128)
                .map(|i| {
                    let a = i as f32;
                    0.12 + 0.73 * (a * 0.09).sin().abs() * (0.6 + 0.4 * (a * 0.42).cos().abs())
                })
                .collect();
            let p = crate::visualizer::spectrum(406, &levels, c, 0.3);
            self.b.draw_pixmap(
                3,
                y as i32 - p.height() as i32 - 4,
                p.as_ref(),
                &PixmapPaint {
                    opacity: c.spectrum_opacity.min(100) as f32 / 100.,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            );
        }
        self.card([206. - w / 2., y, w, h], custom || (!stock && c.dock));
        if custom && c.dock_favorites {
            crate::dock_draw::side_button(&mut self.b, 186. - w / 2., y + h / 2., true, false);
        }
        if custom && c.dock_second {
            crate::dock_draw::side_button(&mut self.b, 226. + w / 2., y + h / 2., false, false);
        }
        if custom && c.dock_dividers {
            for dx in [-1., 1.] {
                self.rect([205. + dx * pitch, y + 12., 1.5, h - 24.], 0.7, &[LILAC]);
            }
        }
        if custom && c.halo > 0 && c.animations && c.dock_effects {
            self.dot(
                206. + 1.5 * pitch,
                y + h / 2.,
                24.,
                [175, 120, 255, (c.halo as f32 * 0.52) as u8],
            );
        }
        for i in 0..6 {
            let x = 206. + (i as f32 - 2.5) * pitch;
            let hover = i == 4 && custom && c.dock_effects && c.animations && c.dock_zoom;
            if i == 4 {
                self.rect([x - 18., y + 3., 36., h - 6.], 8., &[DIM]);
                if hover {
                    self.dot(x, y + h / 2., 18., [255, 87, 187, 55]);
                }
                self.rect([x - 10., y + h - 4., 20., 3.], 1.5, &[LILAC, PINK]);
            }
            self.packed(
                x,
                y + h / 2. - if hover { 3. } else { 0. },
                if hover { h * 0.71 } else { h * 0.56 },
                if custom && i >= 2 {
                    2 + (i - 2 + c.dock_set as usize) % 5
                } else {
                    i
                },
            );
            if i == 2 && custom && c.dock_progress {
                self.rect([x - 15., y + h - 6., 30., 3.], 1.5, &[DIM]);
                self.rect([x - 15., y + h - 6., 18., 3.], 1.5, &[ICE, PINK])
            }
            if i == 4 && custom && c.dock_launch && c.animations && c.dock_effects {
                for j in 0..3 {
                    self.dot(
                        x - 3. * j as f32,
                        y - 4. - j as f32 * 6.,
                        1.5 + j as f32 / 2.,
                        LILAC,
                    );
                }
            }
            if i == 5 && custom && c.dock_counts {
                self.dot(x + 10., y + 11., 7., PALE);
                self.label(x + 10., y + 11., "2", 10., DARK);
            }
            if i == 3 && custom && c.notifications && c.dock_badges {
                self.dot(x + 10., y + 11., 7., PINK);
                self.label(x + 10., y + 11., "3", 10., DARK);
            }
        }
        if custom && c.dock_quiet {
            self.rect([206. - w / 2., y, w, h], 16., &[[10, 8, 19, 75]]);
        }
    }
    fn start(&mut self) {
        self.card(
            [10., 3., 392., 144.],
            self.c.panel_mode == PanelMode::Custom || self.c.start,
        );
        self.rect([24., 14., 364., 30.], 14., &[DARK]);
        self.icon(42., 29., 18., 1);
        self.label(155., 29., "Поиск приложений   /команда", 12., PALE);
        if self.c.start_history {
            self.label(335., 29., "Недавние", 12., LILAC);
        }
        let active = self.c.dock_set.min(4) as usize;
        self.rect([24. + 76. * active as f32, 51., 65., 22.], 10., &[DIM]);
        for (i, name) in crate::dock_apps::groups::NAMES.iter().enumerate() {
            self.label(
                56. + i as f32 * 76.,
                62.,
                name,
                12.,
                if i == active { WHITE } else { LILAC },
            )
        }
        let n = self.c.start_columns.clamp(4, 8) as usize;
        for (i, name) in [
            "Папки",
            "Фото",
            "Музыка",
            "Код",
            "Почта",
            "Чат",
            "Видео",
            "Игры",
        ]
        .iter()
        .take(n)
        .enumerate()
        {
            let x = 22. + (i as f32 + 0.5) * 368. / n as f32;
            self.packed(x, 97., 28., 2 + i % 5);
            self.label(x, 126., name, if n > 6 { 10. } else { 12. }, WHITE)
        }
        if self.c.panel_mode == PanelMode::Custom {
            let k = self.c.start_scale.clamp(80, 120) as f32 / 120.;
            let mut scaled = Pixmap::new(412, 150).unwrap();
            let x = (1. - k)
                * match self.c.start_side {
                    1 => 0.,
                    2 => 412.,
                    _ => 206.,
                };
            scaled.draw_pixmap(
                0,
                0,
                self.b.as_ref(),
                &PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bicubic,
                    ..Default::default()
                },
                Transform::from_scale(k, k).post_translate(x, 150. * (1. - k)),
                None,
            );
            self.b = scaled;
        }
    }
    fn tray(&mut self) {
        let c = self.c;
        self.card(
            [56., 91., 300., 46.],
            c.panel_mode == PanelMode::Custom || c.islands,
        );
        let mut arrow = PathBuilder::new();
        arrow.move_to(77., 116.);
        arrow.line_to(82., 111.);
        arrow.line_to(87., 116.);
        line(
            &mut self.b,
            &arrow.finish().unwrap(),
            &solid(PALE),
            1.7,
            Transform::identity(),
        );
        self.label(124., 114., "РУС", 13., WHITE);
        line(
            &mut self.b,
            &round(160., 107., 16., 11., 2.),
            &solid(PALE),
            1.5,
            Transform::identity(),
        );
        self.rect([167., 118., 2., 3.], 0.5, &[PALE]);
        self.rect([163., 121., 10., 1.5], 0.5, &[PALE]);
        self.speaker(207., 114.);
        let mut bell = PathBuilder::new();
        bell.move_to(242., 119.);
        bell.line_to(244., 115.);
        bell.cubic_to(243., 103., 255., 103., 254., 115.);
        bell.line_to(256., 119.);
        bell.close();
        line(
            &mut self.b,
            &bell.finish().unwrap(),
            &solid(PALE),
            1.5,
            Transform::identity(),
        );
        self.dot(249., 122., 1.4, PALE);
        if c.notifications {
            self.dot(255., 107., 3.5, PINK)
        }
        self.label(311., 106., "18:42", 14., WHITE);
        self.label(311., 122., "07.08.2026", 11., PALE);
        if c.notifications {
            self.card([56., 12., 300., 67.], true);
            self.icon(87., 45., 32., 6);
            self.label(177., 35., "Уведомления", 15., WHITE);
            self.label(194., 55., "Новое сообщение", 13., PALE);
            self.label(320., 35., "18:41", 12., LILAC);
        } else {
            self.card([99., 24., 214., 43.], c.caps_osd || c.language_osd);
            self.label(
                206.,
                45.,
                match (c.caps_osd, c.language_osd) {
                    (true, true) => "Caps Lock   ·   РУС",
                    (true, false) => "Caps Lock",
                    (false, true) => "РУС",
                    _ => "Нет уведомлений",
                },
                14.,
                PALE,
            )
        }
        if c.dock_temps && c.panel_mode == PanelMode::Custom {
            let mut b = Pixmap::new(412, 150).unwrap();
            b.draw_pixmap(
                44,
                0,
                self.b.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            let temp = crate::dock_draw::thermal(self.f, [Some(54), Some(62)]);
            b.draw_pixmap(
                11,
                90,
                temp.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            self.b = b;
        }
    }
    fn speaker(&mut self, x: f32, y: f32) {
        let mut p = PathBuilder::new();
        p.move_to(x - 10., y - 3.);
        for (a, b) in [(-6., -3.), (-1., -8.), (-1., 8.), (-6., 3.), (-10., 3.)] {
            p.line_to(x + a, y + b)
        }
        p.close();
        fill(
            &mut self.b,
            &p.finish().unwrap(),
            &solid(PALE),
            Transform::identity(),
        );
        let mut p = PathBuilder::new();
        for i in [4., 8.] {
            p.move_to(x + i - 1., y - i + 1.);
            p.quad_to(x + i * 1.6, y, x + i - 1., y + i - 1.)
        }
        line(
            &mut self.b,
            &p.finish().unwrap(),
            &solid(PALE),
            1.6,
            Transform::identity(),
        )
    }
    fn volume(&mut self) {
        let active = self.c.volume_osd;
        self.card([32., 38., 348., 74.], active);
        self.speaker(63., 75.);
        self.label(133., 61., "Громкость", 15., WHITE);
        self.label(338., 61., "68 %", 15., PALE);
        self.rect([93., 85., 260., 6.], 3., &[DIM]);
        self.rect(
            [93., 85., 177., 6.],
            3.,
            if active { &[ICE, LILAC, PINK] } else { &[PALE] },
        );
        self.dot(270., 88., 6., WHITE)
    }
    fn art(&mut self, x: f32, y: f32, code: bool) {
        self.rect([x, y, 166., 85.], 9., &[DARK, [49, 27, 83, 255]]);
        if code {
            for i in 0..6 {
                let yy = y + 14. + i as f32 * 11.;
                self.rect([x + 11., yy, 6., 4.], 2., &[DIM]);
                let l = x + 26. + (i % 3) as f32 * 9.;
                self.rect([l, yy, 27., 4.], 2., &[[ICE, LILAC, PINK][i % 3]]);
                self.rect([l + 33., yy, 42. + (i % 4) as f32 * 10., 4.], 2., &[DIM])
            }
        } else {
            self.dot(x + 118., y + 31., 18., PINK);
            for i in 0..26 {
                let h = 9. + ((i * 37) % 29) as f32;
                self.rect(
                    [x + 6. + 6. * i as f32, y + 77. - h, 5., h],
                    1.,
                    &[LILAC, DARK],
                )
            }
        }
    }
    fn switcher(&mut self) {
        self.card([7., 5., 398., 140.], self.c.switcher);
        self.label(94., 25., "Открытые окна", 15., WHITE);
        self.label(204., 25., "2 / 3", 12., LILAC);
        self.rect([18., 75., 198., 30.], 8., &[DIM]);
        for (i, s) in ["Проекты", "Дизайн", "Музыка"].iter().enumerate() {
            let y = 56. + i as f32 * 34.;
            self.icon(39., y, 22., i + 2);
            self.label(102., y, s, 13., WHITE)
        }
        self.art(226., 32., false)
    }
    fn gallery(&mut self) {
        for i in 0..2 {
            let x = 8. + i as f32 * 202.;
            self.card([x, 8., 194., 134.], i == 0);
            self.label(x + 66., 28., ["Макет", "Редактор"][i], 14., WHITE);
            if i == 0 {
                self.dot(x + 173., 28., 10., PINK)
            }
            self.label(x + 173., 27., "×", 18., WHITE);
            self.art(x + 14., 44., i == 1)
        }
    }
}

#[test]
fn icon_styles_differ_without_effects() {
    let f = Fonts::load().unwrap();
    let mut cfg = Settings::new(Default::default());
    cfg.panel_mode = PanelMode::Custom;
    cfg.animations = false;
    cfg.dock_effects = false;
    let mut frames = Vec::new();
    let mut sheet = Pixmap::new(412, 318).unwrap();
    for i in 0..=5 {
        cfg.dock_icons = i;
        let p = paint(&f, &cfg, 0);
        assert!(!frames.contains(&p));
        let crop = p
            .clone_rect(tiny_skia::IntRect::from_xywh(0, 91, 412, 53).unwrap())
            .unwrap();
        sheet.draw_pixmap(
            0,
            i as i32 * 53,
            crop.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        frames.push(p);
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        sheet
            .save_png(std::path::PathBuf::from(dir).join("icon-styles.png"))
            .unwrap();
    }
}
#[test]
fn panel_sample_examples() {
    let f = Fonts::load().unwrap();
    let mut c = Settings::new(crate::config::Rect::new(0, 0, 2560, 1440));
    c.panel_mode = PanelMode::Custom;
    c.notifications = true;
    c.dock_temps = true;
    c.dock_badges = true;
    c.start_side = 1;
    c.dock_set = 2;
    c.dock_icons = 1;
    c.start_columns = 8;
    c.switcher = true;
    c.volume_osd = true;
    c.audio = true;
    for k in 0..6 {
        let p = paint(&f, &c, k);
        assert_eq!((p.width(), p.height()), (412, 150));
        assert!(p.data().iter().any(|a| *a > 0));
        let mut alt = c.clone();
        match k {
            0 => alt.audio = false,
            1 => alt.radius = 0,
            2 => alt.notifications = false,
            3 => alt.switcher = false,
            4 => alt.volume_osd = false,
            _ => alt.acrylic = !c.acrylic,
        }
        assert!(paint(&f, &alt, k).data() != p.data());
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            p.save_png(std::path::PathBuf::from(dir).join(format!("sample{k}.png")))
                .unwrap()
        }
    }
}
