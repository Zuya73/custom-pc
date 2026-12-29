use crate::{config::Settings, draw::Ink};
use std::cell::Cell;
pub const THEMES: [&str; 30] = [
    "Neon",
    "Лёд",
    "Закат",
    "Обложка",
    "Обои",
    "Свой",
    "Сакура",
    "Матча",
    "Океан",
    "Янтарь",
    "Рубин",
    "Аврора",
    "Графит",
    "Лаванда",
    "Коралл",
    "Токио",
    "Медь",
    "Лагуна",
    "Cyber Samurai",
    "Toxic",
    "Obsidian",
    "Synthwave",
    "По времени",
    "Neon Tokyo Pro",
    "Cyber Ice",
    "Blackout",
    "Crimson",
    "Aurora",
    "Midnight Gold",
    "Holographic",
];
// Each set defines a cool highlight, the main accent and a contrasting hot stop.
const STOPS: [[u32; 3]; THEMES.len()] = [
    [0x95adff, 0xb38eff, 0xff57bb],
    [0xb2eeff, 0x68cdff, 0x839dff],
    [0xffd68c, 0xff9461, 0xff6880],
    [0; 3],
    [0; 3],
    [0; 3],
    [0xffd6e4, 0xff9ec7, 0xef79bb],
    [0xc5f59d, 0x8eda98, 0x55d8bb],
    [0x65e5ff, 0x739eff, 0x9b85fa],
    [0xffedac, 0xffcd61, 0xff9148],
    [0xffb5c3, 0xff7185, 0xff5261],
    [0x67f2c4, 0x70caff, 0xc996ff],
    [0xe8ecf1, 0xadb8c6, 0xc5d5e0],
    [0xd6caff, 0xb89afa, 0xe68cfc],
    [0xffdbbf, 0xff9e8d, 0xff708e],
    [0x60edff, 0x899cff, 0xff509e],
    [0xf8dcc0, 0xe7ad7b, 0xe88063],
    [0x97ffed, 0x44d9cd, 0x66afff],
    [0xffe6d5, 0xff6872, 0xff486a],
    [0xe3ff82, 0xaaff46, 0x40f99f],
    [0xdbe6ff, 0x98a6bb, 0xbba7d8],
    [0x4af9ff, 0xc07dff, 0xff61b6],
    [0; 3],
    [0xa073ff, 0xd18aff, 0xff38ae],
    [0x44dcff, 0xa0eaff, 0xffffff],
    [0x90979e, 0xbec5ce, 0xe1e6e9],
    [0xffb4bd, 0xff7183, 0xff3559],
    [0x40fada, 0x6ee5ef, 0xb685ff],
    [0xffefbf, 0xffd364, 0xffac37],
    [0x67fff1, 0xc0adff, 0xff92d8],
];
// Iridescent stops are limited to accent gradients. Preserve the alpha
// and layout of photos, dark backgrounds and fades.
pub fn gradient_inks(inks: &[Ink]) -> &[Ink] {
    use crate::draw::{ICE, LILAC, PINK, WHITE};
    const FOIL: [Ink; 9] = [ICE, WHITE, LILAC, PINK, WHITE, ICE, LILAC, PINK, ICE];
    if THEME.get().index == 29
        && THEME.get().custom.is_none()
        && inks.len() >= 2
        && inks.iter().all(|i| {
            matches!(
                *i,
                ICE | LILAC | PINK | [134, 105, 203, 255] | [226, 104, 202, 255]
            )
        })
    {
        &FOIL
    } else {
        inks
    }
}
#[test]
fn foil_preserves_non_accent_gradients() {
    use crate::draw::{ICE, LILAC, PINK};
    let old = THEME.get();
    THEME.set(Style { index: 29, ..old });
    assert_eq!(gradient_inks(&[ICE, LILAC, PINK]).len(), 9);
    assert_eq!(gradient_inks(&[ICE, [0, 0, 0, 0]]).len(), 2);
    THEME.set(old);
}
fn rgb(v: u32) -> [u8; 3] {
    let [_, r, g, b] = v.to_be_bytes();
    [r, g, b]
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Style {
    glass: Option<[u8; 3]>,
    custom: Option<Colors>,
    edge: bool,
    flow: bool,
    shadow: u8,
    index: u8,
    cursor: bool,
    live: bool,
    color: Option<[u8; 3]>,
    previous: Option<[u8; 3]>,
    step: u8,
    radius: u8,
    alpha: u8,
    limits: [i32; 3],
}
thread_local! {static THEME:Cell<Style>=const{Cell::new(Style{glass:None,custom:None,edge:true,flow:false,shadow:0,index:0,cursor:false,live:true,color:None,previous:None,step:STEPS,radius:17,alpha:100,limits:[90,85,70]})};}
// Quantize only the costly full-shell repaints. Unchanged palettes never read the clock.
const STEPS: u8 = 10;
thread_local! { static START:Cell<Option<std::time::Instant>>=const{Cell::new(None)}; }
fn fade_step(elapsed: std::time::Duration) -> u8 {
    (elapsed.as_millis() * 30 / 1000).min(STEPS as u128) as u8
}
fn daylight(hour: u16) -> u8 {
    match hour {
        6..=9 => 6,
        10..=16 => 1,
        17..=20 => 2,
        _ => 20,
    }
}
fn current_accent(index: u8) -> u8 {
    if index == 22 {
        let mut now = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now) };
        return daylight(now.wHour);
    }
    index
}
#[test]
fn daily_schedule() {
    assert_eq!(
        [0, 5, 6, 9, 10, 16, 17, 20, 21, 23].map(daylight),
        [20, 20, 6, 6, 1, 1, 2, 2, 20, 20]
    );
}
pub fn select(cfg: &Settings, cover: Option<[u8; 3]>, wall: Option<[u8; 3]>) -> bool {
    let index = current_accent(cfg.accent);
    let color = match index {
        1 => Some([71, 215, 255]),
        2 => Some([255, 126, 77]),
        3 => cover,
        4 => wall,
        5 => Some(cfg.custom_color),
        _ => None,
    };
    let old = THEME.get();
    let mut previous = None;
    let mut step = STEPS;
    if cfg.animations && old.index == cfg.accent && matches!(cfg.accent, 3 | 4) {
        if color != old.color {
            if crate::ui::animations_enabled() {
                START.set(Some(std::time::Instant::now()));
                previous = old.color;
                step = 0;
            }
        } else if old.step < STEPS {
            if let Some(start) = START.get() {
                step = fade_step(start.elapsed());
                if step < STEPS {
                    previous = old.previous;
                }
            }
        }
    }
    let next = Style {
        glass: wall.filter(|_| cfg.acrylic && cfg.live_wallpaper && !cfg.theme_override),
        custom: cfg.theme_override.then(|| Colors::from_settings(cfg)),
        edge: cfg.theme_edge,
        flow: cfg.theme_flow && cfg.theme_edge && cfg.animations,
        shadow: cfg.theme_shadow,
        previous,
        step,
        index,
        cursor: cfg.neon_cursors,
        live: cfg.live_wallpaper,
        color,
        radius: cfg.radius,
        alpha: cfg.card_opacity,
        limits: cfg.temp_limits,
    };
    let changed = CUSTOM_STOPS.with_borrow_mut(|v| {
        if *v == cfg.gradient {
            return false;
        }
        v.clone_from(&cfg.gradient);
        true
    });
    if !changed && next == old {
        return false;
    }
    THEME.set(next);
    true
}
// Isolate the simulated scenario from the desktop and any running palette fade.
pub(crate) fn preview<T>(cfg: &Settings, paint: impl FnOnce() -> T) -> T {
    struct Restore(Style, Vec<[u8; 3]>);
    impl Drop for Restore {
        fn drop(&mut self) {
            THEME.set(self.0);
            CUSTOM_STOPS.replace(std::mem::take(&mut self.1));
        }
    }
    let save = Restore(THEME.get(), CUSTOM_STOPS.with_borrow(Clone::clone));
    let mut snapshot = cfg.clone();
    snapshot.animations = false;
    select(&snapshot, save.0.color, save.0.color);
    paint()
}
pub fn radius(r: f32) -> f32 {
    // Keep fine strokes, audio bars and small circular details intact.
    if r < 9. {
        r
    } else {
        r * (CARD.get().radius.unwrap_or(THEME.get().radius) as f32 / 17.)
    }
}
pub fn threshold(i: usize) -> i32 {
    THEME.get().limits[i]
}
// Only remap purple/blue design colors. Application icons are separate bitmaps.
pub fn map(c: Ink) -> Ink {
    if let Some(rgb) = CARD.get().color {
        if matches!(
            c,
            [149, 173, 255, _]
                | [179, 142, 255, _]
                | [255, 87, 187, _]
                | [134, 105, 203, _]
                | [226, 104, 202, _]
        ) {
            let mut ink = tint(c, Some(rgb));
            ink[3] = c[3];
            return ink;
        }
    }
    let mut result = base_map(c);
    // Keep the text luminance stable even when the wallpaper is almost white.
    if matches!(c, [46, 27, 65, 245] | [26, 18, 44, 245] | [17, 13, 31, 245]) {
        if let Some(tint) = THEME.get().glass {
            let peak = u32::from(*tint.iter().max().unwrap_or(&1)).max(1);
            for i in 0..3 {
                result[i] = ((u32::from(result[i]) * 4 + u32::from(tint[i]) * 60 / peak) / 5) as u8;
            }
        }
    }
    result
}
fn base_map(mut c: Ink) -> Ink {
    let theme = THEME.get();
    // Only the two base stops of the desktop cards use variable opacity.
    // Explorer must never show through the taskbar.
    if matches!(c, [40, 22, 57, 236] | [16, 11, 30, 242]) {
        if crate::efficiency::boost() {
            c[3] = 252;
        } else {
            c[3] = ((c[3] as u16 * theme.alpha as u16 + 50) / 100) as u8;
        }
    }
    if let Some(colors) = theme.custom {
        return colors.map(c);
    }
    if theme.index != 0 && !(3..=5).contains(&theme.index) {
        if let Some(stops) = STOPS.get(theme.index as usize) {
            let [r, g, b, a] = c;
            if b <= g.saturating_add(4) || b < r / 2 {
                return c;
            }
            let low = r.min(g).min(b);
            let high = r.max(g).max(b);
            let hue = r as f32 - b as f32;
            let (i, k) = if hue < -76. {
                (0, ((hue + 106.) / 30.).clamp(0., 1.))
            } else {
                (1, ((hue + 76.) / 144.).clamp(0., 1.))
            };
            let x = rgb(stops[i]);
            let y = rgb(stops[i + 1]);
            let mut out = [0, 0, 0, a];
            for j in 0..3 {
                let v = x[j] as f32 * (1. - k) + y[j] as f32 * k;
                let value = if high < 130 && matches!(theme.index, 25 | 28) {
                    // Carbon and gold use a near-black base.
                    (high as f32 * 0.33 + low as f32 * 0.05) * [0.95, 0.98, 1.][j]
                } else if high < 130 && theme.index == 26 {
                    low as f32 * 0.68 + (high - low) as f32 * [0.85, 0.09, 0.22][j]
                } else if high < 130 {
                    low as f32 + (high - low) as f32 * (v / 255.).powf(2.) * 0.66
                } else if low > 155 {
                    low as f32 + (high - low) as f32 * v / 255.
                } else {
                    v * (high as f32 / 255.)
                };
                out[j] = value.round() as u8;
            }
            return out;
        }
    }
    let mut target = tint(c, theme.color);
    if theme.step < STEPS {
        // Blend the mapped colors, since interpolating raw RGB before hue
        // normalization can abruptly turn complementary accents gray.
        let from = tint(c, theme.previous);
        let x = theme.step as f32 / STEPS as f32;
        let t = x * x * (3. - 2. * x);
        for j in 0..3 {
            target[j] = (from[j] as f32 + (target[j] as f32 - from[j] as f32) * t).round() as u8;
        }
    }
    target
}
fn tint(c: Ink, color: Option<[u8; 3]>) -> Ink {
    let Some(rgb) = color else { return c };
    let [r, g, b, _] = c;
    if b <= g.saturating_add(5) || b < r / 2 {
        return c;
    }
    let low = r.min(g);
    let high = r.max(b);
    let floor = *rgb.iter().min().unwrap() as f32;
    let range = *rgb.iter().max().unwrap() as f32 - floor;
    if range < 10. {
        let gray = ((r as u16 * 3 + g as u16 * 5 + b as u16 * 2) / 10) as u8;
        return [gray, gray, gray, c[3]];
    }
    let mix = (b as f32 - r as f32) / 190.;
    let mut out = c;
    for j in 0..3 {
        let t = (rgb[j] as f32 - floor) / range;
        let delta = if j == 2 {
            mix * 0.36
        } else if j == 0 {
            -mix * 0.36
        } else {
            mix * 0.12
        };
        out[j] = low + ((high - low) as f32 * (t + delta).clamp(0., 1.)) as u8;
    }
    if high >= 220 && low >= 76 {
        let l = (out[0] as f32 * 0.213 + out[1] as f32 * 0.715 + out[2] as f32 * 0.072).min(162.);
        let k = (162. - l) / (255. - l);
        for v in &mut out[..3] {
            *v = (*v as f32 + (255. - *v as f32) * k).round() as u8;
        }
    } else if high < 100 {
        for v in &mut out[..3] {
            *v = low + ((*v - low) as f32 * 0.62) as u8;
        }
    }
    out
}
pub fn wallpaper_interval() -> std::time::Duration {
    std::time::Duration::from_secs(if THEME.get().live { 5 } else { 30 })
}

