use super::*;
impl Launcher {
    pub(super) fn result_list(
        &self,
        b: &mut Pixmap,
        fonts: &Fonts,
        hit: &mut HitTest<'_>,
        top: i32,
    ) {
        let commands = self.commands();
        let n = self.per_page();
        let page = self.selected / n;
        let pages = self.results.len().div_ceil(n);
        let corrected;
        let heading = if commands {
            "Быстрые команды"
        } else if self.failed {
            "Не удалось открыть приложение"
        } else if self.query.is_empty() {
            match &self.view {
                View::All => "Приложения",
                View::Folders => "Папки приложений",
                View::Folder(s) => s.as_str(),
            }
        } else {
            if self.answer.is_some() {
                "Быстрый ответ"
            } else if let Some(other) = self
                .results
                .get(self.selected)
                .and_then(|i| self.entries.get(*i))
                .and_then(|e| {
                    let literal = self.query.trim().to_lowercase();
                    if rank(&e.folded, &literal).is_none() {
                        lookup::alternate(&literal)
                    } else {
                        None
                    }
                })
            {
                corrected = format!("Другая раскладка   ·   {other}");
                corrected.as_str()
            } else {
                "Результаты поиска"
            }
        };
        label(
            b,
            fonts,
            heading,
            (32, top - 25, 480),
            16.,
            if self.failed { PINK } else { WHITE },
        );
        if pages > 1 {
            pager(b, fonts, top - 25, page, pages, |d, r| hit(Hit::Page(d), r))
        }
        if let Some(a) = &self.answer {
            let r = [30, 131, 644, 116];
            let hot = hit(Hit::Answer, r);
            tile(b, r, hot, true);
            if let Some(value) = &a.value {
                label(
                    b,
                    fonts,
                    &format!("{value}  {}", a.suffix),
                    (54, 169, 449),
                    26.,
                    WHITE,
                );
                label(
                    b,
                    fonts,
                    "Копировать  ↵",
                    (516, 169, 145),
                    15.,
                    if hot { PINK } else { LILAC },
                );
            }
            label(b, fonts, &a.info, (54, 210, 595), 15., ICE);
        } else if self.results.is_empty() {
            text(
                b,
                &fonts.semibold,
                if self.loading {
                    "Загрузка приложений…"
                } else {
                    "Ничего не найдено"
                },
                (352., (top + 110) as f32),
                17.,
                0.,
                MUTED,
            );
        }
        for (k, &idx) in self.results.iter().enumerate().skip(page * n).take(n) {
            let j = k % n;
            let x = 30 + (j % 2) as i32 * 326;
            let y = top + (j / 2) as i32 * 53;

            let rect = [x, y, 318, 48];
            let hot = hit(Hit::Item(k), rect);
            let selected = k == self.selected;
            if commands {
                let (command, note) = commands::item(idx);
                tile(b, rect, hot, selected);
                label(
                    b,
                    fonts,
                    command,
                    (x + 16, y + 15, 290),
                    15.,
                    if hot || selected { WHITE } else { LILAC },
                );
                label(b, fonts, note, (x + 16, y + 34, 290), 12., PALE);
                continue;
            }
            if self.query.is_empty() && matches!(self.view, View::Folders) {
                let (name, count) = &self.folders[idx];
                tile(b, rect, hot, selected);
                let (fx, fy) = (x as f32 + 13., y as f32 + 13.);
                fill(b, &round(fx, fy, 14., 10., 3.), &solid(LILAC), T);
                fill(
                    b,
                    &round(fx, fy + 4., 30., 19., 4.),
                    &gradient(fx, fy, 30., 19., &[ICE, LILAC, PINK]),
                    T,
                );
                label(
                    b,
                    fonts,
                    name,
                    (x + 56, y + 24, 203),
                    15.,
                    if hot || selected { WHITE } else { PALE },
                );
                text(
                    b,
                    &fonts.semibold,
                    &count.to_string(),
                    ((x + 287) as f32, (y + 24) as f32),
                    14.,
                    0.,
                    ICE,
                );
                continue;
            }
            let item = &self.entries[idx];
            let recent = self.query.is_empty() && self.recent.contains(&item.path);
            if hot || selected || recent {
                tile(b, rect, hot, selected)
            }
            if recent {
                let cx = (x + 237) as f32;
                let cy = (y + 24) as f32;
                line(
                    b,
                    &PathBuilder::from_circle(cx, cy, 6.).unwrap(),
                    &solid(ICE),
                    1.3,
                    T,
                );
                stroke(b, &[(cx, cy - 3.), (cx, cy), (cx + 2., cy + 1.)], ICE);
                label(b, fonts, "Недавно", (x + 248, y + 24, 65), 12., ICE);
            }
            icon(
                b,
                fonts,
                self.icons
                    .get(&item.path)
                    .and_then(|p| crate::dock_draw::styled(p, self.icon_style))
                    .as_ref()
                    .or_else(|| self.icons.get(&item.path)),
                &item.name,
                x + 28,
                y + 24,
            );
            label(
                b,
                fonts,
                &item.name,
                (x + 56, y + 24, if recent { 165 } else { 250 }),
                15.,
                if hot || selected { WHITE } else { PALE },
            );
        }
    }
}
