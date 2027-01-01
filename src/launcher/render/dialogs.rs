use super::*;
impl Launcher {
    pub(super) fn power_menu(
        &self,
        b: &mut Pixmap,
        fonts: &Fonts,
        hit: &mut HitTest<'_>,
        body: &tiny_skia::Path,
    ) {
        if let Some(active) = self.power {
            hit(Hit::Dismiss, [0, 0, W, H]);
            fill(b, body, &solid([9, 5, 21, 130]), T);
            let pop = round(410., 316., 264., 298., 18.);
            fill(
                b,
                &pop,
                &gradient(
                    420.,
                    451.,
                    254.,
                    163.,
                    &[[55, 34, 78, 255], [23, 14, 39, 255]],
                ),
                T,
            );
            line(b, &pop, &edge(W as f32, H as f32), 1.3, T);
            if let Some(left) = timer_minutes() {
                label(
                    b,
                    fonts,
                    &format!("Выключение через {left} мин"),
                    (432, 342, 229),
                    14.,
                    PALE,
                );
                let r = [428, 361, 226, 40];
                let hot = hit(Hit::Delay(0), r);
                tile(b, r, hot, true);
                text(
                    b,
                    &fonts.semibold,
                    "Отменить таймер",
                    (541., 381.),
                    14.,
                    0.,
                    PINK,
                )
            } else {
                label(b, fonts, "Таймер выключения", (432, 342, 229), 15., PALE);
                for (i, m) in [15, 30, 60].into_iter().enumerate() {
                    let x = 428 + i as i32 * 77;
                    let r = [x, 361, 72, 40];
                    let hot = hit(Hit::Delay(m), r);
                    tile(b, r, hot, false);
                    text(
                        b,
                        &fonts.semibold,
                        &format!("{m} мин"),
                        ((x + 36) as f32, 381.),
                        13.,
                        0.,
                        if hot { WHITE } else { LILAC },
                    );
                }
            }
            label(b, fonts, "Питание", (434, 432, 192), 17., WHITE);
            fill(b, &round(432., 450., 210., 1., 0.5), &edge(210., 1.), T);
            for (i, name) in ["Заблокировать", "Перезагрузить", "Завершить работу"]
                .iter()
                .enumerate()
            {
                let y = 461 + i as i32 * 48;
                let r = [430, y, 234, 44];
                let over = hit(Hit::PowerAction(i), r);
                if over || i == active {
                    tile(b, r, over, i == active)
                }
                let cy = (y + 22) as f32;
                match i {
                    0 => {
                        line(b, &round(453., cy - 9., 10., 14., 5.), &solid(ICE), 1.8, T);
                        fill(b, &round(450., cy - 2., 16., 11., 3.), &solid(ICE), T);
                    }
                    1 => {
                        line(
                            b,
                            &PathBuilder::from_circle(458., cy, 8.).unwrap(),
                            &solid(LILAC),
                            1.8,
                            T,
                        );
                        stroke(
                            b,
                            &[(460., cy - 5.), (466., cy - 4.), (466., cy - 10.)],
                            LILAC,
                        )
                    }
                    _ => power_icon(b, 458., cy, PINK),
                }
                label(
                    b,
                    fonts,
                    name,
                    (483, y + 22, 173),
                    15.,
                    if over { WHITE } else { PALE },
                );
            }
        }
        if let Some(action) = self.confirm {
            hit(Hit::Dismiss, [0, 0, W, H]);
            fill(b, body, &solid([8, 5, 18, 184]), T);
            let plate = round(100., 214., 504., 260., 24.);
            fill(
                b,
                &plate,
                &gradient(
                    100.,
                    214.,
                    504.,
                    260.,
                    &[[53, 32, 77, 255], [21, 13, 35, 255]],
                ),
                T,
            );
            line(b, &plate, &edge(504., 260.), 1.6, T);
            let delayed = format!("Выключить через {} мин?", self.delay);
            let (title, details, verb) = match action {
                30 if self.delay > 0 => (
                    delayed.as_str(),
                    "Отменить можно в «Пуске» → «Питание».",
                    "Запустить таймер",
                ),
                28 => (
                    "Заблокировать компьютер?",
                    "Приложения останутся открыты.",
                    "Заблокировать",
                ),
                29 => (
                    "Перезагрузить компьютер?",
                    "Сохраните изменения в открытых документах.",
                    "Перезагрузить",
                ),
                _ => (
                    "Завершить работу?",
                    "Сохраните изменения в открытых документах.",
                    "Выключить",
                ),
            };
            circle(b, 352., 257., 25., [193, 115, 242, 40], T);
            power_icon(b, 352., 257., if action == 28 { ICE } else { PINK });
            text(b, &fonts.semibold, title, (352., 310.), 22., 0., WHITE);
            text(b, &fonts.semibold, details, (352., 344.), 15., 0., PALE);
            for (x, yes, s) in [(128, false, "Отмена"), (358, true, verb)] {
                let r = [x, 382, 218, 58];
                let over = hit(Hit::ConfirmPower(yes), r);
                let path = round(x as f32, 382., 218., 58., 15.);
                let mut color = if yes { PINK } else { LILAC };
                color[3] = if over { 96 } else { 34 };
                fill(b, &path, &solid(color), T);
                if self.approve == yes || over {
                    line(b, &path, &solid(if yes { PINK } else { ICE }), 1.4, T);
                }
                text(
                    b,
                    &fonts.semibold,
                    s,
                    ((x + 109) as f32, 411.),
                    16.,
                    0.,
                    WHITE,
                );
            }
        }
    }
    pub(super) fn folder_dialogs(
        &self,
        b: &mut Pixmap,
        fonts: &Fonts,
        hit: &mut HitTest<'_>,
        body: &tiny_skia::Path,
    ) {
        if self.favorites {
            hit(Hit::Dismiss, [0, 0, W, H]);
            fill(b, body, &solid([9, 5, 21, 153]), T);
            let top = 502 - self.dirs.len() as i32 * 49;
            let panel = round(30., top as f32, 475., (610 - top) as f32, 18.);
            fill(
                b,
                &panel,
                &gradient(
                    30.,
                    top as f32,
                    475.,
                    380.,
                    &[[49, 29, 69, 255], [21, 13, 35, 255]],
                ),
                T,
            );
            line(b, &panel, &edge(475., 380.), 1.3, T);
            label(
                b,
                fonts,
                if self.failed {
                    "Папка недоступна"
                } else {
                    "Избранные папки"
                },
                (54, top + 29, 355),
                17.,
                WHITE,
            );
            for (i, p) in self.dirs.iter().enumerate() {
                let y = top + 54 + i as i32 * 49;
                let r = [45, y, 389, 44];
                let over = hit(Hit::Favorite(i), r);
                tile(b, r, over, i == self.favorite_index);
                let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                label(b, fonts, &name, (59, y + 13, 360), 14., WHITE);
                label(b, fonts, &p.to_string_lossy(), (59, y + 32, 360), 12., PALE);
                let over = hit(Hit::RemoveFavorite(i), [439, y, 48, 44]);
                text(
                    b,
                    &fonts.semibold,
                    "×",
                    (463., (y + 22) as f32),
                    21.,
                    0.,
                    if over { PINK } else { LILAC },
                );
            }
            let r = [45, 557, 443, 40];
            let hot = self.dirs.len() < MAX_FAVORITES && hit(Hit::AddFolder, r);
            tile(b, r, hot, self.favorite_index == self.dirs.len());
            label(
                b,
                fonts,
                if self.dirs.len() < MAX_FAVORITES {
                    "+   Добавить папку"
                } else {
                    "8 из 8 папок  ·  × убирает из избранного"
                },
                (59, 577, 400),
                14.,
                ICE,
            );
        }
        if let Some((_, name)) = &self.creating {
            hit(Hit::FolderDialog(false), [0, 0, W, H]);
            fill(b, body, &solid([9, 5, 21, 170]), T);
            let plate = round(96., 220., 512., 240., 21.);
            fill(
                b,
                &plate,
                &gradient(
                    96.,
                    220.,
                    512.,
                    240.,
                    &[[49, 29, 69, 255], [21, 13, 35, 255]],
                ),
                T,
            );
            line(b, &plate, &edge(512., 240.), 1.4, T);
            label(b, fonts, "Новая папка Neon", (124, 256, 445), 20., WHITE);
            label(
                b,
                fonts,
                if self.failed {
                    "Проверьте имя и лимит в 20 папок"
                } else {
                    "Появится в «Папках» вместе с выбранным приложением."
                },
                (124, 289, 465),
                14.,
                if self.failed { PINK } else { PALE },
            );
            tile(b, [124, 313, 456, 45], false, true);
            hit(Hit::Search, [110, 223, 490, 153]);
            label(
                b,
                fonts,
                if name.is_empty() {
                    "Введите название…"
                } else {
                    name
                },
                (142, 336, 426),
                16.,
                if name.is_empty() { MUTED } else { WHITE },
            );
            for (x, yes, s) in [(124, false, "Отмена"), (358, true, "Создать")] {
                let r = [x, 384, 222, 48];
                let over = hit(Hit::FolderDialog(yes), r);
                tile(b, r, over, yes);
                text(
                    b,
                    &fonts.semibold,
                    s,
                    ((x + 111) as f32, 408.),
                    15.,
                    0.,
                    WHITE,
                )
            }
        }
    }
}
