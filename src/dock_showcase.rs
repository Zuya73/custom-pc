//! Documentation renders only. Render lock_art::skyline to NEON_PREVIEW_DIR
//! first. No launcher index, shell icon lookup, window or audio session.
use super::*;
use crate::{
    config::{Rect, Settings},
    dock_draw as bar, draw,
    metrics::{Memory, Snapshot},
};
use tiny_skia::FilterQuality;

// Demo shortcuts have no real path. The glyphs come from the same Windows
// font directory as the interface, not from installed application icons.
const APPS: [(&str, u32, u8); 16] = [
    ("Браузер", 0xe774, 0),
    ("Проводник", 0xe838, 1),
    ("Музыка", 0xe8d6, 2),
    ("Сообщения", 0xe8bd, 3),
    ("Фото", 0xeb9f, 4),
    ("Терминал", 0xe756, 5),
    ("Календарь", 0xe787, 0),
    ("Калькулятор", 0xe8ef, 3),
    ("Камера", 0xe722, 4),
    ("Карты", 0xe707, 6),
    ("Параметры", 0xe713, 5),
    ("Почта", 0xe715, 0),
    ("Фотогалерея", 0xe7b3, 3),
    ("Фотоальбом", 0xe8a9, 0),
    ("Фоторедактор", 0xe70f, 2),
    ("Заметки", 0xe70b, 1),
];
fn badge(font: &fontdue::Font, code: u32, palette: u8) -> Pixmap {
    let (a, b) = [
        ([83, 218, 250, 255], [45, 87, 242, 255]),
        ([255, 218, 108, 255], [247, 130, 33, 255]),
        ([255, 122, 191, 255], [206, 26, 125, 255]),
        ([188, 130, 253, 255], [102, 54, 211, 255]),
        ([42, 222, 193, 255], [23, 129, 178, 255]),
        ([145, 142, 191, 255], [57, 53, 107, 255]),
        ([255, 149, 130, 255], [238, 59, 103, 255]),
    ][palette as usize];
    let mut tile = Pixmap::new(32, 32).unwrap();
    let path = round(1., 1., 30., 30., 8.);
    fill(&mut tile, &path, &gradient(5., 1., 14., 30., &[a, b]), T);
    line(&mut tile, &path, &solid([255, 255, 255, 65]), 0.8, T);
    let c = char::from_u32(code).unwrap();
    assert_ne!(font.lookup_glyph_index(c), 0);
    text(&mut tile, font, &c.to_string(), (16., 16.), 17., 0., WHITE);
    tile
}
fn composite(canvas: &mut Pixmap, p: &Pixmap, x: i32, y: i32, s: f32) {
    canvas.draw_pixmap(
        0,
        0,
        p.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bicubic,
            ..Default::default()
        },
        Transform::from_scale(s, s).post_translate(x as f32, y as f32),
        None,
    );
}
fn fixtures() -> (Launcher, Vec<App>) {
    let font = fontdue::Font::from_bytes(
        fs::read(PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/segmdl2.ttf"))
            .unwrap(),
        Default::default(),
    )
    .unwrap();
    let mut launcher = Launcher::with_index(mpsc::channel().1);
    launcher.loading = false;
    let mut apps = Vec::new();
    for (i, (name, glyph, accent)) in APPS.into_iter().enumerate() {
        let mut a = dock_apps::test_pin(i);
        a.name = name.into();
        let icon = badge(&font, glyph, accent);
        let path = PathBuf::from(format!("fixture-{i}"));
        launcher.entries.push(Entry {
            name: name.into(),
            folded: name.to_lowercase(),
            path: path.clone(),
        });
        launcher.icons.insert(path, icon.clone());
        a.icon = Some(icon);
        a.running = matches!(i, 0 | 1 | 2 | 3 | 5);
        apps.push(a);
    }
    launcher.entries.sort_by(|a, b| a.folded.cmp(&b.folded));
    launcher.recent.push("fixture-0".into());
    launcher.history = true;
    launcher.filter();
    launcher.magnification[2] = 1.;
    (launcher, apps)
}
fn taskbar(f: &Fonts, apps: &[App], now: chrono::NaiveDateTime) -> Pixmap {
    let mut b = bar::background(1600, f, None, false);
    let mut m = bar::Motion::new();
    m.dividers = false;
    m.configure(48, 48);
    m.activity(apps, true, false);
    m.advance(None, apps.len(), false);
    let dock = bar::dock(f, apps, &mut m, true);
    let x = (1600 - dock.width() as i32) / 2;
    composite(&mut b, &dock, x, 0, 1.);
    bar::side_button(&mut b, (x - 21) as f32, 24., true, false);
    bar::side_button(&mut b, (1621 - x) as f32, 24., false, false);
    composite(
        &mut b,
        &bar::tray_at(f, None, 1., "РУС", false, now),
        1340,
        0,
        1.,
    );
    composite(&mut b, &bar::thermal(f, [Some(54), Some(62)]), 1252, 0, 1.);
    b
}
fn cards(f: &Fonts, b: &mut Pixmap, now: chrono::NaiveDateTime, sky: &Pixmap) {
    let memory = |used, total| Some(Memory { used, total });
    let stats = Snapshot {
        cpu_c: Some(54),
        gpu_c: Some(62),
        ghz: Some(4.75),
        gpu_clock: Some(2505),
        ram_c: Some(38),
        usage: [Some(24), Some(58), Some(38)],
        ram: memory(12 << 30, 32 << 30),
        vram: memory(5 << 30, 12 << 30),
        ..Default::default()
    };
    let day = |low: i32, high: i32, rain: bool| serde_json::json!({"low":low,"high":high,"rain":rain,"snow":false,"storm":false});
    let weather=serde_json::from_value(serde_json::json!({"at":now,"temp":16,"condition":"Ясно","night":true,"days":[day(12,21,false),day(14,22,false),day(11,19,true)]})).unwrap();
    let r = Rect::new(0, 0, 344, 129);
    let mut art = Pixmap::new(88, 88).unwrap();
    composite(&mut art, sky, -119, -19, 0.09);
    let track = crate::music::Track {
        title: "Ночной экспресс".into(),
        artist: "Neon Avenue".into(),
        playing: true,
        liked: true,
        mask: 127,
        progress: Some(630),
        cover: Some(std::rc::Rc::new(art)),
        ..Default::default()
    };
    for i in 0..4 {
        let mut card = if i < 3 {
            f.card_frame(i, r, stats, Some(&weather), false, Some(now))
        } else {
            draw::preview_player(|| f.player(r, &track))
        };
        if i == 1 {
            f.sample_bars(&mut card, &stats)
        }
        composite(b, &card, 1232, 100 + i as i32 * 141, 1.);
    }
}
#[test]
#[ignore = "Synthetic README images. Requires Windows fonts and lock_art::skyline."]
fn desktop_showcase() {
    let dir = PathBuf::from(std::env::var_os("NEON_PREVIEW_DIR").unwrap());
    let sky = Pixmap::load_png(dir.join("skyline.png")).unwrap();
    let f = Fonts::load().unwrap();
    let (mut launcher, apps) = fixtures();
    let mut desktop = Pixmap::new(1600, 900).unwrap();
    let now = chrono::NaiveDate::from_ymd_opt(2026, 6, 12)
        .unwrap()
        .and_hms_opt(21, 48, 0)
        .unwrap();
    composite(&mut desktop, &sky, -511, -148, 0.825);
    let cfg = Settings::new(Rect::new(0, 0, 1600, 852));
    let levels: Vec<_> = (0..128)
        .map(|i| {
            let a = i as f32;
            0.1 + (0.55 + 0.22 * (a * 0.4).sin().abs())
                * (0.6 + 0.35 * (a * 0.143).cos())
                * (0.63 + 0.37 * (a * 0.753).sin().abs())
        })
        .collect();
    let wave = crate::visualizer::spectrum(1600, &levels, &cfg, 0.41);
    composite(&mut desktop, &wave, 0, 797, 1.);
    composite(&mut desktop, &taskbar(&f, &apps[..10], now), 0, 852, 1.);
    let menu = launcher.draw(&f, &apps[..6], Some((304, 156)));
    composite(&mut desktop, &menu, 24, 100, 1.);
    cards(&f, &mut desktop, now, &sky);
    desktop.save_png(dir.join("desktop.png")).unwrap();
    let mut queries = Pixmap::new(1460, 266).unwrap();
    composite(&mut queries, &sky, -150, -400, 0.72);
    for (i, q) in ["ajnj", "15 км в м"].into_iter().enumerate() {
        launcher.query = q.into();
        launcher.filter();
        if i == 0 {
            assert_eq!(launcher.results.len(), 4)
        } else {
            assert!(launcher.answer.is_some());
        }
        let mut panel = launcher.draw(&f, &[], None);
        // Show the original top of each search window as a detail crop.
        let rect = tiny_skia::IntRect::from_xywh(0, 0, 704, 266).unwrap();
        panel = panel.clone_rect(rect).unwrap();
        composite(&mut queries, &panel, 17 + i as i32 * 722, 13, 1.);
    }
    queries.save_png(dir.join("start-search.png")).unwrap();
}
