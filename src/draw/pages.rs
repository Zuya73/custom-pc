//! Secondary pages of the clock, system and forecast cards.
use super::*;
impl Fonts {
    pub(super) fn extra_card(
        &self,
        b: &mut Pixmap,
        i: usize,
        page: usize,
        stats: crate::metrics::Snapshot,
        weather: Option<&Forecast>,
        offline: bool,
    ) {
        let s = b.width() as f32 / 412.;
        let t = Transform::from_scale(s, b.height() as f32 / 154.);
        let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c: Ink| {
            text(b, &self.semibold, txt, (x * s, y * s), size * s, 0., c)
        };
        let unit =
            |v: Option<i32>, u: &str| v.map_or_else(|| "—".to_string(), |n| format!("{n}{u}"));
        match (i, page) {
            (0, 2) => events::draw(self, b, t),
            (0, _) => {
                let today = local();
                let d = events::month(today);
                let offset = d.with_day(1).unwrap().weekday().num_days_from_monday();
                label(
                    b,
                    &[
                        "Январь",
                        "Февраль",
                        "Март",
                        "Апрель",
                        "Май",
                        "Июнь",
                        "Июль",
                        "Август",
                        "Сентябрь",
                        "Октябрь",
                        "Ноябрь",
                        "Декабрь",
                    ][d.month0() as usize]
                        .to_uppercase(),
                    80.,
                    48.,
                    18.,
                    LILAC,
                );
                label(b, &d.year().to_string(), 80., 78., 28., WHITE);
                let clock = if self.options.clock_12h {
                    "%I:%M %p"
                } else {
                    "%H:%M"
                };
                for (x, symbol) in [(42., "‹"), (116., "›")] {
                    label(b, symbol, x, 22., 22., ICE)
                }
                label(b, "МЕСЯЦ", 80., 22., 10., PALE);
                label(b, &today.format(clock).to_string(), 80., 108., 16., PINK);
                label(b, "События  ›", 80., 131., 13., ICE);
                for (n, name) in DAYS.iter().enumerate() {
                    label(
                        b,
                        name,
                        165. + n as f32 * 36.,
                        23.,
                        12.,
                        if n > 4 { PINK } else { ICE },
                    );
                }
                for day in 1..=31 {
                    let Some(date) = d.with_day(day) else { break };
                    let n = offset + day - 1;
                    let x = 165. + (n % 7) as f32 * 36.;
                    let y = 42. + (n / 7) as f32 * 18.;
                    if events::has_date(date.date()) {
                        circle(b, x + 14., y - 6., 2., PINK, t);
                    }
                    if date.date() == today.date() {
                        fill(
                            b,
                            &round(x - 14., y - 8., 28., 17., 8.),
                            &solid([162, 58, 139, 255]),
                            t,
                        );
                    }
                    label(
                        b,
                        &day.to_string(),
                        x,
                        y,
                        13.,
                        if date.date() != today.date() && n % 7 > 4 {
                            LILAC
                        } else {
                            WHITE
                        },
                    );
                }
            }
            (1, 1) => trends::loads(self, b, &stats),
            (1, 2) => {
                let mut rows = Vec::with_capacity(4);
                let mut push = |title: &str, values: &[Option<i32>], suffix: &str| {
                    let parts = values
                        .iter()
                        .flatten()
                        .map(i32::to_string)
                        .collect::<Vec<_>>();
                    if !parts.is_empty() {
                        rows.push((title.to_owned(), format!("{} {suffix}", parts.join("   "))))
                    }
                };
                let power = match stats.power {
                    [Some(_), Some(_)] => "CPU  /  GPU",
                    [Some(_), _] => "CPU",
                    _ => "GPU",
                };
                push(power, &stats.power.map(|v| v.map(|n| n as i32)), "Вт");
                let memory = match (
                    stats.board.is_some(),
                    stats.dimms.iter().any(Option::is_some),
                ) {
                    (true, true) => "Плата  /  RAM",
                    (true, false) => "Плата",
                    _ => "RAM",
                };
                push(memory, &[stats.board, stats.dimms[0], stats.dimms[1]], "°C");
                push("Диски", &stats.drives, "°C");
                push(
                    "Вентиляторы",
                    &stats.fans.map(|v| v.map(|n| n as i32)),
                    "об/мин",
                );
                if rows.len() == 1 {
                    if let Some(clock) = stats.gpu_clock {
                        rows.push(("Частота GPU".to_string(), format!("{clock} МГц")));
                    }
                    if let Some(temp) = stats.gpu_c {
                        rows.push(("Нагрев GPU".to_string(), format!("{temp} °C")));
                    }
                }
                let count = rows.len();
                for (n, (name, value)) in rows.iter().enumerate() {
                    let y = 77. + 30. * (n as f32 - (count as f32 - 1.) / 2.);
                    label(b, name, 84., y, 14., [ICE, LILAC, PALE, PINK][n]);
                    label(
                        b,
                        value,
                        266.,
                        y,
                        if value.len() > 26 { 12. } else { 15. },
                        WHITE,
                    );
                }
            }
            (1, 4) => trends::thermal(self, b, &stats),
            (1, 3) => {
                label(
                    b,
                    if stats.volumes.iter().any(Option::is_some) {
                        "Свободно"
                    } else {
                        "Сеть"
                    },
                    72.,
                    27.,
                    16.,
                    PALE,
                );
                label(
                    b,
                    &format!(
                        "Работает  {} ч {:02} мин",
                        stats.uptime / 60,
                        stats.uptime % 60
                    ),
                    292.,
                    27.,
                    15.,
                    LILAC,
                );
                for (n, volume) in stats.volumes.iter().enumerate() {
                    let x = 113. + (n % 2) as f32 * 186.;
                    let y = 60. + (n / 2) as f32 * 28.;
                    if let Some((letter, free, total)) = volume {
                        label(
                            b,
                            &format!("{letter}   {free} / {total} ГБ"),
                            x,
                            y,
                            16.,
                            if *free < *total / 10 { PINK } else { WHITE },
                        );
                    }
                }
                if let Some((a, z)) = stats.network {
                    let transfer =
                        format!("Приём  {a:.1}     Отдача  {z:.1}   КБ/с").replace('.', ",");
                    label(
                        b,
                        &transfer,
                        206.,
                        if stats.volumes.iter().any(Option::is_some) {
                            124.
                        } else {
                            82.
                        },
                        15.,
                        ICE,
                    );
                }
            }
            _ => {
                let Some(f) = weather else {
                    self.weather_notice(b, offline);
                    return;
                };
                if page == 7 {
                    return sky::draw(self, b, f, offline);
                }
                if page == 6 {
                    return trends::rain(self, b, f, offline);
                }
                if page == 5 {
                    return trends::week(self, b, f, offline);
                }
                let d = &f.details;
                if let Some(day) = page
                    .checked_sub(2)
                    .filter(|n| *n < 3 && d.periods[*n].len() == 4)
                {
                    let date = f.at + Duration::days(day as i64);
                    let weekday = DAYS[date.weekday().num_days_from_monday() as usize];
                    label(
                        b,
                        &self.options.relative_day(day).map_or_else(
                            || format!("{weekday}   {}", date.format("%d.%m")),
                            str::to_owned,
                        ),
                        68.,
                        27.,
                        16.,
                        WHITE,
                    );
                    label(b, "Ощущается", 197., 27., 14., LILAC);
                    if offline {
                        self.weather_label(b, city_name(f), (321., 18.), 137., 13., WHITE);
                        label(
                            b,
                            &format!("кэш {}", f.at.format("%H:%M")),
                            321.,
                            34.,
                            12.,
                            PINK,
                        )
                    } else {
                        self.weather_label(b, city_name(f), (321., 27.), 137., 14., PINK);
                    }
                    for (n, item) in d.periods[day].iter().take(4).enumerate() {
                        let y = 53. + n as f32 * 25.;
                        label(b, ["Утро", "День", "Вечер", "Ночь"][n], 55., y, 14., PALE);
                        label(b, &temp(item.temp), 119., y, 16., WHITE);
                        label(b, &unit(item.feels, "°"), 197., y, 15., ICE);
                        self.weather_label(b, &item.condition, (319., y), 143., 14., PALE);
                    }
                    return;
                }
                if offline {
                    label(
                        b,
                        &format!("Ощущается  {}", unit(d.feels, "°")),
                        83.,
                        26.,
                        14.,
                        WHITE,
                    );
                    label(
                        b,
                        &format!("кэш {}", f.at.format("%H:%M")),
                        194.,
                        26.,
                        12.,
                        PINK,
                    );
                } else {
                    label(
                        b,
                        &format!("Ощущается  {}", unit(d.feels, "°")),
                        96.,
                        26.,
                        16.,
                        WHITE,
                    );
                }
                label(
                    b,
                    &d.daylight.as_ref().map_or_else(
                        || "Ветер   ›".into(),
                        |(rise, set)| format!("День  {rise} – {set}  ›"),
                    ),
                    if offline { 311. } else { 298. },
                    26.,
                    if offline { 14. } else { 15. },
                    LILAC,
                );
                label(
                    b,
                    &format!(
                        "Ветер {}     Влажность {}     {}",
                        d.wind
                            .as_ref()
                            .map_or_else(|| "—".into(), |v| format!("{v} м/с")),
                        unit(d.humidity, "%"),
                        unit(d.pressure, " мм")
                    ),
                    206.,
                    51.,
                    14.,
                    PALE,
                );
                if d.hours.is_empty() {
                    label(
                        b,
                        "При следующем обновлении прогноза",
                        206.,
                        99.,
                        15.,
                        LILAC,
                    );
                }
                let base = hour_start(&d.hours);
                for (n, (h, v, _)) in d.hours.iter().skip(base).take(6).enumerate() {
                    let x = 51. + n as f32 * 62.;
                    label(b, &format!("{h:02}:00"), x, 79., 13., LILAC);
                    label(b, &temp(*v), x, 103., 18., WHITE);
                }
                // Keep each reported probability in its hour. Join adjacent descriptions
                // only where Yandex omitted the probabilities.
                let mut start = 0;
                let hours = &d.hours[base..d.hours.len().min(base + 6)];
                while start < hours.len() {
                    let rain = hours[start].2;
                    let condition = d.hourly_conditions.get(base + start);
                    let mut end = start + 1;
                    while rain.is_none()
                        && condition.is_some()
                        && end < hours.len()
                        && hours[end].2.is_none()
                        && d.hourly_conditions.get(base + end) == condition
                    {
                        end += 1;
                    }
                    let mut caption = match rain {
                        Some(n) => format!("{n}%"),
                        None => condition.cloned().unwrap_or_else(|| "—".into()),
                    };
                    let width = 62. * (end - start) as f32 - 5.;
                    let left = 22.5 + 62. * start as f32;
                    let measure = |value: &str| {
                        value
                            .chars()
                            .map(|ch| advance(&self.semibold, ch, 12. * s))
                            .sum::<f32>()
                            / s
                    };
                    if measure(&caption) > width - 4. {
                        let ellipsis = measure("…");
                        while measure(&caption) + ellipsis > width - 4. && caption.pop().is_some() {
                        }
                        caption.push('…');
                    }
                    fill(
                        b,
                        &round(left, 117., width, 21., 7.),
                        &solid([191, 145, 235, 26]),
                        t,
                    );
                    label(b, &caption, left + width / 2., 127., 12., ICE);
                    start = end;
                }
                if d.hours.len() > 6 {
                    label(b, "›", 394., 89., 18., PINK);
                }
            }
        }
    }
}
