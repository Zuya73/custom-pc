use super::*;

impl App {
    pub(super) fn handle(&mut self, e: Event) {
        if let Event::Key(h, k @ (0x21 | 0x22), _) = e {
            let i = self
                .widgets
                .iter()
                .position(|w| w.hwnd == h)
                .or_else(|| self.extras.index(h));
            if i.is_some_and(|i| self.extras.wheel(&self.cfg, i, k == 0x22)) {
                self.repaint();
                return;
            }
        }
        if let Event::Down(h, p) | Event::RightDown(h, p) = e {
            let right = matches!(e, Event::RightDown(..));
            self.dock.tray_press(h, p, right);
            self.others.each(|d| d.tray_press(h, p, right));
        }
        match e {
            Event::Files(h, _, paths) if self.files.owns(h) => self.files.accept(paths),
            Event::Down(h, p) if self.files.owns(h) => self.files.down(p),
            Event::Click(h, p) if self.files.owns(h) => self.files.click(p, false),
            Event::Menu(h, p) if self.files.owns(h) => self.files.click(p, true),
            Event::Switch(cmd) => {
                if !self.fullscreen_focus
                    && self.cfg.panel_mode == PanelMode::Custom
                    && self.cfg.switcher
                {
                    self.switcher.input(cmd, &self.fonts)
                }
            }
            Event::Shelf(clip) => {
                if !self.fullscreen_focus
                    && (if clip {
                        self.cfg.clipboard_history
                    } else {
                        self.cfg.shortcuts
                    })
                {
                    self.shelf.show(clip, &self.fonts);
                }
            }
            Event::Click(h, p) if self.shelf.owns(h) => self.shelf.click(p),
            Event::Key(h, k, _) if self.shelf.owns(h) => self.shelf.key(k),
            Event::Char(h, c) if self.shelf.owns(h) => self.shelf.character(c),
            Event::Down(h, _) | Event::Menu(h, _) if self.shelf.owns(h) || self.osd.owns(h) => {}
            Event::Click(h, _) if self.osd.owns(h) => {
                self.osd.dismiss();
                self.dock.outputs();
            }
            Event::Click(h, p) if self.extras.click(h, p) => {}
            Event::RightDown(..) => {}
            Event::Files(h, p, f) => self.others.route(h, &mut self.dock).files(h, p, f),
            Event::DockGroup(group) => {
                self.cfg.dock_set = group;
                self.dock.invalidate();
                self.others.each(|d| d.invalidate());
                self.save();
            }
            Event::Clean => self.desktop.toggle_clean(),
            Event::Center => self.center.show(&self.cfg, &self.fonts),
            Event::Char(h, c) if self.center.owns(h) => self.center.character(c as u32),
            Event::Down(h, p) if self.center.owns(h) => self.center.down(p, &self.cfg),
            Event::Click(h, p) if self.center.owns(h) => {
                if self.center.click(p, &mut self.cfg, &self.fonts) {
                    self.apply_settings()
                }
            }
            Event::Key(h, k, _) if self.center.owns(h) => {
                if self.center.key(k, &mut self.cfg, &self.fonts) {
                    self.apply_settings()
                }
            }
            Event::Menu(h, _) if self.center.owns(h) => {}
            Event::Click(h, p) if self.pressed.is_some() => {
                if let Some((i, start)) = self.pressed.take() {
                    if self.widgets[i].hwnd == h
                        && (p.x - start.x).abs() <= 3
                        && (p.y - start.y).abs() <= 3
                    {
                        if i == 2 {
                            let r = self.cfg.panels[i];
                            draw::weather_click(
                                self.cfg.card_point(i, r, (p.x, p.y)).0 * 412 / r.w,
                                self.cfg.card_point(i, r, (p.x, p.y)).1 * 154 / r.h,
                                self.weather.value.as_ref(),
                            );
                        } else {
                            if i == 0 {
                                let r = self.cfg.panels[i];
                                draw::clock_click(
                                    self.cfg.card_point(i, r, (p.x, p.y)).0 * 412 / r.w,
                                    self.cfg.card_point(i, r, (p.x, p.y)).1 * 154 / r.h,
                                );
                            } else {
                                draw::cycle_card(i);
                            }
                        }
                        self.render(i);
                    }
                }
            }
            Event::Click(h, p) => self
                .others
                .route(h, &mut self.dock)
                .click(h, p, &self.fonts),
            Event::Key(h, k, pos) => self.others.route(h, &mut self.dock).key(h, k, pos),
            Event::Char(h, c) => self.others.route(h, &mut self.dock).character(h, c),
            Event::Mode(m) => self.mode(m),
            Event::Launcher => {
                if self.cfg.panel_mode == PanelMode::Custom && !self.fullscreen_focus {
                    self.others
                        .each(|d| d.tray_press(null_mut(), cursor(), false));
                    self.dock.toggle(false, &self.fonts)
                }
            }
            Event::Show => self.show(),
            Event::Resume => {
                crate::motion::invalidate();
                crate::osd::reset_volume_keys();
                self.invalidate_metrics();
                self.weather.resume();
                self.poll_wall = Instant::now();
                self.osd.devices_changed();
                self.guard.sync(null_mut());
                self.handle(Event::Display);
            }
            Event::Display => {
                self.switcher.cancel();
                self.cfg.recover_cards(area(), work_for);
                self.schedule.invalidate();
                for i in 0..self.widgets.len() {
                    self.schedule.mark(i);
                }
                self.extras.repaint();
                self.center.reposition();
                self.dock.invalidate();
                self.refresh_rate = crate::pacing::desktop_hz();
                self.others.rescan();
            }
            Event::Taskbar => {
                crate::health::record(crate::health::Event::ExplorerRestarted);
                self.others.rescan();
                self.tray.add();
                self.guard.sync(null_mut());
                if !self.paused {
                    self.panel_tick();
                }
            }
            Event::Devices => {
                self.usb.changed();
                self.osd.devices_changed();
                let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
                if mask != 0 {
                    for i in 0..26 {
                        let bit = 1 << i;
                        if (mask ^ self.drives) & bit != 0 {
                            let letter = (b'A' + i as u8) as char;
                            let state = if mask & bit != 0 {
                                "Подключён"
                            } else {
                                "Отключён"
                            };
                            self.notify(&format!("{state} диск {letter}"));
                        }
                    }
                    self.drives = mask;
                }
            }
            Event::Down(h, p) => {
                self.drag_origin = Some(p);
                self.pressed = None;
                self.others.route(h, &mut self.dock).down(h, p);
                if let Some(drag) = self.extras.down(h, p, &self.cfg) {
                    self.drag = Some(drag);
                    unsafe {
                        SetCapture(h);
                    }
                    return;
                }
                if let Some(i) = self.widgets.iter().position(|w| w.hwnd == h) {
                    self.pressed = Some((i, p));
                    if !self.cfg.locked[i] {
                        let r = self.cfg.panels[i];
                        self.drag = Some((i, p.x - r.x, p.y - r.y));
                        unsafe {
                            SetCapture(h);
                        }
                    }
                }
            }
            Event::Up => {
                self.pressed = None;
                self.others.each(|d| d.up());
                self.dock.up();
                self.guides.hide();
                if let Some((i, _, _)) = self.drag.take() {
                    let moved = self.drag_origin.take().is_none();
                    unsafe {
                        ReleaseCapture();
                    }
                    if moved
                        && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } >= 0
                        && self.cfg.attach(i, crate::layer::work_for)
                    {
                        self.repaint();
                    }
                    if moved {
                        self.save();
                    }
                }
            }
            Event::Move(p) => {
                self.others.each(|d| d.drag(p));
                self.dock.drag(p);
                if let Some((_, start)) = self.pressed {
                    if (p.x - start.x).abs() <= 3 && (p.y - start.y).abs() <= 3 {
                        return;
                    }
                    self.pressed = None;
                }
                if let Some((i, dx, dy)) = self.drag {
                    if let Some(start) = self.drag_origin {
                        if (p.x - start.x).abs() <= 3 && (p.y - start.y).abs() <= 3 {
                            return;
                        }
                        let separate =
                            self.cfg.magnetic && unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0;
                        if !self.cfg.can_drag(i, separate) {
                            return;
                        }
                        self.drag_origin = None;
                        if self.cfg.detach(i, separate) {
                            self.repaint()
                        }
                    }
                    if i >= 4 {
                        self.extras.drag(i - 4, p, dx, dy, &mut self.cfg);
                        self.extras.place_group(&self.cfg, i, &mut self.widgets);
                        self.guides.update(&self.cfg, i);
                        return;
                    }
                    let r = Rect {
                        x: p.x - dx,
                        y: p.y - dy,
                        ..self.cfg.panels[i]
                    };
                    let r = self.cfg.snap_widget(i, r, work_for(r));
                    if self.cfg.panels[i] != r {
                        self.cfg.panels[i] = r;
                        self.extras.moved(&mut self.cfg, i);
                        self.guides.update(&self.cfg, i);
                        self.extras.place_group(&self.cfg, i, &mut self.widgets);
                    }
                }
            }
            Event::Menu(h, p) => {
                if !self.others.route(h, &mut self.dock).context(h, p) {
                    self.menu(h, p)
                }
            }
        }
    }
    pub(super) fn customize(&mut self, cmd: crate::settings_ui::Command) {
        use crate::settings_ui::Command::*;
        let message = match cmd {
            CheckUpdates | InstallUpdate => {
                if cmd == CheckUpdates {
                    self.updater.check(self.cfg.auto_update);
                } else if self.updater.status.can_install {
                    if let Err(message) = crate::updates::installed() {
                        self.updater.status.message = message.into();
                    } else if !self.save() {
                        self.updater.status.message =
                            "Не удалось сохранить настройки. Обновление отложено.".into();
                    } else {
                        self.updater.install();
                    }
                }
                self.center.update_status(&self.updater.status);
                return;
            }
            ClearNow => {
                self.desktop.toggle_clean();
                return;
            }
            BindGame | BindWallpaper | Unbind => {
                self.profiles.command(cmd, &self.cfg, self.area);
                return;
            }
            Bench => {
                if self.customize.is_some() {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.customize = Some(rx);
                let cfg = self.cfg.clone();
                thread::spawn(move || {
                    let _ = tx.send(crate::bindings::bench(cfg));
                });
                return;
            }
            SaveWindows => self.workspace.save(),
            RestoreWindows => self.workspace.restore(),
            LockArt | FolderThemes => {
                if self.customize.is_some() {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.customize = Some(rx);
                let colors = [draw::ICE, draw::LILAC, draw::PINK].map(crate::palette::map);
                self.center.hide();
                std::thread::spawn(move || {
                    let out = if matches!(cmd, LockArt) {
                        crate::lock_art::choose(colors)
                    } else {
                        crate::folder_theme::choose(colors)
                    };
                    let _ = tx.send(out);
                });
                return;
            }
        };
        self.toast.show(&self.fonts, &message);
    }
}
