//! Frame composition in logical coordinates, including previews and modal layers.
use super::*;

pub(super) fn label(b: &mut Pixmap, f: &Fonts, s: &str, x: i32, y: i32, size: f32, ink: Ink) {
    let width = s
        .chars()
        .map(|c| f.semibold.metrics(c, size).advance_width)
        .sum::<f32>();
    text(
        b,
        &f.semibold,
        s,
        (x as f32 + width * 0.5, y as f32),
        size,
        0.,
        ink,
    )
}
pub(super) fn tile(b: &mut Pixmap, x: i32, y: i32, w: i32, h: i32, color: Ink) {
    fill(
        b,
        &round(x as f32, y as f32, w as f32, h as f32, 11.),
        &solid(color),
        Transform::identity(),
    )
}

// Keep the falloff local. Alpha is preserved at the outer rounded corners.
fn halo(p: &mut Pixmap, x: i32, y: i32, level: u8) {
    let r = 108;
    let w = p.width() as i32;
    let h = p.height() as i32;
    let data = p.data_mut();
    let color = crate::palette::map(LILAC);
    for j in (y - r).max(0)..(y + r).min(h) {
        for i in (x - r).max(0)..(x + r).min(w) {
            let d = (i - x).pow(2) + (j - y).pow(2);
            if d >= r * r {
                continue;
            }
            let weight = 1. - d as f32 / (r * r) as f32;
            let light = (weight.powi(3) * level as f32 * 0.52) as u16;
            let k = ((j * w + i) * 4) as usize;
            for c in 0..3 {
                data[k + c] = data[k + c]
                    .saturating_add((u16::from(color[c]) * light / 255) as u8)
                    .min(data[k + 3]);
            }
        }
    }
}

fn grid_preview(b: &mut Pixmap, f: &Fonts, cfg: &Settings) {
    let t = Transform::identity();
    tile(b, 225, 314, 505, 144, [28, 20, 45, 250]);
    let pitch = 5 + cfg.grid_step / 2;
    for x in (237..719).step_by(pitch as usize) {
        for y in (325..449).step_by(pitch as usize) {
            circle(
                b,
                x as f32,
                y as f32,
                1.,
                if cfg.grid {
                    [176, 156, 244, 125]
                } else {
                    [176, 156, 244, 40]
                },
                t,
            );
        }
    }
    let y = if cfg.grid { 325 + pitch } else { 341 };
    let x = if cfg.grid { 237 + pitch } else { 256 };
    let tile_w = if cfg.grid { (142 / pitch) * pitch } else { 131 };
    let tile_h = if cfg.grid { (68 / pitch) * pitch } else { 61 };
    let panel = round(x as f32, y as f32, tile_w as f32, tile_h as f32, 12.);
    fill(
        b,
        &panel,
        &gradient(
            x as f32,
            y as f32,
            tile_w as f32,
            tile_h as f32,
            &[[40, 22, 57, 236], [16, 11, 30, 242]],
        ),
        t,
    );
    line(b, &panel, &edge(W as f32, H as f32), 1.4, t);
    text(
        b,
        &f.semibold,
        "12:48",
        ((x + tile_w / 2) as f32, (y + tile_h / 2) as f32),
        24.,
        2.,
        WHITE,
    );
    if cfg.snap {
        let guide = tiny_skia::Rect::from_xywh((x + tile_w + 5) as f32, 322., 1., 127.).unwrap();
        b.fill_rect(guide, &solid(PINK), t, None);
    }
    tile(b, 429, 344, 282, 84, [28, 20, 45, 230]);
    label(
        b,
        f,
        if cfg.grid {
            "Сетка включена"
        } else {
            "Свободное перемещение"
        },
        442,
        365,
        15.,
        WHITE,
    );
    label(
        b,
        f,
        if cfg.snap {
            "Привязка в пределах 8 px"
        } else {
            "Привязка выключена"
        },
        442,
        390,
        13.,
        PALE,
    );
    label(
        b,
        f,
        "Закреплённые карточки не сдвигаются",
        442,
        412,
        12.,
        MUTED,
    );
}

