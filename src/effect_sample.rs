//! Offscreen previews. The caller has already selected the active palette.
//! Never invoke the shell, poll devices or look at the user's clipboard here.
use crate::{
    config::Settings,
    draw::{
        circle, edge, fill, gradient, line, round, solid, text, Fonts, Ink, ICE, LILAC, PALE, PINK,
        WHITE,
    },
};
use tiny_skia::{PathBuilder, Pixmap, PixmapPaint, Transform};
const SUB: Ink = [192, 178, 217, 255];
const PANEL: Ink = [47, 33, 69, 235];
const INSET: Ink = [17, 11, 29, 235];
const DIM: Ink = [140, 128, 165, 255];
const T: Transform = Transform {
    sx: 1.,
    sy: 1.,
    kx: 0.,
    ky: 0.,
    tx: 0.,
    ty: 0.,
};

struct Canvas<'a> {
    image: Pixmap,
    fonts: &'a Fonts,
}
impl Canvas<'_> {
    fn label(&mut self, txt: &str, x: f32, y: f32, size: f32, c: Ink) {
        text(
            &mut self.image,
            &self.fonts.semibold,
            txt,
            (x, y),
            size,
            0.,
            c,
        )
    }
    fn left(&mut self, txt: &str, x: f32, y: f32, size: f32, c: Ink) {
        let w = txt
            .chars()
            .map(|ch| self.fonts.semibold.metrics(ch, size).advance_width)
            .sum::<f32>();
        self.label(txt, x + w * 0.5, y, size, c);
    }
    fn tile(&mut self, [x, y, w, h]: [f32; 4], radius: f32, c: Ink) {
        fill(&mut self.image, &round(x, y, w, h, radius), &solid(c), T);
    }
    fn band(&mut self, [x, y, w, h]: [f32; 4], radius: f32) {
        fill(
            &mut self.image,
            &round(x, y, w, h, radius),
            &gradient(x, y, w, h, &[ICE, LILAC, PINK]),
            T,
        );
    }
    fn outline(&mut self, [x, y, w, h]: [f32; 4], radius: f32) {
        line(
            &mut self.image,
            &round(x, y, w, h, radius),
            &edge(412., 150.),
            1.4,
            T,
        );
    }
    fn status(&mut self, title: &str, state: &str, on: bool) {
        self.left(title, 20., 23., 16., WHITE);
        let width = state
            .chars()
            .map(|ch| self.fonts.semibold.metrics(ch, 12.).advance_width)
            .sum::<f32>()
            + 32.;
        let x = 393. - width;
        self.tile([x, 11., width, 24.], 12., PANEL);
        let color = if on { ICE } else { DIM };
        circle(&mut self.image, x + 12., 23., 3., color, T);
        self.left(state, x + 21., 23., 12., color);
    }
    fn folder(&mut self, x: f32, y: f32, neon: bool) {
        self.tile(
            [x, y, 18., 11.],
            3.,
            if neon { ICE } else { [250, 173, 47, 255] },
        );
        self.tile(
            [x, y + 4., 38., 24.],
            4.,
            if neon { LILAC } else { [247, 172, 46, 255] },
        );
        if neon {
            self.band([x, y + 8., 38., 22.], 4.);
            self.label("N", x + 19., y + 18., 15., INSET);
        } else {
            self.tile([x, y + 8., 38., 22.], 4., [255, 214, 105, 255]);
        }
    }
    fn spectrum(&mut self, cfg: &Settings, phase: f32) {
        let title =
            ["Зеркало", "Волна", "Спектр", "Частицы", "Сияние"][cfg.spectrum_style.min(4) as usize];
        self.status(
            title,
            if !cfg.audio {
                "Выключен"
            } else if cfg.media_only {
                "Только медиа"
            } else {
                "Весь звук"
            },
            cfg.audio,
        );
        let levels: [f32; 72] = std::array::from_fn(|i| {
            let x = i as f32 + phase * 13.;
            0.1 + 0.42 * (x * 0.15 + 1.).sin().powi(2) + 0.4 * (x * 0.57).sin().powi(6)
        });
        let sample = crate::visualizer::spectrum(372, &levels, cfg, 1.3 + phase);
        self.image.draw_pixmap(
            20,
            46,
            sample.as_ref(),
            &PixmapPaint {
                opacity: cfg.spectrum_opacity as f32 / 100. * if cfg.audio { 1. } else { 0.42 },
                ..Default::default()
            },
            T,
            None,
        );
        self.band([20., 103., 372., 1.5], 0.7);
        self.label(
            &format!(
                "Высота {} %     ·     Усиление {} %     ·     {} мс",
                cfg.spectrum_height, cfg.sensitivity, cfg.spectrum_decay
            ),
            206.,
            124.,
            13.,
            PALE,
        );
    }
    fn cursors(&mut self, cfg: &Settings) {
        use crate::palette::{
            pointer_image,
            system_cursor::{hand, strokes},
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{OCR_IBEAM, OCR_SIZENWSE, OCR_WAIT};
        self.status(
            "Курсоры",
            if !cfg.neon_cursors {
                "Выключены"
            } else if cfg.system_cursors {
                "Windows"
            } else {
                "Только Neon"
            },
            cfg.neon_cursors,
        );
        let shapes = [
            pointer_image(40),
            hand(40),
            strokes(OCR_IBEAM, 40),
            strokes(OCR_SIZENWSE, 40),
            strokes(OCR_WAIT, 40),
        ];
        for (i, p) in shapes.into_iter().enumerate() {
            let x = 20. + 76. * i as f32;
            let on = cfg.neon_cursors && (i == 0 || cfg.system_cursors);
            self.tile([x, 46., 68., 62.], 11., if on { PANEL } else { INSET });
            if on {
                self.outline([x, 46., 68., 62.], 11.);
            }
            if let Some(img) = p {
                self.image.draw_pixmap(
                    x as i32 + if i == 0 { 19 } else { 14 },
                    57,
                    img.as_ref(),
                    &PixmapPaint {
                        opacity: if on { 1. } else { 0.55 },
                        ..Default::default()
                    },
                    T,
                    None,
                );
            }
            self.label(
                ["Стрелка", "Ссылка", "Текст", "Размер", "Занято"][i],
                x + 34.,
                124.,
                12.,
                if on { WHITE } else { SUB },
            );
        }
    }
    fn swatches(&mut self, cfg: &Settings) {
        let name = crate::palette::THEMES
            .get(cfg.accent as usize)
            .copied()
            .unwrap_or("Neon");
        self.status(
            name,
            if cfg.acrylic {
                "Стекло"
            } else {
                "Без стекла"
            },
            cfg.acrylic,
        );
        self.band([20., 46., 372., 23.], 6.);
        for (i, color) in [ICE, LILAC, PINK].into_iter().enumerate() {
            let x = 20. + 126. * i as f32;
            let [r, g, b, _] = crate::palette::map(color);
            self.tile([x, 81., 120., 31.], 7., INSET);
            self.tile([x + 8., 88., 17., 17.], 5., color);
            self.left(&format!("#{r:02X}{g:02X}{b:02X}"), x + 33., 96., 14., PALE);
        }
        self.label(
            &format!(
                "Скругление {} px    ·    Непрозрачность {} %",
                cfg.radius, cfg.card_opacity
            ),
            206.,
            129.,
            12.,
            SUB,
        );
    }
    fn explorer(&mut self, cfg: &Settings) {
        self.status(
            "Проводник",
            if cfg.focus_border {
                "Рамка активна"
            } else {
                "Без рамки"
            },
            cfg.focus_border,
        );
        self.tile([21., 43., 370., 93.], 10., INSET);
        self.tile(
            [21., 43., 370., 27.],
            9.,
            if cfg.explorer_style {
                PANEL
            } else {
                [43, 43, 47, 255]
            },
        );
        self.left(
            "Проекты",
            37.,
            56.,
            12.,
            if cfg.explorer_style { ICE } else { WHITE },
        );
        self.label("−     □     ×", 345., 55., 14., WHITE);
        if cfg.focus_border {
            self.outline([21., 43., 370., 93.], 10.);
        }
        for (i, name) in ["Дизайн", "Звуки", "Фото", "Видео"].into_iter().enumerate()
        {
            let x = 67. + i as f32 * 92.;
            self.folder(x - 19., 77., i != 0);
            self.label(name, x, 120., 12., PALE);
        }
    }
    fn shelf(&mut self, cfg: &Settings) {
        self.status(
            "Файловая полка",
            if cfg.file_shelf {
                "Включена"
            } else {
                "Выключена"
            },
            cfg.file_shelf,
        );
        let mut frame = round(20., 44., 372., 90., 12.);
        if cfg.file_shelf {
            self.outline([20., 44., 372., 90.], 12.);
        } else {
            line(&mut self.image, &frame, &solid(DIM), 1., T);
        }
        for (i, (ext, name, color)) in [
            ("PNG", "Город", ICE),
            ("PDF", "Схема", PINK),
            ("ZIP", "Архив", LILAC),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 65. + 86. * i as f32;
            self.tile(
                [x - 17., 56., 34., 40.],
                5.,
                if cfg.file_shelf { color } else { DIM },
            );
            self.tile([x + 5., 56., 12., 11.], 3., [255, 255, 255, 135]);
            self.label(ext, x, 80., 12., INSET);
            self.label(name, x, 113., 12., PALE);
        }
        frame = round(299., 56., 74., 66., 10.);
        line(
            &mut self.image,
            &frame,
            &solid(if cfg.file_shelf { LILAC } else { DIM }),
            1.,
            T,
        );
        self.label(
            "+",
            336.,
            85.,
            26.,
            if cfg.file_shelf { WHITE } else { DIM },
        );
    }
    fn hud(&mut self, cfg: &Settings) {
        self.status(
            "Игровой HUD",
            if cfg.game_hud {
                "Включён"
            } else {
                "Выключен"
            },
            cfg.game_hud,
        );
        self.tile([20., 46., 372., 41.], 12., INSET);
        if cfg.game_hud {
            self.outline([20., 46., 372., 41.], 12.);
        }
        for (i, (txt, c)) in [
            ("165 FPS", ICE),
            ("CPU  61°", WHITE),
            ("GPU  65°", PINK),
            ("00:42:15", LILAC),
        ]
        .into_iter()
        .enumerate()
        {
            self.label(
                txt,
                67. + i as f32 * 93.,
                66.,
                15.,
                if cfg.game_hud { c } else { DIM },
            );
        }
        let mut curve = PathBuilder::new();
        for i in 0..=92 {
            let u = i as f32;
            let y = 112.
                + 4. * (u * 0.65).sin()
                + 2.8 * (u * 0.21).cos()
                + 15. * (u * 0.13).sin().powi(40);
            if i == 0 {
                curve.move_to(22., y);
            } else {
                curve.line_to(22. + 4. * u, y);
            }
        }
        if let Some(path) = curve.finish() {
            line(
                &mut self.image,
                &path,
                &gradient(20., 100., 372., 15., &[ICE, LILAC, PINK]),
                2.,
                T,
            );
        }
    }
    fn indicators(&mut self, cfg: &Settings) {
        self.left("Индикаторы ввода", 20., 23., 16., WHITE);
        for (i, (title, key, on)) in [
            ("Caps Lock", "A", cfg.caps_osd),
            ("Язык ввода", "РУС", cfg.language_osd),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 20. + 191. * i as f32;
            self.tile([x, 45., 181., 87.], 13., if on { PANEL } else { INSET });
            if on {
                self.outline([x, 45., 181., 87.], 13.);
            }
            self.tile([x + 12., 65., 50., 47.], 9., INSET);
            self.label(
                key,
                x + 37.,
                88.,
                if i == 0 { 21. } else { 15. },
                if on { ICE } else { DIM },
            );
            self.left(title, x + 73., 76., 15., WHITE);
            self.left(
                if on {
                    "Включён"
                } else {
                    "Выключен"
                },
                x + 73.,
                100.,
                13.,
                if on { LILAC } else { DIM },
            );
        }
    }
    fn desktop(&mut self, cfg: &Settings) {
        self.status(
            "Рабочий стол",
            if cfg.desktop_toggle {
                "Двойной клик · скрыть"
            } else {
                "Не скрывать"
            },
            cfg.desktop_toggle,
        );
        for (i, title) in ["Этот ПК", "Проекты", "Фото", "Заметки"]
            .into_iter()
            .enumerate()
        {
            let x = 65. + 94. * i as f32;
            let rect = [x - 41., 46., 82., 84.];
            let shape = round(rect[0], rect[1], rect[2], rect[3], 12.);
            if cfg.desktop_icons {
                line(&mut self.image, &shape, &solid([179, 142, 255, 124]), 1., T);
            }
            if i == 1 && cfg.desktop_glow {
                for (width, alpha) in [(12., 13), (7., 26), (4., 36)] {
                    line(
                        &mut self.image,
                        &shape,
                        &solid([179, 142, 255, alpha]),
                        width,
                        T,
                    );
                }
                self.tile(rect, 12., [179, 142, 255, 42]);
                self.outline(rect, 12.);
            }
            match i {
                0 => {
                    self.tile([x - 21., 60., 42., 28.], 3., PALE);
                    self.band([x - 19., 62., 38., 24.], 2.);
                    self.tile([x - 2., 88., 4., 6.], 1., PALE);
                    self.tile([x - 10., 93., 20., 2.], 1., PALE);
                }
                1 => self.folder(x - 19., 62., false),
                2 => {
                    self.tile([x - 19., 61., 38., 32.], 5., ICE);
                    circle(&mut self.image, x + 9., 69., 3., WHITE, T);
                    let mut ridge = PathBuilder::new();
                    ridge.move_to(x - 17., 90.);
                    for (dx, y) in [(-6., 72.), (4., 84.), (10., 79.), (17., 90.)] {
                        ridge.line_to(x + dx, y);
                    }
                    ridge.close();
                    fill(&mut self.image, &ridge.finish().unwrap(), &solid(PANEL), T);
                }
                _ => {
                    self.tile([x - 14., 59., 28., 35.], 4., WHITE);
                    for n in 0..4 {
                        self.tile(
                            [
                                x - 9.,
                                66. + 6. * n as f32,
                                if n == 3 { 10. } else { 18. },
                                2.,
                            ],
                            1.,
                            LILAC,
                        );
                    }
                }
            }
            self.label(title, x, 112., 13., WHITE);
        }
        if let Some(cursor) = crate::palette::pointer_image(25) {
            self.image
                .draw_pixmap(173, 82, cursor.as_ref(), &PixmapPaint::default(), T, None);
        }
    }
    fn sounds(&mut self, cfg: &Settings) {
        let enabled = cfg.sound_fx;
        let volume = cfg.sound_volume.min(100);
        let audible = enabled && volume > 0;
        self.status(
            ["Звуки · Неон", "Звуки · Мягко", "Звуки · Импульс"][cfg.sound_style as usize],
            if enabled {
                "Включены"
            } else {
                "Выключены"
            },
            enabled,
        );
        let signal = if audible { ICE } else { DIM };
        self.tile([20., 47., 76., 82.], 12., PANEL);
        let mut speaker = PathBuilder::new();
        speaker.move_to(36., 81.);
        for (x, y) in [(44., 81.), (55., 71.), (55., 105.), (44., 95.), (36., 95.)] {
            speaker.line_to(x, y);
        }
        speaker.close();
        fill(
            &mut self.image,
            &speaker.finish().unwrap(),
            &solid(signal),
            T,
        );
        let mut arcs = PathBuilder::new();
        if audible {
            for i in 0..=u32::from(volume - 1) / 34 {
                let r = 7. + 5. * i as f32;
                arcs.move_to(62. + 5. * i as f32, 88. - r);
                arcs.quad_to(
                    62. + r * 1.1 + 5. * i as f32,
                    88.,
                    62. + 5. * i as f32,
                    88. + r,
                );
            }
        } else {
            arcs.move_to(65., 82.);
            arcs.line_to(77., 94.);
            arcs.move_to(65., 94.);
            arcs.line_to(77., 82.);
        }
        line(
            &mut self.image,
            &arcs.finish().unwrap(),
            &solid(signal),
            2.6,
            T,
        );
        self.left("Громкость Neon", 115., 62., 15., PALE);
        self.label(&format!("{volume} %"), 363., 62., 18., signal);
        let ratio = volume as f32 / 100.;
        for i in 0..46 {
            let u = i as f32 / 45.;
            let h = 8. + 22. * (u * 14.).sin().abs() * (0.25 + 0.75 * (u * 5.).cos().abs());
            let lit = enabled && ratio > 0. && u <= ratio;
            let rect = round(116. + 6. * i as f32, 99. - h * 0.5, 4., h, 2.);
            if lit {
                fill(
                    &mut self.image,
                    &rect,
                    &gradient(116., 99., 270., 0., &[ICE, LILAC, PINK]),
                    T,
                );
            } else {
                fill(&mut self.image, &rect, &solid([102, 84, 133, 170]), T);
            }
        }
        self.tile([116., 122., 274., 4.], 2., PANEL);
        if volume > 0 {
            if enabled {
                self.band([116., 122., 274. * ratio, 4.], 2.);
            } else {
                self.tile([116., 122., 274. * ratio, 4.], 2., DIM);
            }
        }
        circle(
            &mut self.image,
            116. + 274. * ratio,
            124.,
            5.,
            if enabled { WHITE } else { DIM },
            T,
        );
    }
    fn shortcuts(&mut self, cfg: &Settings) {
        for (i, (title, on)) in [
            ("Буфер обмена", cfg.clipboard_history),
            ("Ярлыки", cfg.shortcuts),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 20. + 191. * i as f32;
            self.left(title, x, 23., 15., WHITE);
            self.tile(
                [x + 141., 15., 34., 17.],
                8.,
                if on { LILAC } else { PANEL },
            );
            circle(
                &mut self.image,
                x + if on { 166. } else { 150. },
                23.5,
                6.,
                if on { INSET } else { DIM },
                T,
            );
            self.tile([x, 45., 181., 87.], 12., INSET);
            if on {
                self.outline([x, 45., 181., 87.], 12.);
            }
        }
        for (i, word) in ["Neon Tokyo", "#BA85FF"].into_iter().enumerate() {
            let y = 69. + 39. * i as f32;
            self.tile([30., y - 15., 161., 30.], 7., PANEL);
            self.left(
                if i == 0 { "T" } else { "#" },
                42.,
                y,
                14.,
                if cfg.clipboard_history { ICE } else { DIM },
            );
            self.left(word, 66., y, 13., PALE);
        }
        for (i, word) in ["Игры", "Работа"].into_iter().enumerate() {
            self.folder(237. + 90. * i as f32, 60., cfg.shortcuts);
            self.label(word, 256. + 90. * i as f32, 108., 13., PALE);
        }
    }
}

