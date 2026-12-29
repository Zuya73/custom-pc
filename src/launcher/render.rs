mod dialogs;
mod pins;
mod results;
use super::*;
const QUICK: [&str; 4] = [
    "Избранное",
    "Параметры",
    "Диспетчер задач",
    "Все приложения",
];
const MUTED: Ink = [187, 170, 213, 255];
type HitTest<'a> = dyn FnMut(Hit, [i32; 4]) -> bool + 'a;
impl Launcher {
    pub fn draw(&mut self, fonts: &Fonts, apps: &[App], cursor: Option<(i32, i32)>) -> Pixmap {
        let body = round(4., 4., W as f32 - 8., H as f32 - 8., 23.);
        if self
            .backdrop
            .as_ref()
            .is_some_and(|(acrylic, _)| *acrylic != self.acrylic)
        {
            self.backdrop = None;
        }
        let mut b = self
            .backdrop
            .get_or_insert_with(|| {
                let mut b = Pixmap::new(W as u32, H as u32).unwrap();
                // Limit the effect of a bright backdrop to 10 levels per channel.
                let a = if self.acrylic { 245 } else { 253 };
                fill(
                    &mut b,
                    &body,
                    &gradient(
                        20.,
                        0.,
                        352.,
                        680.,
                        &[[46, 27, 65, a], [26, 18, 44, a], [17, 13, 31, a]],
                    ),
                    T,
                );
                line(&mut b, &body, &edge(W as f32, H as f32), 1.6, T);
                (self.acrylic, b)
            })
            .1
            .clone();
        let mut hits = std::mem::take(&mut self.hits);
        hits.clear();
        let mut hit = |kind, rect| {
            hits.push((kind, rect));
            cursor.is_some_and(|p| within(rect, p))
        };
        self.search_bar(&mut b, fonts, &mut hit);
        let top = self.pinned(&mut b, fonts, &mut hit, apps);
        self.result_list(&mut b, fonts, &mut hit, top);
        self.actions(&mut b, fonts, &mut hit);
        self.power_menu(&mut b, fonts, &mut hit, &body);
        self.folder_dialogs(&mut b, fonts, &mut hit, &body);
        self.hits = hits;
        b
    }
    fn search_bar(&self, b: &mut Pixmap, fonts: &Fonts, hit: &mut HitTest<'_>) {
        let hover = hit(Hit::Search, [28, 24, 648, 47]);
        let search = round(28., 24., 648., 47., 15.);
        fill(b, &search, &solid([17, 12, 32, 235]), T);
        line(
            b,
            &search,
            &solid(if self.focus || hover {
                LILAC
            } else {
                [106, 79, 141, 255]
            }),
            1.2,
            T,
        );
        line(
            b,
            &PathBuilder::from_circle(48., 46., 7.).unwrap(),
            &solid(PINK),
            2.,
            T,
        );
        stroke(b, &[(53., 51.), (58., 56.)], PINK);
        if self.query.is_empty() {
            label(
                b,
                fonts,
                "Приложения, 15 км в м, 100 USD в RUB или /команда",
                (73, 47, 520),
                16.,
                MUTED,
            );
            let ink = if hit(Hit::Close, [626, 27, 45, 41]) {
                PINK
            } else {
                LILAC
            };
            text(b, &fonts.semibold, "Esc", (647., 47.), 13., 0., ink);
            if self.focus {
                stroke(b, &[(69., 39.), (69., 55.)], PINK)
            }
        } else {
            let mut visible = self.query.as_str();
            while width(fonts, visible, 16.) > 536. {
                visible = &visible[visible.chars().next().unwrap().len_utf8()..]
            }
            label(b, fonts, visible, (73, 47, 552), 16., WHITE);
            let x = 76. + width(fonts, visible, 16.);
            stroke(b, &[(x, 38.), (x, 56.)], PINK);
            let c = if hit(Hit::Clear, [628, 28, 44, 39]) {
                PINK
            } else {
                PALE
            };
            stroke(b, &[(645., 42.), (655., 52.)], c);
            stroke(b, &[(645., 52.), (655., 42.)], c);
        }
    }
    fn actions(&self, b: &mut Pixmap, fonts: &Fonts, hit: &mut HitTest<'_>) {
        let commands = self.commands();
        fill(b, &round(28., 610., 648., 1., 0.5), &edge(648., 1.), T);
        for (i, &name) in QUICK.iter().enumerate() {
            let name = if i == 0 && commands {
                "Назад"
            } else if i == 0 && !self.query.trim().is_empty() {
                "Поиск файлов"
            } else {
                name
            };
            let x = 30 + i as i32 * 149;
            let rect = [x, 624, 142, 44];
            let hot = hit(Hit::Quick(i), rect);
            tile(b, rect, hot, false);
            text(
                b,
                &fonts.semibold,
                name,
                ((x + 71) as f32, 646.),
                14.,
                0.,
                if hot {
                    WHITE
                } else {
                    [ICE, LILAC, PALE, PINK][i]
                },
            );
        }
        let r = [628, 624, 46, 44];
        let hot = hit(Hit::Power, r);
        tile(b, r, hot || self.power.is_some(), false);
        power_icon(b, 651., 646., if hot { WHITE } else { PINK });
        if timer_minutes().is_some() {
            circle(b, 669., 629., 4., PINK, T);
        }
    }
}
fn power_icon(b: &mut Pixmap, x: f32, y: f32, c: Ink) {
    let mut path = PathBuilder::new();
    path.move_to(x - 5., y - 7.);
    path.cubic_to(x - 13., y - 2., x - 8., y + 10., x, y + 10.);
    path.cubic_to(x + 8., y + 10., x + 13., y - 2., x + 5., y - 7.);
    line(b, &path.finish().unwrap(), &solid(c), 2., T);
    stroke(b, &[(x, y - 10.), (x, y + 1.)], c)
}
fn width(f: &Fonts, s: &str, size: f32) -> f32 {
    s.chars()
        .map(|ch| f.semibold.metrics(ch, size).advance_width)
        .sum()
}
fn short(f: &Fonts, s: &str, max: f32, size: f32) -> String {
    if width(f, s, size) <= max {
        return s.to_owned();
    }
    let mut left = max - width(f, "…", size);
    let mut out: String = s
        .chars()
        .take_while(|&ch| {
            left -= f.semibold.metrics(ch, size).advance_width;
            left >= 0.
        })
        .collect();
    out.push('…');
    out
}
pub(crate) fn label(
    b: &mut Pixmap,
    f: &Fonts,
    s: &str,
    (x, y, max): (i32, i32, i32),
    size: f32,
    c: Ink,
) {
    let display = s.replace(|ch: char| f.semibold.lookup_glyph_index(ch) == 0, " ");
    let s = short(f, &display, max as f32, size);
    text(
        b,
        &f.semibold,
        &s,
        (x as f32 + width(f, &s, size) * 0.5, y as f32),
        size,
        0.,
        c,
    )
}
fn icon(b: &mut Pixmap, f: &Fonts, img: Option<&Pixmap>, name: &str, x: i32, y: i32) {
    if let Some(img) = img {
        let t = Transform::from_scale(32. / img.width() as f32, 32. / img.height() as f32)
            .post_translate((x - 16) as f32, (y - 16) as f32);
        b.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint::default(), t, None)
    } else {
        fill(
            b,
            &round((x - 16) as f32, (y - 16) as f32, 32., 32., 8.),
            &solid([85, 58, 120, 255]),
            T,
        );
        text(
            b,
            &f.semibold,
            &name.chars().take(1).collect::<String>(),
            (x as f32, y as f32),
            14.,
            0.,
            PALE,
        )
    }
}
fn tile(b: &mut Pixmap, [x, y, w, h]: [i32; 4], hot: bool, selected: bool) {
    let rect = round(x as f32, y as f32, w as f32, h as f32, 11.);
    fill(
        b,
        &rect,
        &solid(if hot {
            [100, 70, 152, 188]
        } else if selected {
            [84, 60, 130, 165]
        } else {
            [116, 87, 152, 43]
        }),
        T,
    );
    if selected {
        fill(
            b,
            &round(x as f32 + 1., y as f32 + 14., 3., 20., 1.5),
            &solid(PINK),
            T,
        )
    }
}
fn stroke(b: &mut Pixmap, points: &[(f32, f32)], c: Ink) {
    let mut p = PathBuilder::new();
    p.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        p.line_to(x, y);
    }
    line(b, &p.finish().unwrap(), &solid(c), 1.8, T)
}
fn pager(
    b: &mut Pixmap,
    f: &Fonts,
    y: i32,
    page: usize,
    pages: usize,
    mut hit: impl FnMut(i32, [i32; 4]) -> bool,
) {
    text(
        b,
        &f.semibold,
        &format!("{} / {}", page + 1, pages),
        (611., y as f32),
        13.,
        0.,
        PALE,
    );
    for (x, d, enabled) in [(557, -1, page > 0), (665, 1, page + 1 < pages)] {
        let hot = enabled && hit(d, [x - 15, y - 15, 30, 30]);
        let (x, y) = (x as f32, y as f32);
        if hot {
            circle(b, x, y, 14., [107, 76, 151, 192], T)
        }
        let dx = d as f32 * 2.5;
        stroke(
            b,
            &[(x - dx, y - 5.), (x + dx, y), (x - dx, y + 5.)],
            if enabled { LILAC } else { [98, 82, 120, 255] },
        )
    }
}