// One immutable background per open settings window. The halo, modal layers,
// inspector, active controls and live image always go onto a fresh copy.
#[derive(Default)]
pub(super) struct Backdrop(std::cell::RefCell<Option<(BackdropKey, Pixmap)>>);

#[derive(PartialEq)]
struct BackdropKey {
    font: usize,
    nav: usize,
    tab: usize,
    hover: Option<usize>,
    radius: f32,
    accent: u8,
    colors: [Ink; 6],
    gradient: Vec<[u8; 3]>,
    thumbnails: Option<(u64, usize, usize, Option<usize>)>,
}

impl View {
    fn backdrop(&self, cfg: &Settings, f: &Fonts) -> Pixmap {
        let key = BackdropKey {
            font: f.semibold.file_hash(),
            nav: self.nav,
            tab: self.tab,
            hover: match self.hover {
                Some(Hit::Tab(i)) if i != self.tab => Some(i),
                _ => None,
            },
            radius: crate::palette::radius(17.),
            accent: cfg.accent,
            colors: [ICE, LILAC, PINK, PALE, MUTED, [38, 23, 56, 255]].map(crate::palette::map),
            gradient: crate::palette::detail().2,
            thumbnails: (self.tab == wallpapers::TAB).then(|| self.wallpapers.thumbnail_key()),
        };
        let mut slot = self.backdrop.0.borrow_mut();
        if let Some((old, b)) = &*slot {
            if old == &key {
                return b.clone();
            }
        }
        let mut b = Pixmap::new(W as u32, H as u32).unwrap();
        let base = round(2., 2., (W - 4) as f32, (H - 4) as f32, 21.);
        fill(
            &mut b,
            &base,
            &gradient(
                0.,
                0.,
                690.,
                530.,
                &[[38, 23, 56, 255], [22, 15, 36, 255], [15, 11, 26, 255]],
            ),
            Transform::identity(),
        );
        line(
            &mut b,
            &base,
            &edge(W as f32, H as f32),
            1.5,
            Transform::identity(),
        );
        self.draw_sidebar(&mut b, f);
        if self.tab == wallpapers::TAB {
            self.wallpapers.draw_backdrop(&mut b, f);
        }
        *slot = Some((key, b.clone()));
        b
    }