// Group by hue instead of averaging opposing neon lights into gray.
// Only a count and weighted RGB sums per bucket are kept.
#[derive(Default)]
struct Tint([[u32; 4]; 12]);
impl Tint {
    fn add(&mut self, [r, g, b]: [u8; 3]) {
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        let saturation = hi - lo;
        if saturation < 14 || hi < 24 {
            return;
        }
        let (r, g, b) = (r as f32, g as f32, b as f32);
        let hue = if hi as f32 == r {
            (g - b) / saturation as f32
        } else if hi as f32 == g {
            2. + (b - r) / saturation as f32
        } else {
            4. + (r - g) / saturation as f32
        };
        let bucket = (hue * 2.).round().rem_euclid(12.) as usize;
        let weight = saturation.min(128) as u32;
        self.0[bucket][0] += weight;
        for (i, c) in [r, g, b].into_iter().enumerate() {
            self.0[bucket][1 + i] += weight * c as u32
        }
    }
    fn dominant(&self) -> Option<[u8; 3]> {
        let i = (0..12).max_by_key(|i| {
            self.0[*i][0] * 2 + self.0[(*i + 11) % 12][0] + self.0[(*i + 1) % 12][0]
        })?;
        let combined: [u32; 4] = std::array::from_fn(|j| {
            self.0[i][j] * 2 + self.0[(i + 11) % 12][j] + self.0[(i + 1) % 12][j]
        });
        (combined[0] >= 100).then(|| std::array::from_fn(|j| (combined[1 + j] / combined[0]) as u8))
    }
}
pub(crate) fn desktop_host(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    if crate::shell::desktop(hwnd) {
        return true;
    }
    let mut name = [0u16; 64];
    let len = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, name.as_mut_ptr(), 64)
    };
    matches!(
        String::from_utf16_lossy(&name[..len as usize]).as_str(),
        "WorkerW" | "WallpaperEngine"
    )
}
// Sample only visible desktop points. Never store a screenshot or poll hidden apps.
pub fn desktop_color() -> Option<[u8; 3]> {
    use std::ptr::null_mut;
    use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
    let area = crate::layer::area();
    let mut tint = Tint::default();
    unsafe {
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return None;
        }
        for y in 1..5 {
            for x in 1..7 {
                let p = POINT {
                    x: area.x + area.w * x / 7,
                    y: area.y + area.h * y / 5,
                };
                let root = GetAncestor(WindowFromPoint(p), GA_ROOT);
                if !desktop_host(root) {
                    continue;
                }
                let [r, g, b, _] = GetPixel(dc, p.x, p.y).to_le_bytes();
                tint.add([r, g, b]);
            }
        }
        ReleaseDC(null_mut(), dc);
    }
    tint.dominant()
}
#[test]
fn fade_has_bounded_cost_and_finishes() {
    use std::time::Duration;
    assert_eq!(fade_step(Duration::ZERO), 0);
    assert_eq!(fade_step(Duration::from_millis(33)), 0);
    assert_eq!(fade_step(Duration::from_millis(167)), 5);
    assert_eq!(fade_step(Duration::from_millis(334)), STEPS);
    assert_eq!(fade_step(Duration::from_secs(60)), STEPS);
}
#[test]
fn preserve_contrast() {
    let mut cfg = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
    cfg.accent = 2;
    select(&cfg, None, None);
    assert_eq!(map([245, 245, 245, 180]), [245, 245, 245, 180]);
    let c = map(crate::draw::PINK);
    assert!(c[0] > c[2]);
    assert_eq!(c[3], 255);
    cfg.accent = 0;
    select(&cfg, None, None);
}