pub(super) fn paint(f: &Fonts, cfg: &Settings, kind: usize) -> Pixmap {
    animate(f, cfg, kind, 0.)
}
pub(super) fn animate(f: &Fonts, cfg: &Settings, kind: usize, phase: f32) -> Pixmap {
    let mut c = Canvas {
        image: Pixmap::new(412, 150).unwrap(),
        fonts: f,
    };
    let shape = round(2., 2., 408., 146., 17.);
    fill(
        &mut c.image,
        &shape,
        &gradient(5., 2., 397., 138., &[[40, 22, 57, 236], [16, 11, 30, 242]]),
        T,
    );
    line(&mut c.image, &shape, &edge(412., 150.), 1.3, T);
    match kind {
        0 => c.spectrum(cfg, phase),
        1 => c.cursors(cfg),
        2 => c.swatches(cfg),
        3 => c.explorer(cfg),
        4 => c.shelf(cfg),
        5 => c.hud(cfg),
        6 => c.indicators(cfg),
        8 => c.desktop(cfg),
        9 => c.sounds(cfg),
        10 => c.motion(cfg, phase),
        11 => c.magnets(cfg),
        12 => c.zones(cfg),
        13 => c.music_art(cfg, phase),
        14 => c.bands(cfg, phase),
        15 => c.composition(cfg),
        16 => c.island(cfg, phase),
        17 => c.location(cfg, phase),
        18 => c.bindings(cfg),
        19 => c.icons(cfg),
        20 => c.servers(cfg),
        _ => c.shortcuts(cfg),
    }
    c.image
}