    pub(super) fn draw(&self, cfg: &Settings, f: &Fonts, list: &[Row]) -> Pixmap {
        let mut b = self.backdrop(cfg, f);
        if self.tab == wallpapers::TAB {
            self.wallpapers
                .draw(&mut b, f, self.hover == Some(Hit::Close));
        } else {
            self.draw_header(&mut b, f);
            self.draw_rows(&mut b, f, cfg, list);
            self.draw_inspector(&mut b, f, cfg, list);
            self.draw_page(&mut b, f, cfg);
            self.draw_footer(&mut b, f, cfg);
        }
        if let Some((x, y)) = self.halo.filter(|_| !self.search.open && cfg.halo > 0) {
            halo(&mut b, x, y, cfg.halo);
        }
        if let Some(city) = &self.session.city {
            city.paint(&mut b, f);
        }
        if let Some(server) = &self.session.server {
            server.paint(&mut b, f);
        }
        if self.search.open {
            self.paint_search(&mut b, f, cfg);
        }
        b
    }
    fn draw_sidebar(&self, b: &mut Pixmap, f: &Fonts) {
        let brand = gradient(24., 30., 27., 15., &[ICE, LILAC, PINK]);
        for (i, h) in [12, 22, 17, 28, 11].into_iter().enumerate() {
            fill(
                b,
                &round(25. + i as f32 * 6., 39. - h as f32 / 2., 4., h as f32, 2.),
                &brand,
                Transform::identity(),
            );
        }
        label(b, f, "Neon Tokyo", 64, 38, 19., WHITE);
        tile(b, 16, 53, 134, 25, [55, 39, 81, 224]);
        label(b, f, "Поиск    Ctrl+F", 29, 65, 13., PALE);
        tile(b, 155, 53, 38, 25, [65, 45, 91, 225]);
        tools::star(b, 174, 65, true);
        for (position, &i) in ORDER
            .iter()
            .skip(self.nav * PER_PAGE)
            .take(PER_PAGE)
            .enumerate()
        {
            let name = model::tab_name(i);
            let y = 78 + NAV * position as i32;
            let on = i == self.tab;
            if on || self.hover == Some(Hit::Tab(i)) {
                tile(
                    b,
                    16,
                    y,
                    177,
                    NAV - 1,
                    if on {
                        [75, 48, 105, 230]
                    } else {
                        [57, 38, 82, 220]
                    },
                );
            }
            circle(
                b,
                34.,
                (y + 14) as f32,
                if on { 4. } else { 2.5 },
                if on { PINK } else { MUTED },
                Transform::identity(),
            );
            label(b, f, name, 49, y + 14, 15., if on { WHITE } else { PALE })
        }
        for (n, (x, name)) in [
            (16, "Стиль"),
            (106, "Виджеты"),
            (16, "Панель"),
            (106, "Система"),
        ]
        .into_iter()
        .enumerate()
        {
            tile(
                b,
                x,
                505 + 41 * (n as i32 / 2),
                87,
                36,
                if n == self.nav {
                    [88, 58, 120, 255]
                } else {
                    [55, 39, 81, 224]
                },
            );
            text(
                b,
                &f.semibold,
                name,
                ((x + 43) as f32, (522 + 41 * (n as i32 / 2)) as f32),
                14.,
                0.,
                if n == self.nav { WHITE } else { MUTED },
            );
        }
        tile(b, 206, 25, 1, H - 50, [170, 130, 220, 53]);
    }
    fn draw_header(&self, b: &mut Pixmap, f: &Fonts) {
        label(b, f, model::tab_name(self.tab), 229, 32, 22., WHITE);
        let hint = model::hint(self.tab);
        let width = hint
            .chars()
            .map(|ch| f.semibold.metrics(ch, 14.).advance_width)
            .sum::<f32>();
        label(b, f, hint, 230, 62, 14. * (495. / width.max(495.)), MUTED);
        tile(b, 484, 16, 108, 31, [68, 44, 96, 230]);
        label(b, f, "Примерить", 502, 31, 13., PALE);
        tile(b, 667, 16, 63, 31, [55, 39, 81, 224]);
        label(
            b,
            f,
            "Ctrl+Y",
            678,
            31,
            13.,
            if !self.session.can_redo() { MUTED } else { ICE },
        );
        tile(b, 599, 16, 63, 31, [55, 39, 81, 224]);
        label(
            b,
            f,
            "Ctrl+Z",
            614,
            31,
            13.,
            if !self.session.can_undo() { MUTED } else { ICE },
        );
        if self.hover == Some(Hit::Close) {
            tile(b, W - 51, 16, 36, 36, [161, 52, 111, 225]);
        }
        text(b, &f.semibold, "×", ((W - 33) as f32, 32.), 23., 0., PALE);
    }
    fn draw_rows(&self, b: &mut Pixmap, f: &Fonts, cfg: &Settings, list: &[Row]) {
        for (i, (name, action, control)) in list.iter().enumerate() {
            let y = 90 + 53 * i as i32;
            let hot = matches!(self.hover,Some(Hit::Row(n,_)|Hit::Inspect(n)|Hit::Star(n)) if n==i)
                || self.focus == Some(i);
            let chosen = self.selected == i && !matches!(self.tab, 7..=9 | 15 | 16);
            let confirm = self.session.confirm == Some(*action);
            let tone = if confirm {
                PINK
            } else if hot {
                WHITE
            } else {
                PALE
            };
            tile(
                b,
                225,
                y,
                505,
                48,
                if hot || chosen {
                    [65, 45, 91, 225]
                } else {
                    [52, 36, 73, 170]
                },
            );
            if chosen {
                tile(b, 225, y + 11, 3, 26, PINK);
            }
            let range = tools::range(*action, cfg, self.session.card);
            let name_w = name
                .chars()
                .map(|ch| f.semibold.metrics(ch, 15.).advance_width)
                .sum::<f32>();
            label(
                b,
                f,
                name,
                240,
                if range.is_some() { y + 15 } else { y + 24 },
                15. * (268. / name_w.max(268.)),
                if chosen { WHITE } else { tone },
            );
            if let Some(bounds) = range {
                tools::track(b, 243, y + 34, 252, bounds);
            }
            if self.hover == Some(Hit::Star(i)) {
                tile(b, 514, y + 10, 28, 28, [116, 72, 148, 220]);
            }
            tools::star_row(b, cfg, *action, y, hot || chosen);
            match action {
                Action::Accent => {
                    for (i, ink) in [ICE, LILAC, PINK].into_iter().enumerate() {
                        circle(
                            b,
                            395. + 19. * i as f32,
                            (y + 24) as f32,
                            8.,
                            ink,
                            Transform::identity(),
                        );
                    }
                    text(
                        b,
                        &f.semibold,
                        &format!("{} / {}", cfg.accent as usize + 1, THEMES.len()),
                        (486., (y + 24) as f32),
                        13.,
                        0.,
                        MUTED,
                    );
                }
                Action::Color => {
                    let [r, g, blue] = cfg.custom_color;
                    let p = tiny_skia::PathBuilder::from_circle(433., (y + 24) as f32, 9.).unwrap();
                    let mut paint = tiny_skia::Paint::default();
                    paint.set_color_rgba8(r, g, blue, 255);
                    fill(b, &p, &paint, Transform::identity());
                    label(
                        b,
                        f,
                        &format!("#{r:02X}{g:02X}{blue:02X}"),
                        451,
                        y + 24,
                        14.,
                        WHITE,
                    );
                }
                Action::Limit(i) => {
                    let val = self.diag.temperatures[*i];
                    let display = val.map_or_else(|| "Нет данных".into(), |v| format!("{v} °C"));
                    label(
                        b,
                        f,
                        &display,
                        422,
                        y + 15,
                        14.,
                        if val.is_some_and(|v| v >= cfg.temp_limits[*i]) {
                            PINK
                        } else {
                            ICE
                        },
                    );
                }
                _ => {}
            }
            match control {
                Control::Toggle(on) => {
                    tile(
                        b,
                        671,
                        y + 13,
                        43,
                        22,
                        if *on { LILAC } else { [97, 81, 121, 255] },
                    );
                    circle(
                        b,
                        if *on { 703. } else { 682. },
                        (y + 24) as f32,
                        8.,
                        if *on { [33, 18, 53, 255] } else { WHITE },
                        Transform::identity(),
                    );
                }
                Control::Step(value) => {
                    let value = if *action == Action::EditorCard {
                        self.session.editor.name(cfg)
                    } else {
                        value.as_str()
                    };
                    for (x, dir, symbol) in [(551, -1, "−"), (684, 1, "+")] {
                        tile(
                            b,
                            x,
                            y + 9,
                            30,
                            30,
                            if self.hover == Some(Hit::Row(i, dir)) {
                                [126, 79, 157, 255]
                            } else {
                                [33, 21, 49, 255]
                            },
                        );
                        text(
                            b,
                            &f.semibold,
                            symbol,
                            ((x + 15) as f32, (y + 23) as f32),
                            18.,
                            0.,
                            tone,
                        );
                    }
                    let width: f32 = value
                        .chars()
                        .map(|c| f.semibold.metrics(c, 14.).advance_width)
                        .sum();
                    text(
                        b,
                        &f.semibold,
                        value,
                        (632., (y + 24) as f32),
                        14. * (92. / width.max(92.)),
                        0.,
                        WHITE,
                    );
                }
                Control::Button(name) => {
                    let city;
                    let name = if *action == Action::City {
                        city = city_dialog::caption(f, &cfg.weather_city);
                        city.as_str()
                    } else {
                        *name
                    };
                    let install = *action == Action::Invoke(Command::InstallUpdate);
                    let disabled = (install && !self.update.can_install)
                        || (*action == Action::Invoke(Command::CheckUpdates) && self.update.busy);
                    tile(
                        b,
                        551,
                        y + 8,
                        163,
                        32,
                        if install && !disabled {
                            [109, 53, 152, 255]
                        } else {
                            [33, 22, 50, 245]
                        },
                    );
                    text(
                        b,
                        &f.semibold,
                        if confirm {
                            "Подтвердить"
                        } else {
                            name
                        },
                        (632., (y + 24) as f32),
                        14.,
                        0.,
                        if disabled {
                            MUTED
                        } else if install {
                            WHITE
                        } else if confirm {
                            PINK
                        } else {
                            ICE
                        },
                    );
                }
            }
        }
    }
    fn draw_page(&self, b: &mut Pixmap, f: &Fonts, cfg: &Settings) {
        studio::paint(self, b, f, cfg);
        if self.tab == 20 {
            let colors = [
                cfg.theme_colors[0],
                cfg.theme_colors[1],
                cfg.theme_colors[2],
                cfg.theme_surface,
                cfg.theme_text,
            ];
            for (i, color) in colors.iter().enumerate() {
                let x = 236. + (i as f32) * 98.;
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(color[0], color[1], color[2], 255);
                let swatch = round(x, 466., 84., 31., 6.);
                fill(b, &swatch, &paint, Transform::identity());
                if i == cfg.theme_target as usize {
                    line(b, &swatch, &solid(WHITE), 2., Transform::identity());
                }
                text(
                    b,
                    &f.semibold,
                    ["Акцент 1", "Акцент 2", "Акцент 3", "Фон", "Текст"][i],
                    (x + 42., 514.),
                    13.,
                    0.,
                    PALE,
                );
            }
        }
        if self.tab == 15 {
            self.session.editor.draw(b, f, cfg);
        }
        if self.tab == 5 {
            grid_preview(b, f, cfg);
        }
        if self.tab == 12 {
            layout_editor::scenario(b, f, cfg);
        }
        if matches!(self.tab, 2 | 10 | 13 | 19) {
            label(
                b,
                f,
                "Нажмите на название, чтобы настроить карточку.",
                230,
                499,
                14.,
                MUTED,
            );
        }
        let info = match self.tab {
            11 => Some((
                "Wallpaper Engine",
                "Для палитры «Обои» Neon берёт цвета видимого рабочего стола.",
                "Живой режим обновляет их каждые 5 секунд, обычный — каждые 30.",
            )),
            0 => Some((
                "Быстрые режимы",
                "Экономия отключает переходы и оставляет спектр для медиа.",
                "Сбалансированный режим включает переходы и весь звук.",
            )),
            1 if cfg.panel_mode == PanelMode::Stock => Some((
                "Режимы панели",
                "Neon включает своё меню, док и правый блок.",
                "Классика добавляет цветные рамки к панели Windows.",
            )),
            8 => Some((
                if self.update.message.is_empty() {
                    "Neon Tokyo · GitHub Releases"
                } else {
                    self.update.message.as_str()
                },
                if cfg.release_notifications {
                    "Автопроверка при запуске и раз в 6 часов. Установка по кнопке."
                } else {
                    "Автопроверка выключена. Используйте кнопку «Проверить»."
                },
                if self.update.can_install {
                    "После установки обновления Neon перезапустится."
                } else {
                    "Здесь появляются стабильные версии программы и компонентов."
                },
            )),
            7 => Some((
                "Три независимых профиля",
                "Переключение номера выбирает место для записи.",
                "Чтобы использовать сохранённые настройки, нажмите «Применить».",
            )),
            9 => Some((
                "Что сохраняется",
                "Возврат к Windows сохраняет виджеты и их положение.",
                "Сброс не удаляет ваши профили и не меняет обои.",
            )),
            _ => None,
        };
        if self.tab == 6 {
            for (i, (name, state)) in [
                ("Аудиовыход", self.diag.audio),
                ("Погода", self.diag.weather),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 225 + i as i32 * 255;
                tile(b, x, 319, 250, 73, [46, 34, 65, 136]);
                label(b, f, name, x + 13, 339, 14., PALE);
                label(
                    b,
                    f,
                    if state {
                        "Есть данные"
                    } else {
                        "Нет данных"
                    },
                    x + 13,
                    370,
                    14.,
                    if state { ICE } else { MUTED },
                );
            }
            use crate::metrics::CpuTemperatureSource::*;
            let hint = match self.diag.cpu_source {
                Some(HwInfo) => "CPU · HWiNFO · температура процессора",
                Some(CoreTemp) => "CPU · Core Temp · самое горячее ядро",
                Some(RyzenMaster) => "CPU · AMD Ryzen Master SDK",
                None => "CPU · запустите Core Temp или включите Shared Memory в HWiNFO.",
            };
            label(b, f, hint, 230, 419, 13., MUTED);
            label(b, f, &self.usage.caption, 230, 444, 13., MUTED);
        }
        if self.tab == 30 {
            tile(b, 225, 323, 505, 125, [46, 34, 65, 136]);
            label(b, f, "Что сохраняется в файле JSON", 240, 346, 15., LILAC);
            label(
                b,
                f,
                "Тема включает цвета, форму и оформление эквалайзера.",
                240,
                374,
                14.,
                WHITE,
            );
            label(
                b,
                f,
                "Композиция добавляет карточки, панель и эффекты.",
                240,
                397,
                14.,
                WHITE,
            );
            label(
                b,
                f,
                "Приложения и пути остаются на этом ПК. Отмена — Ctrl+Z.",
                240,
                423,
                13.,
                MUTED,
            );
        }
        if let Some((head, a, bottom)) = info {
            if self.tab == 0 {
                label(b, f, a, 230, 486, 13., MUTED);
                label(b, f, bottom, 230, 511, 13., MUTED);
            } else {
                tile(b, 225, 360, 505, 98, [46, 34, 65, 136]);
                label(b, f, head, 240, 381, 15., LILAC);
                label(b, f, a, 240, 410, 13., PALE);
                label(b, f, bottom, 240, 432, 13., PALE);
            }
        }
    }
    fn draw_footer(&self, b: &mut Pixmap, f: &Fonts, cfg: &Settings) {
        tile(b, 226, 540, 502, 1, [178, 132, 211, 65]);
        label(
            b,
            f,
            match self.tab {
                _ if self.session.confirm.is_some() => self.session.message,
                _ if self.warning.is_some() => self.warning.unwrap_or_default(),
                14 => "Текст из истории Windows читается при открытии",
                4 if cfg.accent == 22 && self.session.dialog.is_none() => {
                    "06 Сакура   ·   10 Лёд   ·   17 Закат   ·   21 Obsidian"
                }
                31 if self.session.confirm.is_none() => "Журнал очищается при выходе из Neon",
                _ => self.session.message,
            },
            231,
            566,
            13.,
            if self.session.confirm.is_some() || self.warning.is_some() {
                PINK
            } else {
                MUTED
            },
        );
        label(b, f, "Esc   Закрыть", 638, 566, 13., PALE);
    }
}