#[test]
fn all_themes_keep_text_legible() {
    use crate::draw::{ICE, LILAC, PALE, PINK, WHITE};
    let mut s = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
    let luma = |c: Ink| {
        let [r, g, b, _] = c.map(|v| {
            let v = v as f32 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        r * 0.2126 + g * 0.7152 + b * 0.0722
    };
    for (i, title) in THEMES.iter().enumerate() {
        s.accent = i as u8;
        select(&s, Some([42, 201, 156]), Some([97, 122, 230]));
        for c in [WHITE, PALE, ICE, LILAC, PINK] {
            let ink = map(c);
            let bg = map([40, 22, 57, 236]);
            assert_eq!(ink[3], 255);
            assert!(
                (luma(ink) + 0.05) / (luma(bg) + 0.05) >= 4.5,
                "{title} {ink:?} / {bg:?}"
            );
        }
    }
    s.accent = 0;
    select(&s, None, None);
}

#[path = "system_cursor.rs"]
pub(crate) mod system_cursor;
pub use system_cursor::CursorSession;

// Cached local cursors are owned by Neon. System roles always use fresh handles.
struct Pointer {
    handle: windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR,
    key: PointerKey,
}
impl Drop for Pointer {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyCursor(self.handle);
        }
    }
}
pub(crate) fn pointer_image(size: i32) -> Option<tiny_skia::Pixmap> {
    use crate::draw::{fill, gradient, line, solid, ICE, LILAC, PINK};
    use tiny_skia::{PathBuilder, Transform};
    let mut image = tiny_skia::Pixmap::new(size as u32, size as u32)?;
    let mut shape = PathBuilder::new();
    shape.move_to(2., 2.);
    for (x, y) in [
        (3., 24.),
        (8.5, 19.),
        (13., 29.),
        (17.5, 27.),
        (13., 17.),
        (21., 17.),
    ] {
        shape.line_to(x, y);
    }
    shape.close();
    let path = shape.finish()?;
    let t = Transform::from_scale(size as f32 / 32., size as f32 / 32.);
    line(&mut image, &path, &solid([12, 7, 23, 255]), 2.8, t);
    fill(
        &mut image,
        &path,
        &gradient(2., 2., 13., 25., &[ICE, LILAC, PINK]),
        t,
    );
    line(&mut image, &path, &solid([255, 255, 255, 230]), 0.8, t);
    Some(image)
}
impl Pointer {
    fn new(key: PointerKey) -> Option<Self> {
        let image = pointer_image(key.size)?;
        Self::from_image(key, &image, 2, 2)
    }
    fn from_image(key: PointerKey, image: &tiny_skia::Pixmap, x: i32, y: i32) -> Option<Self> {
        use windows_sys::Win32::{Graphics::Gdi::DeleteObject, UI::WindowsAndMessaging::*};
        unsafe {
            let icon = crate::layer::icon(image);
            if icon.is_null() {
                return None;
            }
            let mut info: ICONINFO = std::mem::zeroed();
            let ok = GetIconInfo(icon, &mut info);
            DestroyIcon(icon);
            if ok == 0 {
                return None;
            }
            info.fIcon = 0;
            info.xHotspot = ((x * key.size + 16) / 32) as u32;
            info.yHotspot = ((y * key.size + 16) / 32) as u32;
            let handle = CreateIconIndirect(&info);
            DeleteObject(info.hbmMask);
            DeleteObject(info.hbmColor);
            (!handle.is_null()).then(|| Self { handle, key })
        }
    }
}
// Keep the most recent pointer first. Moving back and forth between
// differently scaled monitors must not repeatedly allocate GDI resources.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PointerKey {
    custom: Option<Colors>,
    theme: u8,
    color: Option<[u8; 3]>,
    step: u8,
    size: i32,
}
impl PointerKey {
    fn current(size: i32) -> Self {
        let style = THEME.get();
        Self {
            theme: style.index,
            custom: style.custom,
            color: style.color,
            step: style.step,
            size,
        }
    }
}
#[derive(Default)]
struct PointerCache(Vec<Pointer>);
impl PointerCache {
    fn fetch(&mut self, size: i32) -> Option<&Pointer> {
        let key = PointerKey::current(size);
        // Keep the existing cursor while the cover or wallpaper is fading.
        // Creating 10 native cursor handles per fade would stall mouse input.
        if let Some(i) = self.0.iter().position(|p| {
            p.key == key || (key.step < STEPS && p.key.size == size && p.key.theme == key.theme)
        }) {
            if i > 0 {
                self.0[..=i].rotate_right(1);
            }
        } else {
            let pointer = Pointer::new(key)?;
            self.0.insert(0, pointer);
            self.0.truncate(4);
        }
        self.0.first()
    }
}
fn pointer_size(base: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { 96 } else { dpi.clamp(72, 480) };
    let base = if base <= 0 { 32 } else { base.min(128) };
    ((base * dpi as i32 + 48) / 96).clamp(24, 128)
}
pub fn set_cursor(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        WindowsAndMessaging::*,
    };
    thread_local! {static POINTER:std::cell::RefCell<PointerCache>=const{std::cell::RefCell::new(PointerCache(Vec::new()))};}
    if !THEME.get().cursor {
        return false;
    }
    let size = unsafe {
        pointer_size(
            GetSystemMetricsForDpi(SM_CXCURSOR, 96),
            GetDpiForWindow(hwnd),
        )
    };
    POINTER.with(|cache| {
        let Ok(mut cache) = cache.try_borrow_mut() else {
            return false;
        };
        let Some(p) = cache.fetch(size) else {
            return false;
        };
        unsafe {
            if GetCursor() != p.handle {
                SetCursor(p.handle);
            }
        }
        true
    })
}
#[test]
fn pointer_scales_with_monitor_and_preserves_hotspot() {
    use windows_sys::Win32::{
        Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP},
        UI::WindowsAndMessaging::*,
    };
    for (dpi, size) in [
        (0, 32),
        (96, 32),
        (120, 40),
        (144, 48),
        (168, 56),
        (192, 64),
        (480, 128),
    ] {
        assert_eq!(pointer_size(32, dpi), size);
        let cursor = Pointer::new(PointerKey::current(size)).unwrap();
        unsafe {
            let mut info: ICONINFO = std::mem::zeroed();
            assert_ne!(GetIconInfo(cursor.handle, &mut info), 0);
            let mut bitmap: BITMAP = std::mem::zeroed();
            let read = GetObjectW(
                info.hbmColor,
                std::mem::size_of::<BITMAP>() as i32,
                (&raw mut bitmap).cast(),
            );
            DeleteObject(info.hbmColor);
            DeleteObject(info.hbmMask);
            assert_ne!(read, 0);
            assert_eq!(info.fIcon, 0);
            assert_eq!((bitmap.bmWidth, bitmap.bmHeight), (size, size));
            assert_eq!(info.xHotspot, info.yHotspot);
            assert_eq!(info.xHotspot, (size as f32 / 16.).round() as u32);
        }
    }
}
#[test]
fn pointer_reuses_handles_and_bounds_cache_without_setting_cursor() {
    let original = THEME.get();
    let mut cache = PointerCache::default();
    let a = cache.fetch(32).unwrap().handle;
    let b = cache.fetch(48).unwrap().handle;
    assert_ne!(a, b);
    for _ in 0..1000 {
        assert_eq!(cache.fetch(32).unwrap().handle, a);
        assert_eq!(cache.fetch(48).unwrap().handle, b);
    }
    assert_eq!(cache.0.len(), 2);
    THEME.set(Style {
        index: 3,
        color: Some([10, 220, 40]),
        ..original
    });
    let c = cache.fetch(32).unwrap().handle;
    assert_ne!(a, c);
    for step in 0..STEPS {
        THEME.set(Style {
            step,
            color: Some([255, 80, 40]),
            ..THEME.get()
        });
        assert_eq!(cache.fetch(32).unwrap().handle, c);
    }
    THEME.set(Style {
        step: STEPS,
        ..THEME.get()
    });
    assert_ne!(cache.fetch(32).unwrap().handle, c);
    for size in [40, 56, 64, 96, 128] {
        cache.fetch(size).unwrap();
    }
    assert_eq!(cache.0.len(), 4);
    THEME.set(original);
}
#[test]
fn desktop_hue_resists_gray_and_complementary_lights() {
    let mut tint = Tint::default();
    for _ in 0..20 {
        tint.add([205, 205, 206]);
    }
    assert!(tint.dominant().is_none());
    for _ in 0..6 {
        tint.add([235, 45, 165]);
    }
    for _ in 0..5 {
        tint.add([25, 215, 95]);
    }
    assert_eq!(tint.dominant(), Some([235, 45, 165]));
    let cursor = pointer_image(48).unwrap();
    assert!(cursor.pixel(6, 9).unwrap().alpha() > 200);
    assert_eq!(cursor.pixel(46, 45).unwrap().alpha(), 0);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Colors {
    stops: [[u8; 3]; 3],
    bg: [u8; 3],
    fg: [u8; 3],
}
impl Colors {
    fn from_settings(s: &Settings) -> Self {
        // Neon uses a dark surface. Constrain luminance, keeping the chosen
        // hue, so a light sample from the desktop cannot erase light labels.
        let mut bg = s.theme_surface;
        let luma = |[r, g, b]: [u8; 3]| (54. * r as f32 + 183. * g as f32 + 19. * b as f32) / 256.;
        let l = luma(bg);
        if l > 65. {
            bg = bg.map(|v| (v as f32 * 65. / l).round() as u8);
        }
        let mut fg = s.theme_text;
        let l = luma(fg);
        if l < 195. {
            fg = fg.map(|v| (255. - (255. - v as f32) * 60. / (255. - l)).round() as u8);
        }
        Self {
            bg,
            fg,
            stops: s.theme_colors,
        }
    }
    fn map(self, [r, g, b, a]: Ink) -> Ink {
        use crate::draw::{ICE, LILAC, PALE, PINK, WHITE};
        let raw = [r, g, b, 255];
        let mix = |x: [u8; 3], y: [u8; 3], k: f32| {
            std::array::from_fn(|j| (x[j] as f32 * (1. - k) + y[j] as f32 * k).round() as u8)
        };
        let rgb = match raw {
            WHITE => self.fg,
            PALE => mix(self.fg, self.stops[1], 0.19),
            ICE => self.stops[0],
            LILAC => self.stops[1],
            PINK => self.stops[2],
            [134, 105, 203, _] => mix(self.stops[0], self.stops[1], 0.65),
            [226, 104, 202, _] => mix(self.stops[1], self.stops[2], 0.72),
            _ if b > g.saturating_add(4) && b >= r / 2 => {
                let hi = b.max(r);
                if hi < 132 {
                    if hi <= 36 {
                        self.bg.map(|v| (v as f32 * hi as f32 / 36.).round() as u8)
                    } else {
                        mix(self.bg, self.stops[1], (hi - 36) as f32 / 246.)
                    }
                } else if g > 150 {
                    mix(self.fg, self.stops[1], 0.23)
                } else {
                    mix(
                        self.stops[1],
                        self.stops[2],
                        ((r as f32 - b as f32 + 75.) / 144.).clamp(0., 1.),
                    )
                }
            }
            _ => [r, g, b],
        };
        [rgb[0], rgb[1], rgb[2], a]
    }
}
pub(crate) fn frame_style() -> (bool, u8, bool) {
    let s = THEME.get();
    (s.edge, s.shadow, s.flow)
}
#[test]
fn custom_theme_is_scoped_and_preserves_legibility() {
    use crate::draw::{ICE, LILAC, PINK, WHITE};
    let mut s = Settings::new(Default::default());
    s.theme_override = true;
    s.theme_colors = [[255, 191, 0], [78, 60, 55], [2, 4, 5]];
    s.theme_text = [0; 3];
    s.theme_surface = [255; 3];
    let old = THEME.get();
    preview(&s, || {
        for (c, rgb) in [ICE, LILAC, PINK].into_iter().zip(s.theme_colors) {
            assert_eq!(map(c)[..3], rgb);
        }
        assert!(map(WHITE)[0] >= 195);
        assert!(map([16, 11, 30, 242])[0] <= 65);
        assert_eq!(map([16, 11, 30, 242])[3], 242);
    });
    assert!(old == THEME.get());
}

#[derive(Clone, Copy)]
struct Card {
    color: Option<[u8; 3]>,
    radius: Option<u8>,
    line: u8,
    blur: u8,
    zoom: u8,
    isolated: bool,
}
thread_local! {
    static CUSTOM_STOPS:std::cell::RefCell<Vec<[u8;3]>>=const{std::cell::RefCell::new(Vec::new())};
    static CARD:Cell<Card>=const{Cell::new(Card{color:None,radius:None,line:15,blur:0,zoom:100,isolated:false})};
}
pub(crate) fn with_card<T>(s: &Settings, i: usize, base: bool, paint: impl FnOnce() -> T) -> T {
    struct Restore(Card);
    impl Drop for Restore {
        fn drop(&mut self) {
            CARD.set(self.0)
        }
    }
    let _reset = Restore(CARD.replace(Card {
        color: s.widget_accent[i],
        radius: s.widget_radius[i],
        line: s.widget_line[i],
        blur: s.widget_blur[i],
        zoom: s.widget_zoom[i],
        isolated: base && s.widget_zoom[i] < 100,
    }));
    paint()
}
pub(crate) fn zoom() -> f32 {
    CARD.get().zoom.clamp(80, 100) as f32 / 100.
}
pub(crate) fn isolated() -> bool {
    CARD.get().isolated
}
pub(crate) fn detail() -> (u8, u8, Vec<[u8; 3]>) {
    (
        CARD.get().line,
        CARD.get().blur,
        CUSTOM_STOPS.with_borrow(Clone::clone),
    )
}
pub(crate) fn custom_stops(inks: &[Ink]) -> Option<Vec<tiny_skia::GradientStop>> {
    use crate::draw::{ICE, LILAC, PINK};
    if CARD.get().color.is_some()
        || inks.len() < 2
        || !inks.iter().all(|i| {
            matches!(
                *i,
                ICE | LILAC
                    | PINK
                    | [134, 105, 203, 255]
                    | [226, 104, 202, 255]
                    | [211, 185, 255, 255]
                    | [234, 103, 221, 255]
            )
        })
    {
        return None;
    }
    CUSTOM_STOPS.with_borrow(|v| {
        (v.len() >= 2).then(|| {
            v.iter()
                .enumerate()
                .map(|(i, &[r, g, b])| {
                    tiny_skia::GradientStop::new(
                        i as f32 / (v.len() - 1) as f32,
                        tiny_skia::Color::from_rgba8(r, g, b, 255),
                    )
                })
                .collect()
        })
    })
}
pub(crate) fn stroke() -> u8 {
    CARD.get().line
}
pub(crate) fn gradient_at(u: f32) -> Option<Ink> {
    if CARD.get().color.is_some() {
        return None;
    }
    CUSTOM_STOPS.with_borrow(|v| {
        if v.len() < 2 {
            return None;
        }
        let pos = u.clamp(0., 1.) * (v.len() - 1) as f32;
        let l = pos.floor() as usize;
        let r = (l + 1).min(v.len() - 1);
        let mut c = [255; 4];
        for (i, p) in c[..3].iter_mut().enumerate() {
            *p = (v[l][i] as f32 * (1. - pos.fract()) + v[r][i] as f32 * pos.fract()).round() as u8
        }
        Some(c)
    })
}
#[test]
fn gradient_scope_and_frame_cache() {
    let r = crate::config::Rect::new(0, 0, 412, 154);
    let mut cfg = Settings::new(r);
    let before = gradient_at(0.);
    cfg.gradient = vec![[255, 0, 1], [0, 255, 1], [0, 0, 255]];
    let render = |s: &Settings| {
        preview(s, || {
            with_card(s, 0, false, || crate::draw::card_background(r))
        })
    };
    let a = render(&cfg);
    assert_eq!(before, gradient_at(0.));
    cfg.gradient[1] = [255, 0, 255];
    let b = render(&cfg);
    assert_ne!(a.data(), b.data());
    cfg.widget_line[0] = 0;
    let c = render(&cfg);
    assert_ne!(b.data(), c.data());
    cfg.widget_radius[0] = Some(3);
    assert_ne!(c.data(), render(&cfg).data());
}
