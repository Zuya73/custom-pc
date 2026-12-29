use super::*;
impl Launcher {
    pub(super) fn pinned(
        &mut self,
        b: &mut Pixmap,
        fonts: &Fonts,
        hit: &mut HitTest<'_>,
        apps: &[App],
    ) -> i32 {
        let top = if self.query.is_empty() && !apps.is_empty() {
            label(b, fonts, "Закрепления", (32, 96, 142), 15., WHITE);
            label(b, fonts, "ПКМ: группа на панель", (32, 115, 145), 11., PALE);

            let members: Vec<_> = apps
                .iter()
                .enumerate()
                .filter(|(_, a)| self.group == 0 || dock_apps::groups::group(a) == self.group)
                .collect();
            let cols = self.columns;
            self.pins = self.pins.min(members.len().saturating_sub(1) / cols);
            let pages = members.len().div_ceil(cols);
            for (i, name) in dock_apps::groups::NAMES.iter().enumerate() {
                let x = 30 + i as i32 * 130;
                let r = [x, 215, 124, 32];
                let over = hit(Hit::Group(i), r);
                let active = self.group == i;
                let path = round(x as f32, 215., 124., 32., 12.);
                fill(
                    b,
                    &path,
                    &solid([
                        169,
                        123,
                        238,
                        if over {
                            95
                        } else if active {
                            58
                        } else {
                            22
                        },
                    ]),
                    T,
                );
                if self.dragging || active {
                    line(
                        b,
                        &path,
                        &solid(if over && self.dragging {
                            PINK
                        } else if active {
                            LILAC
                        } else {
                            [170, 135, 222, 115]
                        }),
                        1.,
                        T,
                    );
                }
                if self.dock_group == i {
                    fill(
                        b,
                        &round(x as f32 + 46., 243., 32., 2., 1.),
                        &gradient(x as f32 + 46., 243., 32., 0., &[LILAC, PINK]),
                        T,
                    );
                }
                let caption = if self.dragging && i == 0 {
                    "Без группы"
                } else {
                    name
                };
                text(
                    b,
                    &fonts.semibold,
                    caption,
                    ((x + 62) as f32, 231.),
                    14.,
                    0.,
                    if active || over { WHITE } else { PALE },
                );
            }
            if members.is_empty() {
                text(
                    b,
                    &fonts.semibold,
                    "Перетащите значок из «Все» на вкладку этой группы",
                    (352., 171.),
                    15.,
                    0.,
                    PALE,
                );
            }
            if pages > 1 {
                pager(b, fonts, 106, self.pins, pages, |d, r| hit(Hit::Pins(d), r))
            }
            for (slot, (j, a)) in members
                .into_iter()
                .skip(self.pins * cols)
                .take(cols)
                .enumerate()
            {
                let x0 = 30 + (slot * 648 / cols) as i32;
                let w = (648 / cols) as i32 - 4;
                let x = x0 + w / 2 - 52;
                let hot = hit(Hit::Pin(j), [x0, 128, w, 81]);
                tile(b, [x0, 128, w, 81], hot, false);
                let styled = a
                    .icon
                    .as_ref()
                    .and_then(|i| crate::dock_draw::styled(i, self.icon_style));
                let pin = styled.as_ref().or(a.icon.as_ref());
                let zoom = self.magnification[slot];
                if let Some(img) = pin.filter(|_| zoom.abs() > 0.001) {
                    let size = 32. + zoom * 7.;
                    let transform = Transform::from_scale(
                        size / img.width() as f32,
                        size / img.height() as f32,
                    )
                    .post_translate((x + 52) as f32 - size / 2., 157. - size / 2. - zoom * 2.);
                    b.draw_pixmap(
                        0,
                        0,
                        img.as_ref(),
                        &PixmapPaint {
                            quality: tiny_skia::FilterQuality::Bicubic,
                            ..Default::default()
                        },
                        transform,
                        None,
                    );
                } else {
                    icon(b, fonts, pin, &a.name, x + 52, 157);
                }
                let name = short(fonts, &a.name, (w - 8) as f32, 13.);
                text(
                    b,
                    &fonts.semibold,
                    &name,
                    ((x + 52) as f32, 190.),
                    13.,
                    0.,
                    if hot { WHITE } else { PALE },
                );
            }
            292
        } else if self.query.is_empty() {
            157
        } else {
            124
        };
        if self.query.is_empty() {
            let rect = [184, 87, 166, 36];
            let hot = hit(Hit::Folders, rect);
            tile(b, rect, hot, !matches!(self.view, View::All));
            let caption = match self.view {
                View::All => "Папки",
                View::Folders => "Все приложения",
                View::Folder(_) => "‹  К папкам",
            };
            text(
                b,
                &fonts.semibold,
                caption,
                (267., 105.),
                14.,
                0.,
                if hot { WHITE } else { LILAC },
            );
            let rect = [361, 87, 159, 36];
            let hot = hit(Hit::Center, rect);
            tile(b, rect, hot, false);
            text(
                b,
                &fonts.semibold,
                "Настройки Neon",
                (440., 105.),
                14.,
                0.,
                if hot { WHITE } else { LILAC },
            );
        }
        top
    }
}
