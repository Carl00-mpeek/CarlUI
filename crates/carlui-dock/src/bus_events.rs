//! Dock'un dış olaylara tepkisi: durum dökümü, veriyolu olayları ve ayar
//! değişikliği.

use super::*;

impl App {
    /// Test/tanı: dock'un o anki durumunu JSON olarak yazar.
    pub(super) fn dump_state(&self) {
        let entries: Vec<serde_json::Value> = self
            .dock
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let (x, y) = self.dock.icon_center(i);
                let jump: Vec<String> = if e.kind == Kind::App { jumplist::load(e).iter().flat_map(|g| g.items.iter().map(move |it| format!("{} › {}", g.title, it.title))).collect() } else { Vec::new() };
                serde_json::json!({
                    "key": e.key, "name": e.name, "group": e.group, "kind": format!("{:?}", e.kind),
                    "windows": e.windows.len(), "pinned": e.pin.is_some(), "x": x, "y": y,
                    "jump": jump, "jump_ids": if e.kind == Kind::App { jumplist::debug_ids(e) } else { Vec::new() },
                })
            })
            .collect();
        let state = serde_json::json!({
            "entries": entries,
            "tracked": self.tracker.windows.iter().map(|w| format!("{} {} {}", carlui_core::win::class_name(w.hwnd), tracker::title(w.hwnd), w.app.key())).collect::<Vec<_>>(),
            "slid_away": self.dock.slid_away,
            "behavior": format!("{:?}", self.dock.behavior()),
            "suppressed": self.dock.is_suppressed(),
            "popup": format!("{:?}", self.popup.mode),
            "popup_key": self.popup.key,
            "popup_windows": self.popup.windows.len(),
            "popup_inside": self.popup.mouse_inside,
            "dock_inside": self.dock.mouse_inside,
            "battery_inside": self.battery.as_ref().is_some_and(|b| b.mouse_inside),
            "dock_hovered": self.dock.hovered(),
            "rehooks": input::REHOOKS.load(std::sync::atomic::Ordering::SeqCst),
            "input": self.input.is_some(),
            "menu_accent": format!("{:?} {:06x?}", self.dock.cfg.dock.menu_accent, self.dock.cfg.dock.menu_accent_color(carlui_ui::glassmenu::accent)),
        });
        let file = match screens::child() {
            Some(n) => format!("dock-state-screen{n}.json"),
            None => "dock-state.json".into(),
        };
        let path = paths::log_dir().join("..").join(file);
        let _ = std::fs::write(path, serde_json::to_vec_pretty(&state).unwrap_or_default());
    }

    /// Olay yolundan gelip bekleyen her şeyi sırayla işler.
    pub(super) fn drain_events(&mut self) {
        let events: Vec<Event> = self.inbox.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        for ev in events {
            self.handle_event(ev);
        }
    }

    /// Dosyada değişen ayar bekliyorsa uygular.
    pub(super) fn take_config(&mut self) {
        // Sürükleme sürerken dock baştan kurulursa sürükleme yarıda kalır: bırakınca bak.
        if self.dock.is_interacting() && !self.press_lost() {
            unsafe {
                SetTimer(self.hwnd, TIMER_PENDING, PENDING_RETRY_MS, None);
            }
            return;
        }
        let cfg = self.pending_cfg.lock().ok().and_then(|mut p| p.take());
        if let Some(mut cfg) = cfg {
            // Bekleyen kopya, dock'un az önce yazdığı sıradan eski olabilir: dosyanın son hâli geçerli.
            if let Some(mut now) = config::load_checked() {
                sandbox::tweak(&mut now);
                cfg = now;
            }
            self.apply_config(cfg);
        }
    }

    pub(super) fn handle_event(&mut self, ev: Event) {
        match ev {
            Event::Shutdown => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            Event::Fullscreen { active, exclusive, monitor } => {
                // Win tuşu yalnızca özel tam ekran oyunda Windows'a bırakılır.
                input::set_exclusive(active && exclusive);
                // Windows görev çubuğu gibi: yalnızca kendi monitöründeki tam ekranda gizlen.
                let active = active && carlui_core::win::fullscreen_here(self.hwnd, &monitor);
                if active {
                    // Bekleyen uyanış iptal: süre dolmadan oyuna geri dönüldü.
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_FS_RESUME);
                    }
                    if self.fullscreen {
                        return;
                    }
                    self.fullscreen = true;
                    input::set_fullscreen(true);
                    self.watch_locations();
                    // Win menüsünden dock'a tıklayınca odak oyuna döner ve tam ekran yeniden
                    // gelir: tıklama/sağ tık menüsü bitmeden dock'u gizleme.
                    self.hide_for_fullscreen();
                } else if self.fullscreen {
                    // Odak olayları yatışınca (FS_RESUME_MS) wake_from_fullscreen uyandırır.
                    unsafe {
                        SetTimer(self.hwnd, TIMER_FS_RESUME, FS_RESUME_MS, None);
                    }
                }
            }
            Event::ShowDesktop => self.dock.reassert(),
            Event::ExplorerRestarted => self.dock.reassert(),
            Event::Custom { name, data } if name == "tray-state" => {
                let open = data.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
                self.tray_open = open;
                // Eski tray "chevron" göndermez: açık olması yeter.
                let chevron = data.get("chevron").and_then(|v| v.as_bool()).unwrap_or(open);
                self.dock.set_tray_open(chevron);
                if !open {
                    self.arm_autohide(900);
                }
            }
            Event::Custom { name, .. } if name == "dock-dump" => self.dump_state(),
            // Adadan kapak rengi: çalan uygulamanın noktaları o renge geçer.
            Event::Custom { name, data } if name == "media-tint" => {
                let app = data.get("app").and_then(|v| v.as_str()).map(str::to_string);
                let rgb = data.get("rgb").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.as_u64().unwrap_or(255).min(255) as u8).collect::<Vec<_>>());
                let tint = app.zip(rgb.filter(|c| c.len() == 3)).map(|(a, c)| (a, (c[0], c[1], c[2])));
                // Görev çubuğu görünümünde ses simgesi de bu renge geçer (Soloist
                // gibi dock'ta simgesi olmayan çalarlarda renk görünen tek yer).
                self.dock.set_tint(tint);
                let _ = self.dock.update_dots(self.tracker.foreground);
                self.dock.status_tick(&self.gfx);
            }
            // Adadan Spotify'ın karıştır/döngü durumu: açık önizleme yerinde güncellenir.
            Event::Custom { name, data } if name == "media-extras" => {
                if crate::media::set_island(&data) {
                    self.media_changed();
                }
            }
            // Adadan hayvan tepkisi sinyali (bildirim/müzik; içerik taşımaz).
            Event::Custom { name, data } if name.starts_with("pet-") => {
                if let Some(l) = self.live.as_mut() {
                    l.pet_signal(&name, &data);
                }
            }
            // Test: çark dock imleçte, tıklama bekleyen kipte açılır.
            Event::Custom { name, data } if name == "dock-radial" => {
                let at = data.get("x").and_then(|x| x.as_i64()).zip(data.get("y").and_then(|y| y.as_i64())).map(|(x, y)| (x as i32, y as i32));
                self.toggle_radial(true, at)
            }
            Event::Custom { name, data } if name == "dock-cmd" => self.cmd_event(&data),
            // Test: klasör yığınını (anahtarıyla, ör. "downloads") açar.
            Event::Custom { name, data } if name == "dock-stack" => {
                let key = data.get("key").and_then(|v| v.as_str()).unwrap_or("downloads");
                if let Some(i) = self.dock.entries.iter().position(|e| e.kind == Kind::Folder && (e.key == key || e.key.contains(key))) {
                    self.dock.stack_menu(i);
                }
            }
            // Test: enjekte edilen Win tuşu kancada yok sayıldığı için akor bus ile de tetiklenebilir.
            Event::Custom { name, .. } if name == "dock-convert" => procs::converter(),
            Event::Custom { name, .. } if name == "dock-stall-input" => {
                if let Some(i) = &self.input {
                    i.stall_once();
                }
            }
            _ => {}
        }
    }

    pub(super) fn apply_config(&mut self, cfg: Config) {
        // Dock'un kendi yazdığı değişiklik (sıralama/sabitleme) zaten uygulanmış durumda.
        if cfg == self.dock.cfg {
            return;
        }
        // Yalnızca dock'u ilgilendirmeyen bölümler (imleç, ada, bildirim, saat,
        // oyun, istatistik) değiştiyse baştan kurma; dock titremesin.
        let old = &self.dock.cfg;
        let mut mine = cfg.clone();
        mine.cursor = old.cursor.clone();
        mine.island = old.island.clone();
        mine.notify = old.notify.clone();
        mine.clock = old.clock.clone();
        mine.game = old.game.clone();
        mine.stats = old.stats.clone();
        if mine == *old {
            self.dock.cfg = cfg;
            return;
        }
        // Yalnızca pil sekmesi açılıp kapandıysa dock'u baştan kurma.
        mine.dock.battery_tab = old.dock.battery_tab;
        mine.dock.battery_hidden = old.dock.battery_hidden.clone();
        if mine == *old {
            self.dock.cfg = cfg;
            self.sync_battery();
            return;
        }
        // Yalnızca canlı dock değiştiyse dock'u baştan kurma; yalnızca onu yenile.
        mine.dock.live = old.dock.live.clone();
        if mine == *old {
            self.dock.cfg = cfg;
            self.rebuild_live();
            self.sync_battery();
            // Kar oyunu fare kancası ister: kanca hiç kurulmamışsa şimdi kurulsun.
            if self.input.is_none() && self.live.is_some() {
                self.start_input();
            }
            return;
        }
        // Ek ekran dock'u: seçenek kapandıysa ya da monitörü yoksa kapan.
        if screens::child().is_some() && (!cfg.dock.other_screens || screens::monitor().is_none()) {
            info!("ek ekran dock'u kapanıyor");
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            return;
        }
        if cfg.dock.other_screens && !self.dock.cfg.dock.other_screens {
            screens::spawn(true);
        }
        self.tracker.set_monitor(screens::filter(cfg.dock.other_screens));
        self.popup.hide();
        if let Some(r) = self.radial.as_mut() {
            r.hide(self.hwnd);
        }
        // Canlı dock eski camın görsellerine bağlı: dock'tan önce bırakılır.
        self.live = None;
        match Dock::new(&self.gfx, self.hwnd, &self.target, &cfg, &self.tracker, screens::rect(), self.dock.app_order()) {
            Ok(mut d) => {
                d.set_suppressed(self.fullscreen);
                self.dock = d;
                self.rebuild_live();
                if let Ok(p) = Popup::new(&self.gfx, self.popup.hwnd, &self.dock.theme, self.dock.scale()) {
                    self.popup = p;
                }
                // Tema/ölçek değişmiş olabilir: sekme yeniden kurulur.
                self.battery = None;
                self.sync_battery();
                self.start_input();
                self.arm_autohide(1500);
                info!("dock yeni ayarlarla yeniden kuruldu");
            }
            Err(e) => carlui_core::error!("dock yeniden kurulamadı: {e}"),
        }
    }
}
