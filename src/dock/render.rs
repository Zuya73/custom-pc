use super::*;
// Convert only dirty surfaces. Keep animation-only frames on the existing DIB
// and transfer 100% images directly without allocating or resampling.
pub(crate) fn fit_image(img: Pixmap, r: Rect) -> Pixmap {
    if img.width() == r.w as u32 && img.height() == r.h as u32 {
        return img;
    }
    let mut dst = Pixmap::new(r.w as u32, r.h as u32).unwrap();
    let t = Transform::from_scale(
        r.w as f32 / img.width() as f32,
        r.h as f32 / img.height() as f32,
    );
    let paint = PixmapPaint {
        quality: tiny_skia::FilterQuality::Bicubic,
        ..Default::default()
    };
    dst.draw_pixmap(0, 0, img.as_ref(), &paint, t, None);
    dst
}
pub(super) fn part(dst: &mut Pixmap, src: &Pixmap, x: i32) {
    dst.draw_pixmap(
        x,
        0,
        src.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    )
}
// Keep the transparent tray separate from the opaque wallpaper strip. A hover
// must never composite over the previous frame or rebuild the weather bitmap.
pub(super) struct Backdrop {
    pub(super) base: Pixmap,
    pub(super) tray: Option<(Option<usize>, bool, Pixmap)>,
}
impl Backdrop {
    pub(super) fn compose(
        &mut self,
        x: i32,
        fonts: &Fonts,
        hit: Option<Hit>,
        progress: f32,
        language: &str,
        expanded: bool,
    ) -> Pixmap {
        let mut frame = self.base.clone();
        let hover = match hit {
            Some(Hit::Tray(i)) => Some(i),
            _ => None,
        };
        if hover.is_some() && progress < 1. {
            let tray = art::tray(fonts, hover, progress, language, expanded);
            part(&mut frame, &tray, x);
        } else {
            if self
                .tray
                .as_ref()
                .is_none_or(|(last, open, _)| *last != hover || *open != expanded)
            {
                self.tray = Some((
                    hover,
                    expanded,
                    art::tray(fonts, hover, 1., language, expanded),
                ));
            }
            if let Some((_, _, tray)) = &self.tray {
                part(&mut frame, tray, x);
            }
        }
        frame
    }
}
pub(super) fn menu_opacity(from: f32, open: bool, progress: f32) -> f32 {
    if open {
        from + (1. - from) * progress
    } else {
        from * (1. - progress)
    }
}
impl Dock {
    fn label(&self, h: Hit) -> Option<&str> {
        match h {
            Hit::Weather => self.weather.as_ref().map(art::WeatherChip::title),
            Hit::Shelf(true) => Some("Избранное · приложения и папки"),
            Hit::Shelf(false) => Some("Второй ряд · перетащите значок сюда"),
            Hit::Dock(0) => Some("Пуск"),
            Hit::Dock(1) => Some("Поиск приложений"),
            Hit::Dock(i) => self.apps.list().get(i - 2).map(|a| a.name.as_str()),
            Hit::Tray(i) => Some(
                [
                    "Скрытые значки",
                    "Сеть и Bluetooth",
                    "Громкость · колесо ±2%",
                    "Уведомления",
                    "Календарь",
                    "Сменить раскладку",
                ][i],
            ),
        }
    }
    pub(super) fn paint_menu(&mut self, fonts: &Fonts) {
        let mut r = self.layout.menu();
        let progress = if (self.opening || self.closing)
            && self.effects
            && crate::motion::animations_enabled()
        {
            let distance = if self.open {
                1. - self.menu_from
            } else {
                self.menu_from
            };
            crate::motion::fraction(
                self.changed.elapsed().as_secs_f32() / (0.18 * distance.max(0.25)),
            )
        } else {
            1.
        };
        let amount = menu_opacity(self.menu_from, self.open, progress);
        self.menu_amount = amount;
        if self.closing && progress >= 1. {
            self.glass.hide();
            self.menu.hide();
            self.closing = false;
            return;
        }
        if progress >= 1. {
            self.opening = false
        }
        r.y += ((1. - amount) * self.layout.px(10) as f32) as i32;
        let alpha = (amount * 255.).max(1.) as u8;
        if self.menu_dirty && self.open {
            self.launcher.acrylic = self.acrylic && self.glass.available();
            let img = self.launcher.draw(fonts, self.apps.list(), self.menu_mouse);
            self.menu.upload(r, &fit_image(img, r), alpha);
            self.menu_dirty = false;
        } else {
            self.menu.present(r, alpha);
        }
        self.menu.place(r, HWND_TOPMOST);
        self.glass.show(
            self.menu.hwnd,
            r,
            self.acrylic && self.open && !self.opening,
        );
    }
    fn paint_bar(&mut self, fonts: &Fonts, progress: f32) -> Pixmap {
        let l = self.layout;
        let backdrop = self.backdrop.get_or_insert_with(|| Backdrop {
            base: {
                let mut bg = art::background(
                    l.logical_width,
                    fonts,
                    self.weather.as_ref(),
                    self.hover == Some(Hit::Weather),
                );
                if l.geo.thermal(l.logical_width) {
                    part(&mut bg, &art::thermal(fonts, self.thermal), l.tray - 88);
                }
                bg
            },
            tray: None,
        });
        let mut bg = backdrop.compose(
            l.tray,
            fonts,
            self.hover,
            progress,
            &self.language,
            self.expanded,
        );
        let d = art::dock(
            fonts,
            &self.apps.list()[..l.count],
            &mut self.motion,
            self.open,
        );
        part(&mut bg, &d, l.dock);
        for favorite in [true, false] {
            if let Some(x) = l.tab(favorite) {
                art::side_button(
                    &mut bg,
                    x as f32 + 17.,
                    24.,
                    favorite,
                    self.hover == Some(Hit::Shelf(favorite)) || self.deck.mode() == Some(favorite),
                );
            }
        }
        if self.motion.subdued > 0. {
            bg.fill_rect(
                tiny_skia::Rect::from_xywh(0., 0., l.logical_width as f32, 48.).unwrap(),
                &draw::solid([10, 8, 19, (self.motion.subdued * 75.) as u8]),
                Transform::identity(),
                None,
            );
        }
        bg
    }
    pub fn animate(&mut self, fonts: &Fonts) -> bool {
        self.flyout.effects = self.effects;
        if !self.enabled {
            if !self.flyout.visible() {
                return false;
            }
            let area = work_for(screen());
            return self
                .flyout
                .animate(fonts, Rect::new(area.x, area.bottom(), area.w, 0));
        }

        if let Some((start, from, to)) = self.slide {
            let t = if self.effects && crate::motion::animations_enabled() {
                crate::motion::fraction(start.elapsed().as_secs_f32() / 0.18)
            } else {
                1.
            };
            let x = to + ((from - to) as f32 * (1. - t)).round() as i32;
            self.dirty |= self.layout.dock != x;
            self.layout.dock = x;
            if t >= 1. {
                self.slide = None;
            }
        }
        let p = cursor();
        let h = if self.preview.tracks(p, self.layout.bar) {
            self.hover
        } else {
            self.layout.hit(p)
        };
        if h != self.hover {
            if (h == Some(Hit::Weather)) != (self.hover == Some(Hit::Weather)) {
                self.backdrop = None;
            }
            self.hover = h;
            self.hov_time = Instant::now();
            self.shown_tip = false;
            self.preview.hide();
            self.tip.hide();
            self.dirty = true;
        }
        if self.open {
            let r = bounds(self.menu.hwnd).unwrap_or_else(|| self.layout.menu());
            let mouse = (p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < r.bottom())
                .then(|| menu_point(r, p));
            if mouse != self.menu_mouse {
                self.menu_dirty |= self.launcher.hover_changed(self.menu_mouse, mouse);
                self.menu_mouse = mouse;
            }
        }
        let k = (self.hov_time.elapsed().as_secs_f32() / 0.14).min(1.);
        let animate = self.effects && crate::motion::animations_enabled();
        self.motion.set_effects(animate);
        let near = p.x >= self.layout.bar.x
            && p.x < self.layout.bar.right()
            && p.y >= self.layout.bar.y - self.layout.px(16)
            && p.y < self.layout.bar.bottom();
        let pointer = if animate && matches!(h, Some(Hit::Dock(_))) {
            Some(
                ((p.x - self.layout.bar.x) * self.layout.logical_width / self.layout.bar.w
                    - self.layout.dock) as f32,
            )
        } else {
            None
        };
        let subdued =
            self.maximized && !near && !self.open && !self.flyout.visible() && !self.expanded;
        let light = self.motion.lighting(pointer, subdued, animate);
        let menu_animating = self.open
            && self
                .launcher
                .animate(self.menu_mouse, animate && self.geo.zoom);
        self.menu_dirty |= menu_animating;
        let tracking =
            self.motion
                .activity(&self.apps.list()[..self.layout.count], self.open, animate);
        let moving = self.motion.advance(
            if let Some(Hit::Dock(i)) = h {
                Some(i)
            } else {
                None
            },
            self.layout.count,
            animate,
        ) || tracking
            || light
            || (matches!(h, Some(Hit::Tray(_))) && k < 1. && animate);
        let r = self.layout.bar;
        let tray_fading = self.overflow.animate(fonts, r, h == Some(Hit::Tray(0)));
        if self.expanded != self.overflow.visible() {
            self.expanded = self.overflow.visible();
            self.dirty = true
        }
        if self.dirty || moving {
            let b = self.paint_bar(fonts, if moving { 1. - (1. - k).powi(3) } else { 1. });
            if let Some(frame) = self.raster.update(b, r) {
                if !self.bar.upload(r, frame, 255) {
                    self.hide();
                    return false;
                }
            }
            self.dirty = moving;
        }
        let host = self.host;
        if self.overflow.failed() {
            self.notify("Значок недоступен · открой трей повторно");
        }
        if !host.is_null() {
            self.bar.above_taskbar(host, r);
        }
        if self.opening || self.closing || (self.open && self.menu_dirty) {
            self.paint_menu(fonts)
        }
        let animating = self.flyout.animate(fonts, r);
        let deck_visible = self.deck.visible();
        self.deck.animate(p, fonts);
        if deck_visible != self.deck.visible() {
            self.dirty = true
        }
        let flight = self
            .flight
            .step(self.apps.list(), r, self.geo.launch && animate);
        if !self.open
            && self.grab.is_none()
            && !self.overflow.visible()
            && !self.flyout.visible()
            && !self.shown_tip
            && !self.deck.visible()
            && self.hov_time.elapsed().as_millis() > 440
        {
            if let Some(label) = h.and_then(|hit| self.label(hit)) {
                let label = label.to_owned();
                if let Some(Hit::Dock(i)) = h {
                    if let Some(app) = i.checked_sub(2).and_then(|i| self.apps.list().get(i)) {
                        if self.preview.show(app, p.x, r, fonts, animate) {
                            self.shown_tip = true;
                        }
                    }
                }
                if !self.shown_tip {
                    let img = art::tip(fonts, &label);
                    let w = self.layout.px(img.width() as i32);
                    let tip = Rect::new(
                        (p.x - w / 2).clamp(r.x, r.right() - w),
                        r.y - self.layout.px(42),
                        w,
                        self.layout.px(36),
                    );
                    let fade = animate;
                    self.tip
                        .upload(tip, &fit_image(img, tip), if fade { 24 } else { 255 });
                    if fade {
                        self.tip.start_fade();
                    }
                    self.tip.place(tip, HWND_TOPMOST);
                    self.shown_tip = true;
                }
            }
        }
        let preview_fade = self.preview.animate(fonts, p);
        let tip_fade = self.tip.fade();
        menu_animating
            || flight
            || preview_fade
            || tip_fade
            || tray_fading
            || animating
            || moving
            || self.slide.is_some()
            || self.opening
            || self.closing
    }
}
