//! The hit regions belong to Browser. Painting uses the same logical coordinates.
use super::*;
use tiny_skia::{FilterQuality, Paint, Pattern, SpreadMode};

fn caption(
    b: &mut Pixmap,
    f: &Fonts,
    s: &str,
    (x, y, limit): (i32, i32, i32),
    size: f32,
    ink: Ink,
) {
    let width = |ch| crate::draw::advance(&f.semibold, ch, size);
    let ellipsis = width('…');
    let mut total = 0.;
    let mut end = 0;
    for (i, ch) in s.char_indices() {
        total += width(ch);
        if total > limit as f32 {
            label(b, f, &format!("{}…", s[..end].trim_end()), x, y, size, ink);
            return;
        }
        if total + ellipsis <= limit as f32 {
            end = i + ch.len_utf8();
        }
    }
    label(b, f, s, x, y, size, ink);
}

const HERO: [i32; 4] = [227, 84, 513, 248];

fn picture_base(b: &mut Pixmap, area: [i32; 4]) {
    let [x, y, w, h] = area.map(|v| v as f32);
    let t = Transform::identity();
    let path = round(x, y, w, h, if w > 200. { 16. } else { 11. });
    fill(
        b,
        &path,
        &gradient(
            x,
            y,
            w,
            h,
            &[[59, 42, 102, 255], [43, 24, 71, 255], [92, 31, 86, 255]],
        ),
        t,
    );
}

fn picture(b: &mut Pixmap, preview: Option<&Pixmap>, area: [i32; 4], selected: bool, hover: bool) {
    let [x, y, w, h] = area.map(|v| v as f32);
    let t = Transform::identity();
    let path = round(x, y, w, h, if w > 200. { 16. } else { 11. });
    if let Some(img) = preview {
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let k = (w / iw).max(h / ih);
        let pos = Transform::from_scale(k, k)
            .post_translate(x + (w - iw * k) * 0.5, y + (h - ih * k) * 0.5);
        let paint = Paint {
            shader: Pattern::new(
                img.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bilinear,
                1.,
                pos,
            ),
            ..Default::default()
        };
        fill(b, &path, &paint, t);
    } else {
        // A missing thumbnail has its own symbol, never another project's artwork.
        let (cx, cy) = (x + w / 2., y + h * 0.36);
        let k = if w > 200. { 1.8 } else { 1. };
        let icon = round(cx - 16. * k, cy - 11. * k, 32. * k, 22. * k, 4. * k);
        line(b, &icon, &solid([202, 176, 253, 165]), 1.4 * k, t);
        circle(b, cx + 8. * k, cy - 5. * k, 2.4 * k, PINK, t);
        let mut peaks = tiny_skia::PathBuilder::new();
        peaks.move_to(cx - 12. * k, cy + 6. * k);
        peaks.line_to(cx - 4. * k, cy - 3. * k);
        peaks.line_to(cx + 3. * k, cy + 4. * k);
        peaks.line_to(cx + 7. * k, cy + 1. * k);
        peaks.line_to(cx + 12. * k, cy + 6. * k);
        line(
            b,
            &peaks.finish().unwrap(),
            &gradient(cx - 12. * k, cy, 24. * k, 0., &[ICE, LILAC, PINK]),
            1.5 * k,
            t,
        );
    }
    let shadow = if w > 200. { 85. } else { 48. };
    fill(
        b,
        &path,
        &gradient(
            x,
            y + h - shadow,
            0.,
            shadow,
            &[[8, 5, 15, 0], [8, 5, 15, 155], [8, 5, 15, 246]],
        ),
        t,
    );
    if selected {
        line(b, &path, &gradient(x, y, w, 0., &[ICE, LILAC, PINK]), 2., t);
    } else {
        line(
            b,
            &path,
            &solid(if hover { LILAC } else { [179, 142, 255, 86] }),
            1.2,
            t,
        );
    }
    if hover {
        fill(b, &path, &solid([208, 195, 255, 27]), t);
    }
}

