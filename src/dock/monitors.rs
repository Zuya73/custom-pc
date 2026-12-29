use super::*;
#[derive(Default)]
pub struct Others {
    effects: bool,
    geo: Geometry,
    pub(super) bars: Vec<Dock>,
    check: Option<Instant>,
}
impl Others {
    pub fn configure(&mut self, cfg: &crate::config::Settings) {
        self.geo = Geometry::from_cfg(cfg);
        self.effects = cfg.dock_effects;
    }
    pub fn sync(&mut self, active: bool, acrylic: bool, weather: Option<&Forecast>) {
        if !active {
            self.bars.clear();
            self.check = None;
            return;
        }
        if self
            .check
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(300))
        {
            self.check = Some(Instant::now());
            let mut hosts = vec![];
            let mut h = null_mut();
            loop {
                h = unsafe { FindWindowExW(null_mut(), h, w!("Shell_SecondaryTrayWnd"), null()) };
                if h.is_null() || hosts.contains(&h) {
                    break;
                }
                hosts.push(h);
                if !self.bars.iter().any(|d| d.host == h) {
                    let mut d = Dock::for_monitor(true);
                    d.host = h;
                    self.bars.push(d)
                }
            }
            // Creating windows may reorder the top-level list during enumeration.
            self.bars.retain(|d| {
                hosts.contains(&d.host)
                    || unsafe {
                        let mut name = [0u16; 64];
                        let n = GetClassNameW(d.host, name.as_mut_ptr(), 64);
                        n > 0
                            && name[..n as usize]
                                .iter()
                                .copied()
                                .eq("Shell_SecondaryTrayWnd".encode_utf16())
                    }
            });
        }
        for d in &mut self.bars {
            d.effects = self.effects;
            d.geo = self.geo;
            d.acrylic = acrylic;
            d.tick_on(d.host, weather);
        }
    }
    pub fn rescan(&mut self) {
        self.check = None;
    }
    pub fn has_active(&self) -> bool {
        self.bars.iter().any(|d| d.enabled)
    }
    pub fn route<'a>(&'a mut self, h: HWND, primary: &'a mut Dock) -> &'a mut Dock {
        self.bars
            .iter_mut()
            .find(|d| {
                d.is_bar(h)
                    || d.is_menu(h)
                    || d.flyout.owns(h)
                    || d.overflow.owns(h)
                    || d.preview.owns(h)
                    || d.deck.owns(h)
            })
            .unwrap_or(primary)
    }
    pub fn each(&mut self, mut f: impl FnMut(&mut Dock)) {
        for d in &mut self.bars {
            f(d)
        }
    }
    pub fn animate(&mut self, fonts: &Fonts) -> bool {
        let mut result = false;
        self.each(|d| result |= d.animate(fonts));
        result
    }
}