impl Canvas<'_> {
    fn motion(&mut self, cfg: &Settings, phase: f32) {
        let speed = cfg.motion_speed as f32 / 100.;
        self.status(
            ["Плавная кривая", "Равномерно", "Резкое начало"][cfg.motion_curve as usize],
            if cfg.animations {
                "Переходы"
            } else {
                "Пауза"
            },
            cfg.animations,
        );
        let curve = |t: f32| match cfg.motion_curve {
            1 => t,
            2 => 1. - (1. - t).powi(3),
            _ => t * t * (3. - 2. * t),
        };
        let time = if phase > 0. && cfg.animations {
            (phase * speed * 0.68).fract()
        } else {
            0.42
        };
        let mut path = PathBuilder::new();
        for i in 0..=50 {
            let t = i as f32 / 50.;
            let x = 25. + t * 157.;
            let y = 123. - curve(t) * 69.;
            if i == 0 {
                path.move_to(x, y)
            } else {
                path.line_to(x, y)
            }
        }
        self.tile([23., 53., 2., 72.], 1., PANEL);
        self.tile([23., 124., 160., 2.], 1., PANEL);
        line(
            &mut self.image,
            &path.finish().unwrap(),
            &gradient(25., 55., 157., 69., &[ICE, LILAC, PINK]),
            2.6,
            T,
        );
        circle(
            &mut self.image,
            25. + time * 157.,
            123. - curve(time) * 69.,
            4.,
            WHITE,
            T,
        );
        self.tile([209., 48., 182., 82.], 11., INSET);
        let x = 228. + curve(time) * 143.;
        if cfg.ambient_edges {
            self.outline([210., 49., 180., 80.], 11.)
        }
        if cfg.halo > 0 {
            for r in (1..=8).rev() {
                circle(
                    &mut self.image,
                    x,
                    82.,
                    r as f32 * 3.4,
                    [177, 117, 255, cfg.halo / 4],
                    T,
                );
            }
        }
        circle(&mut self.image, x, 82., 7., LILAC, T);
        self.label(
            &format!("{} %   ·   свет {} %", cfg.motion_speed, cfg.halo),
            300.,
            112.,
            13.,
            PALE,
        );
    }
    fn magnets(&mut self, cfg: &Settings) {
        self.status("Интервал в колонке", &format!("{} px", cfg.slot_gap), true);
        self.tile([20., 46., 190., 87.], 9., INSET);
        if cfg.wallpaper_preview {
            for i in 0..14 {
                let h = 10. + ((i * 37) % 57) as f32;
                self.tile(
                    [24. + 13. * i as f32, 130. - h, 11., h],
                    2.,
                    [88, 52, 115, 146],
                );
            }
        }
        let gap = cfg.slot_gap as f32 * 0.65;
        for i in 0..2 {
            let dx = if cfg.magnetic { 0. } else { i as f32 * 19. };
            let x = 54. + dx;
            let y = 56. + (i as f32) * (31. + gap) - gap * 0.5;
            self.tile([x, y, 104., 28.], 6., PANEL);
            self.outline([x, y, 104., 28.], 6.);
            if i == 0 {
                self.label("21 : 47", x + 52., y + 14., 16., WHITE)
            } else {
                self.band([x + 11., y + 7., 62., 4.], 2.);
                self.band([x + 11., y + 16., 82., 4.], 2.);
            }
        }
        self.left(
            if cfg.magnetic {
                "Магнит включён"
            } else {
                "Свободно"
            },
            230.,
            62.,
            15.,
            LILAC,
        );
        self.tile(
            [226., 79., 164., 49.],
            7.,
            if cfg.neon_menus {
                PANEL
            } else {
                [46, 46, 46, 255]
            },
        );
        if cfg.neon_menus {
            self.outline([226., 79., 164., 49.], 7.)
        }
        self.left("Закрепить", 239., 93., 12., WHITE);
        self.left("Масштаб", 239., 114., 12., WHITE);
        self.label("›", 375., 114., 18., LILAC);
    }
    fn zones(&mut self, cfg: &Settings) {
        self.status(
            "Привязка окон",
            if cfg.window_zones == 0 {
                "Выключена"
            } else {
                "Shift + мышь"
            },
            cfg.window_zones > 0,
        );
        let (cols, rows) = [(1, 1), (2, 1), (3, 1), (2, 2)][cfg.window_zones as usize];
        for i in 0..cols * rows {
            let w = 192. / cols as f32;
            let h = 88. / rows as f32;
            let rect = [
                20. + w * (i % cols) as f32,
                45. + h * (i / cols) as f32,
                w - 4.,
                h - 4.,
            ];
            self.tile(rect, 6., PANEL);
            if i == 0 && cfg.window_zones > 0 {
                self.outline(rect, 6.)
            }
            self.label(
                &(i + 1).to_string(),
                rect[0] + (w - 4.) / 2.,
                rect[1] + (h - 4.) / 2.,
                14.,
                PALE,
            );
        }
        self.tile([222., 45., 170., 39.], 9., PANEL);
        self.left("Текст", 234., 64., 14., WHITE);
        self.tile([274., 55., 1.5, 19.], 0., ICE);
        if cfg.caret_osd {
            self.band([282., 52., 45., 24.], 6.);
            self.label("РУС", 304., 64., 12., INSET);
        }
        self.tile([222., 91., 170., 38.], 9., PANEL);
        circle(
            &mut self.image,
            238.,
            110.,
            4.,
            if cfg.usb_osd { ICE } else { DIM },
            T,
        );
        self.left(
            if cfg.usb_osd {
                "USB подключён"
            } else {
                "USB · без подсказки"
            },
            250.,
            110.,
            13.,
            if cfg.usb_osd { WHITE } else { DIM },
        );
    }
    fn music_art(&mut self, cfg: &Settings, phase: f32) {
        self.status(
            ["Обложка", "Винил", "Кольцо спектра", "Волна"][cfg.music_art as usize],
            if cfg.music_stage {
                "Во весь экран"
            } else {
                "Карточка"
            },
            true,
        );
        if cfg.music_stage {
            self.tile([16., 40., 380., 99.], 11., PANEL);
        }
        let x = 75.;
        let y = 89.;
        match cfg.music_art {
            1 => {
                circle(&mut self.image, x, y, 44., INSET, T);
                for r in [42., 37., 32., 27.] {
                    self.outline([x - r, y - r, 2. * r, 2. * r], r);
                }
                circle(&mut self.image, x, y, 17., LILAC, T);
                circle(
                    &mut self.image,
                    x + phase.cos() * 10.,
                    y + phase.sin() * 10.,
                    3.,
                    PINK,
                    T,
                );
                circle(&mut self.image, x, y, 3., INSET, T);
            }
            2 => {
                for i in 0..66 {
                    let a = i as f32 * std::f32::consts::TAU / 66.;
                    let r = 35. + (a * 7. + phase * 3.).sin() * 4. + (a * 3. - phase).sin() * 4.;
                    circle(
                        &mut self.image,
                        x + r * a.cos(),
                        y + r * a.sin(),
                        1.7,
                        if i < 33 { PINK } else { ICE },
                        T,
                    );
                }
                circle(&mut self.image, x, y, 21., PANEL, T);
                self.label("N", x, y, 21., WHITE);
            }
            3 => {
                for i in 0..21 {
                    let h = 8. + (phase * 3. + i as f32 * 0.45).sin().abs() * 54.;
                    self.band([x - 42. + i as f32 * 4., y - h / 2., 3., h], 1.5);
                }
            }
            _ => {
                self.band([32., 46., 86., 86.], 12.);
                circle(&mut self.image, x, y, 26., PANEL, T);
                self.label("N", x, y, 24., WHITE);
            }
        }
        self.left("Night Drive", 146., 63., 19., WHITE);
        self.left("Neon Tokyo", 146., 87., 14., SUB);
        self.tile([146., 110., 237., 5.], 2.5, PANEL);
        self.band([146., 110., 107. + (phase * 6.) % 120., 5.], 2.5);
    }
    fn bands(&mut self, cfg: &Settings, phase: f32) {
        self.status(
            "Усиление спектра",
            if cfg.spectrum_auto {
                "Авто"
            } else {
                "Вручную"
            },
            cfg.spectrum_auto,
        );
        for (i, name) in ["Низкие", "Средние", "Высокие"].iter().enumerate() {
            let gain = cfg.eq_gain[i] as f32 / 100.;
            let x = 23. + i as f32 * 124.;
            self.tile([x, 105., 112., 2.], 1., PANEL);
            for j in 0..16 {
                let n = (i * 16 + j) as f32;
                let h =
                    (17. + 9. * (n * 0.42 - phase * 3.).sin() + 6. * (n * 0.83 + phase * 2.).cos())
                        * gain;
                if h > 0. {
                    self.tile(
                        [x + j as f32 * 7., 103. - h, 5., h],
                        2.,
                        [ICE, LILAC, PINK][i],
                    );
                }
            }
            self.label(
                &format!("{} {}%", name, cfg.eq_gain[i]),
                x + 56.,
                124.,
                13.,
                WHITE,
            );
        }
    }
    fn composition(&mut self, cfg: &Settings) {
        self.status("Композиция", "Только оформление", true);
        self.tile([19., 45., 186., 86.], 9., INSET);
        let visible = super::layout_editor::visible_count(cfg);
        for i in 0..visible {
            let x = 162. - (i / 4) as f32 * 34.;
            let y = 53. + (i % 4) as f32 * 15.;
            self.tile([x, y, 31., 13.], 3., PANEL);
            self.band([x + 4., y + 5., 19., 3.], 1.);
        }
        self.band([74., 118., 76., 5.], 2.);
        self.left(&format!("Карточки · {visible}"), 222., 61., 15., WHITE);
        self.left(&format!("Масштаб · {} %", cfg.scale), 222., 87., 14., PALE);
        self.left("Палитра и эффекты", 222., 113., 14., LILAC);
    }
}
impl Canvas<'_> {
    fn island(&mut self, cfg: &Settings, phase: f32) {
        self.status(
            "Музыка",
            if cfg.island {
                "Капсула сверху"
            } else {
                "Капсула скрыта"
            },
            cfg.island,
        );
        let x = if cfg.island { 66. } else { 114. };
        let y = if cfg.island { 46. } else { 63. };
        let w = 412. - 2. * x;
        self.tile([x, y, w, 48.], 23., INSET);
        self.outline([x, y, w, 48.], 23.);
        self.band([x + 9., y + 8., 32., 32.], 12.);
        self.left("Night Drive", x + 53., y + 23., 15., WHITE);
        if cfg.island {
            for j in 0..11 {
                let h = 7. + (j as f32 * 0.75 + phase * 4.).sin().abs() * 14.;
                self.band([x + w - 76. + j as f32 * 5., y + 24. - h * 0.5, 3., h], 1.5);
            }
        }
        if cfg.song_trail {
            self.band([x + 30., y + 52., w - 60., 2.], 1.);
        }
        if cfg.player_hover {
            for dir in [-1., 1.] {
                self.tile([204.5 + dir * 3., y + 61., 3., 12.], 1., LILAC);
                let x = 206. + dir * 28.;
                let mut arrow = PathBuilder::new();
                arrow.move_to(x + dir * 5., y + 67.);
                arrow.line_to(x - dir * 4., y + 61.);
                arrow.line_to(x - dir * 4., y + 73.);
                arrow.close();
                fill(&mut self.image, &arrow.finish().unwrap(), &solid(LILAC), T);
                self.tile([x + dir * 6. - 1., y + 61., 2., 12.], 1., LILAC);
            }
        }
    }
    fn location(&mut self, cfg: &Settings, phase: f32) {
        self.status("Эквалайзер", &format!("Ширина {} %", cfg.eq_span), true);
        self.tile([20., 41., 372., 93.], 8., INSET);
        self.tile([119., 124., 174., 7.], 3., PANEL);
        let y = match cfg.eq_position {
            1 => 127.,
            2 => 67.,
            3 => 67. + cfg.eq_y as f32 * 0.58,
            _ => 121.,
        };
        let width = cfg.eq_span as f32 * 3.54;
        let n = (width / 5.) as usize;
        for i in 0..n {
            let x = 206. - width / 2. + 5. * i as f32;
            let height = 6.
                + 12. * (phase * 3. + i as f32 * 0.22).sin().abs()
                + 5. * (phase * 2. - i as f32 * 0.64).sin();
            if cfg.eq_dashboard {
                for j in 0..(height / 4.) as i32 + 1 {
                    self.tile(
                        [x, y - (j * 4) as f32 - 2., 3., 2.],
                        0.5,
                        [ICE, LILAC, PINK][(j / 2).min(2) as usize],
                    );
                }
            } else {
                self.band([x, y - height, 3., height], 1.5);
            }
        }
    }
    fn bindings(&mut self, cfg: &Settings) {
        self.status("Автокомпозиции", "По событию", true);
        for (i, (title, on)) in [
            ("Обои", cfg.auto_wall),
            ("Музыка", cfg.auto_artist),
            ("Игра", cfg.auto_game),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 20. + i as f32 * 126.;
            self.tile([x, 47., 119., 82.], 11., PANEL);
            if on {
                self.outline([x, 47., 119., 82.], 11.);
                self.band([x + 31., 59., 57., 5.], 2.5);
            }
            self.label(title, x + 59., 82., 15., WHITE);
            self.label(
                if on { "Авто" } else { "Вручную" },
                x + 59.,
                109.,
                13.,
                if on { ICE } else { DIM },
            );
        }
    }
    fn icons(&mut self, cfg: &Settings) {
        self.status(
            "Чистый стол",
            if cfg.clear_desktop {
                "Ctrl + Alt + F9"
            } else {
                "Выключен"
            },
            cfg.clear_desktop,
        );
        self.folder(32., 63., true);
        if cfg.icon_zoom {
            self.outline([23., 52., 57., 50.], 9.);
        }
        self.label("Проекты", 51., 119., 13., WHITE);
        if cfg.folder_peek {
            self.tile([94., 44., 296., 86.], 10., PANEL);
            self.outline([94., 44., 296., 86.], 10.);
            for (n, title) in ["Фото", "Музыка", "Игры"].iter().enumerate() {
                let x = 122. + n as f32 * 93.;
                self.folder(x, 58., true);
                self.label(title, x + 19., 108., 13., PALE);
            }
        } else {
            self.label("Просмотр папок выключен", 235., 85., 14., SUB);
        }
    }
    fn servers(&mut self, cfg: &Settings) {
        self.status(
            "Игры",
            if cfg.audio_games {
                "Звук · Игры"
            } else {
                "Звук · вручную"
            },
            cfg.audio_games,
        );
        for (i, title) in ["Squad", "Project Zomboid"].into_iter().enumerate() {
            let y = 44. + i as f32 * 47.;
            self.tile([19., y, 374., 40.], 9., PANEL);
            self.left(title, 32., y + 19., 15., WHITE);
            let set = !cfg.game_servers[i].is_empty();
            self.label(
                if set {
                    "Адрес задан"
                } else {
                    "Нет адреса"
                },
                319.,
                y + 19.,
                13.,
                if set { ICE } else { DIM },
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local Windows fonts"]
    fn live_previews_reflect_options() {
        let fonts = Fonts::load().unwrap();
        let mut s = Settings::new(crate::config::Rect::new(0, 0, 2560, 1440));
        for kind in 10..=20 {
            let before = animate(&fonts, &s, kind, 0.28);
            match kind {
                10 => {
                    s.motion_curve = 2;
                    s.ambient_edges = true;
                }
                11 => {
                    s.slot_gap = 15;
                    s.magnetic = true;
                }
                12 => {
                    s.window_zones = 3;
                    s.caret_osd = true;
                    s.usb_osd = true;
                }
                13 => {
                    s.music_art = 2;
                    s.music_stage = true;
                }
                14 => {
                    s.spectrum_auto = true;
                    s.eq_gain = [60, 140, 165];
                }
                15 => {
                    s.extra = [true; 15];
                    s.retire_cards();
                }
                16 => {
                    s.island = true;
                    s.player_hover = true;
                }
                17 => {
                    s.eq_dashboard = true;
                    s.eq_position = 3;
                    s.eq_y = 50;
                }
                18 => s.auto_game = true,
                19 => {
                    s.icon_zoom = true;
                    s.folder_peek = true;
                }
                _ => s.audio_games = true,
            }
            let after = animate(&fonts, &s, kind, 0.28);
            assert!(after.data() != before.data(), "kind {kind}");
            if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
                after
                    .save_png(
                        std::path::PathBuf::from(dir).join(format!("center-{}.png", kind + 40)),
                    )
                    .unwrap();
            }
        }
    }
    #[test]
    #[ignore = "requires local Windows fonts"]
    fn preview_effects() {
        let f = Fonts::load().unwrap();
        let mut c = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
        c.neon_cursors = true;
        c.system_cursors = true;
        c.game_hud = true;
        c.shortcuts = true;
        c.clipboard_history = true;
        c.explorer_style = true;
        c.desktop_glow = true;
        c.desktop_toggle = true;
        c.desktop_icons = true;
        c.sound_fx = true;
        c.sound_volume = 75;
        let mut grid = Pixmap::new(824, 1050).unwrap();
        for i in 0..14 {
            let kind = if i < 10 {
                i
            } else {
                c.spectrum_style = (i - 9) as u8;
                0
            };
            let img = paint(&f, &c, kind);
            assert_eq!((img.width(), img.height()), (412, 150));
            assert_eq!(img.pixel(0, 0).unwrap().alpha(), 0);
            grid.draw_pixmap(
                (i % 2) as i32 * 412,
                (i / 2) as i32 * 150,
                img.as_ref(),
                &PixmapPaint::default(),
                T,
                None,
            );
        }
        for (kind, setting) in [(8, 0), (8, 1), (8, 2), (9, 3), (9, 4)] {
            let before = paint(&f, &c, kind);
            let mut off = c.clone();
            match setting {
                0 => off.desktop_glow = false,
                1 => off.desktop_icons = false,
                2 => off.desktop_toggle = false,
                3 => off.sound_fx = false,
                _ => off.sound_volume = 0,
            }
            assert!(before.data() != paint(&f, &off, kind).data());
        }
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            grid.save_png(std::path::PathBuf::from(dir).join("effects.png"))
                .unwrap();
        }
    }
}