fn format_value(n: f64, step: f64) -> String {
    if step >= 1. && n.fract() == 0. {
        return format!("{n:.0}");
    }
    format!("{n:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

fn property(
    b: &mut Pixmap,
    f: &Fonts,
    i: usize,
    name: &str,
    value: &Value,
    hot: bool,
    changed: bool,
) {
    let [x, y, w, h] = rect(Target::Prop(i));
    let t = Transform::identity();
    tile(
        b,
        x,
        y,
        w,
        h,
        if hot {
            [67, 46, 99, 235]
        } else {
            [49, 35, 72, 187]
        },
    );
    if changed || hot {
        tile(b, x, y + 9, 3, 26, if changed { PINK } else { LILAC });
    }
    let left = x + 16;
    let right = x + w - 16;
    let tone = if hot { WHITE } else { PALE };
    match *value {
        Value::Number {
            current,
            min,
            max,
            step,
        } => {
            let value = format_value(current, step);
            let width = value
                .chars()
                .map(|ch| crate::draw::advance(&f.semibold, ch, 14.))
                .sum::<f32>()
                .ceil() as i32;
            caption(
                b,
                f,
                name,
                (left, y + 14, right - left - width - 12),
                14.,
                tone,
            );
            label(
                b,
                f,
                &value,
                right - width,
                y + 14,
                14.,
                if changed { PINK } else { ICE },
            );
            let track = (right - left) as f32;
            let k = if max > min {
                ((current - min) / (max - min)).clamp(0., 1.) as f32
            } else {
                0.
            };
            let cy = (y + 32) as f32;
            let cx = left as f32;
            fill(
                b,
                &round(cx, cy - 2., track, 4., 2.),
                &solid([109, 87, 136, 172]),
                t,
            );
            if k * track > 0.5 {
                fill(
                    b,
                    &round(cx, cy - 2., k * track, 4., 2.),
                    &gradient(cx, cy, track, 0., &[ICE, LILAC, PINK]),
                    t,
                );
            }
            if hot {
                circle(b, cx + k * track, cy, 10., [179, 142, 255, 64], t);
            }
            circle(b, cx + k * track, cy, if hot { 6. } else { 5. }, WHITE, t);
        }
        Value::Switch(on) => {
            caption(b, f, name, (left, y + h / 2, w - 100), 14., tone);
            let pill = round((right - 44) as f32, (y + h / 2 - 11) as f32, 44., 22., 11.);
            let paint = if on {
                gradient((right - 44) as f32, y as f32, 44., 0., &[LILAC, PINK])
            } else {
                solid([89, 73, 112, 246])
            };
            fill(b, &pill, &paint, t);
            circle(
                b,
                (right - if on { 11 } else { 33 }) as f32,
                (y + h / 2) as f32,
                8.,
                if on { WHITE } else { PALE },
                t,
            );
        }
        Value::Color([r, g, blue]) => {
            caption(b, f, name, (left, y + h / 2, w - 156), 14., tone);
            label(
                b,
                f,
                &format!("#{r:02X}{g:02X}{blue:02X}"),
                right - 113,
                y + h / 2,
                13.,
                PALE,
            );
            let swatch = round((right - 36) as f32, (y + h / 2 - 12) as f32, 36., 24., 7.);
            // Preserve the actual property color even when a Neon theme is active.
            let mut paint = Paint::default();
            paint.set_color_rgba8(r, g, blue, 255);
            fill(b, &swatch, &paint, t);
            line(b, &swatch, &solid([255, 255, 255, 97]), 1., t);
        }
    }
}

impl Browser {
    fn button(&self, b: &mut Pixmap, f: &Fonts, t: Target, s: &str, available: bool) {
        let [x, y, w, h] = rect(t);
        let active = available && self.pending.is_none();
        let hot = active && self.hover == Some(t);
        let path = round(x as f32, y as f32, w as f32, h as f32, 11.);
        let primary = active && matches!(t, Target::Apply);
        let bg = if primary {
            gradient(
                x as f32,
                y as f32,
                w as f32,
                0.,
                &[[95, 65, 161, 255], [152, 56, 131, 255]],
            )
        } else if hot {
            solid([82, 55, 121, 255])
        } else if active {
            solid([59, 41, 85, 230])
        } else {
            solid([43, 31, 60, 205])
        };
        fill(b, &path, &bg, Transform::identity());
        if hot || primary {
            line(
                b,
                &path,
                &gradient(x as f32, y as f32, w as f32, 0., &[LILAC, PINK]),
                if hot { 1.7 } else { 1. },
                Transform::identity(),
            );
        }
        let size = if w < 50 { 22. } else { 14. };
        text(
            b,
            &f.semibold,
            s,
            ((x + w / 2) as f32, (y + h / 2) as f32),
            size,
            0.,
            if !active {
                [140, 124, 165, 255]
            } else if hot || primary {
                WHITE
            } else {
                PALE
            },
        );
    }
    fn pager(&self, b: &mut Pixmap, f: &Fonts, make: fn(i32) -> Target, index: usize, n: usize) {
        if n <= 1 {
            return;
        }
        let [x, y, _, h] = rect(make(-1));
        text(
            b,
            &f.semibold,
            &format!("{} / {}", index + 1, n.max(1)),
            ((x - 42) as f32, (y + h / 2) as f32),
            13.,
            0.,
            MUTED,
        );
        self.button(b, f, make(-1), "‹", n > 1);
        self.button(b, f, make(1), "›", n > 1);
    }
    pub(in crate::settings_ui) fn draw_backdrop(&self, b: &mut Pixmap, f: &Fonts) {
        picture_base(b, HERO);
        for (i, project) in self
            .projects
            .iter()
            .enumerate()
            .skip(self.grid * COUNT)
            .take(COUNT)
        {
            let t = Target::Scene(i);
            let r = rect(t);
            picture_base(b, r);
            let scene = &project.scene;
            picture(
                b,
                scene.preview.as_ref(),
                r,
                i == self.selected,
                self.hover == Some(t),
            );
            if scene.active {
                circle(
                    b,
                    (r[0] + 13) as f32,
                    (r[1] + 13) as f32,
                    7.,
                    [13, 10, 23, 223],
                    Transform::identity(),
                );
                circle(
                    b,
                    (r[0] + 13) as f32,
                    (r[1] + 13) as f32,
                    3.8,
                    ICE,
                    Transform::identity(),
                );
            }
            caption(
                b,
                f,
                &scene.title,
                (r[0] + 9, r[1] + 77, r[2] - 18),
                12.,
                WHITE,
            );
        }
    }

    pub(in crate::settings_ui) fn draw(&self, b: &mut Pixmap, f: &Fonts, close: bool) {
        label(b, f, "Живые обои", 229, 32, 22., WHITE);
        tile(b, 484, 16, 108, 31, [68, 44, 96, 230]);
        label(b, f, "Скрыть окно", 498, 31, 13., PALE);
        label(
            b,
            f,
            "Выберите фотографию и настройте анимацию в предпросмотре",
            230,
            61,
            14.,
            MUTED,
        );
        if close {
            tile(b, 1139, 16, 36, 36, [161, 52, 111, 225]);
        }
        text(b, &f.semibold, "×", (1157., 32.), 23., 0., PALE);
        tile(b, 753, 84, 1, 490, [170, 130, 220, 53]);
        label(b, f, "Эффекты Neon", 768, 32, 19., WHITE);
        let project = self.projects.get(self.selected);
        let busy = self.pending.is_some();
        let changed = self.changed();
        let hint = if project.is_some_and(|p| p.edited()) {
            "Есть несохранённые изменения"
        } else if changed {
            "Предпросмотр · нажмите «Применить»"
        } else {
            "Настройки для выбранного фото"
        };
        label(b, f, hint, 768, 61, 14., if changed { PINK } else { MUTED });
        picture(
            b,
            self.frame
                .as_ref()
                .or_else(|| project.and_then(|p| p.scene.preview.as_ref())),
            HERO,
            false,
            false,
        );
        if let Some(p) = project {
            let scene = &p.scene;
            if scene.active {
                tile(b, 242, 99, 150, 29, [12, 9, 23, 222]);
                circle(b, 257., 113., 3.8, ICE, Transform::identity());
                label(b, f, "На рабочем столе", 269, 113, 13., WHITE);
            }
            caption(b, f, &scene.title, (246, 302, 474), 21., WHITE);
            label(b, f, "Библиотека", 228, 358, 16., WHITE);
            self.pager(
                b,
                f,
                Target::Grid,
                self.grid,
                self.projects.len().div_ceil(COUNT),
            );
            label(b, f, "Свойства", 768, 100, 16., WHITE);
            self.pager(
                b,
                f,
                Target::Page,
                self.page,
                scene.controls.len().div_ceil(ROWS),
            );
            for (i, (c, v)) in scene
                .controls
                .iter()
                .zip(&p.draft)
                .enumerate()
                .skip(self.page * ROWS)
                .take(ROWS)
            {
                property(
                    b,
                    f,
                    i,
                    &c.label,
                    v,
                    self.hover == Some(Target::Prop(i)) || self.focus == Some(i),
                    v != &c.value,
                );
            }
            if scene.controls.is_empty() {
                label(
                    b,
                    f,
                    "У этой сцены нет доступных свойств",
                    769,
                    159,
                    14.,
                    MUTED,
                );
            }
        } else {
            let title = if busy {
                "Загружаем библиотеку…"
            } else {
                "Добавьте первую фотографию"
            };
            text(b, &f.semibold, title, (483., 234.), 20., 0., WHITE);
            if !busy {
                text(
                    b,
                    &f.semibold,
                    "Выберите JPG, PNG или WebP на компьютере",
                    (483., 266.),
                    14.,
                    0.,
                    PALE,
                );
            }
            label(b, f, "Свойства", 768, 100, 16., WHITE);
            label(
                b,
                f,
                "Здесь появятся настройки выбранных обоев",
                768,
                143,
                14.,
                MUTED,
            );
        }
        self.button(
            b,
            f,
            Target::Pause,
            if wallpaper::paused() {
                "Продолжить"
            } else {
                "Пауза"
            },
            wallpaper::running(),
        );
        self.button(
            b,
            f,
            Target::Disable,
            "Выключить обои",
            wallpaper::running(),
        );
        self.button(b, f, Target::Reload, "Обновить", true);
        self.button(b, f, Target::Add, "+ Добавить фото", true);
        self.button(b, f, Target::Undo, "Отменить", changed);
        self.button(b, f, Target::Apply, "Применить", changed);
        caption(
            b,
            f,
            &self.status,
            (228, 559, 511),
            13.,
            if busy { ICE } else { PALE },
        );
    }
}
