//! Sağ tık menüsü ve komutları; olay yoluna gönderme, kapanma ve Win+sayı
//! kısayolu.

use super::*;

impl App {
    pub(super) fn context_menu(&mut self, idx: Option<usize>) {
        self.context_menu_inner(idx);
        // Menü modaldı: fare çıkışı kaybolmuş olabilir, komut öğeleri yeniden
        // kurmuş olabilir. Hover'ı ve "imleç içeride" bayrağını gerçeğe göre kur.
        self.after_modal();
    }

    /// Modal bir menü/işlem bitti: dock'un fare durumunu imlecin gerçek
    /// konumuna göre yeniler ve gerekirse gizleme zamanlayıcısını kurar.
    pub(super) fn after_modal(&mut self) {
        self.dock.resync_hover();
        if self.dock.mouse_inside {
            // Fare çıkışı yeniden izlensin (menü izlemeyi iptal etmiş olabilir).
            track_leave(self.hwnd);
        }
        self.update_hover();
        self.arm_autohide(900);
    }

    pub(super) fn context_menu_inner(&mut self, idx: Option<usize>) {
        self.popup.hide();
        // Yerlerin kendi menüleri var (bkz. dock/places.rs).
        match idx.map(|i| (i, self.dock.entries[i].kind)) {
            Some((i, Kind::Trash)) => {
                self.dock.trash_menu(i);
                self.arm_autohide(900);
                return;
            }
            Some((i, Kind::Folder)) => {
                if self.dock.entries[i].key == dock::quick::KEY {
                    self.dock.quick_menu(i);
                    // Eklenen öğe yığının simgesinde hemen görünsün.
                    let _ = self.dock.sync(&self.gfx, &self.tracker, true);
                } else {
                    self.dock.stack_menu(i);
                }
                self.arm_autohide(900);
                return;
            }
            _ => {}
        }
        let (at, side) = match idx {
            Some(i) => self.dock.menu_at(i),
            None => {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                // Boş yere sağ tık: imlecin hizasında, dock'un iç kenarında.
                let ((x, y), side) = self.dock.menu_at(0);
                (if side == 0 { (pt.x, y) } else { (x, pt.y) }, side)
            }
        };
        self.dock.menu_open = true;
        let pids = idx.map(|i| procs::pids(&self.dock.entries[i])).unwrap_or_default();
        let jump = idx.filter(|&i| self.dock.entries[i].kind == Kind::App).map(|i| jumplist::load(&self.dock.entries[i])).unwrap_or_default().into_iter().filter(|g| g.title.is_empty() || self.dock.cfg.dock.menu_lists).collect::<Vec<_>>();
        let cmd = menu::show(self.hwnd, &self.dock.cfg.dock, idx.map(|i| &self.dock.entries[i]), procs::suspended(&pids), &jump, self.live.as_ref().is_some_and(|l| l.snowy()), at, side);
        self.dock.menu_open = false;
        if let menu::Cmd::Jump(n) = cmd {
            if let Some(it) = jump.iter().flat_map(|g| &g.items).nth(n) {
                info!("uygulama görevi: {}", it.title);
                it.run();
            }
        }
        self.run_cmd(cmd, idx, &pids);
        self.arm_autohide(900);
    }

    pub(super) fn run_cmd(&mut self, cmd: menu::Cmd, idx: Option<usize>, pids: &[u32]) {
        let name = idx.map(|i| self.dock.entries[i].name.clone()).unwrap_or_default();
        match (cmd, idx) {
            (menu::Cmd::TaskManager, _) => procs::task_manager(pids.first().copied()),
            (menu::Cmd::Suspend, Some(_)) => procs::suspend(pids, &name),
            (menu::Cmd::Resume, Some(_)) => procs::resume(pids, &name),
            (menu::Cmd::Kill, Some(_)) => procs::kill(pids, &name),
            (menu::Cmd::NewWindow, Some(i)) => self.dock.launch(i),
            (menu::Cmd::TogglePin, Some(i)) => {
                self.dock.toggle_pin(&self.gfx, &self.tracker, i);
                self.update_span();
            }
            (menu::Cmd::CloseWindow | menu::Cmd::CloseAll, Some(i)) => {
                for &w in &self.dock.entries[i].windows {
                    tracker::close(w);
                }
            }
            (menu::Cmd::AddQuick, Some(i)) => {
                let e = &self.dock.entries[i];
                // Sabitlenmişte kendi yolu (.lnk/exe/AppsFolder), değilse AUMID ya da exe.
                let exe = if e.exe.is_empty() { e.app.exe.clone() } else { e.exe.clone() };
                let mut targets = Vec::new();
                if let Some(p) = &e.pin {
                    targets.push(p.path.clone());
                }
                if !e.app.aumid.is_empty() {
                    targets.push(format!("shell:AppsFolder\\{}", e.app.aumid));
                }
                targets.push(exe);
                let target = targets.join(" | ");
                if targets.iter().any(|t| dock::quick::add(t)) {
                    let _ = self.dock.sync(&self.gfx, &self.tracker, true);
                } else {
                    carlui_core::warn!("hızlı erişime eklenemedi: {target}");
                }
            }
            (menu::Cmd::Plow, _) => {
                if let Some(l) = self.live.as_mut() {
                    l.call_plow();
                }
            }
            (menu::Cmd::Group(n), _) => {
                let name = if n == 0 { String::new() } else { self.dock.cfg.dock.groups.get(n - 1).map(|g| g.name.clone()).unwrap_or_default() };
                info!("çalışma alanı: {}", if name.is_empty() { "Tümü" } else { &name });
                self.dock.cfg.dock.active_group = name.clone();
                config::update(|c| c.dock.active_group = name);
                let _ = self.dock.sync(&self.gfx, &self.tracker, true);
                self.update_span();
            }
            (menu::Cmd::InGroup(g), Some(i)) => {
                let Some(key) = self.dock.entries[i].pin.as_ref().map(|p| p.group_key()) else { return };
                let toggle = |c: &mut config::Config| {
                    if let Some(gr) = c.dock.groups.get_mut(g) {
                        if let Some(at) = gr.apps.iter().position(|k| *k == key) {
                            gr.apps.remove(at);
                        } else {
                            gr.apps.push(key.clone());
                        }
                    }
                };
                // Ayar dosyasındaki güncel gruplara uygula, sonra belleğe al.
                if let Some(c) = config::update(toggle) {
                    self.dock.cfg.dock.groups = c.dock.groups;
                } else {
                    toggle(&mut self.dock.cfg);
                }
                let _ = self.dock.sync(&self.gfx, &self.tracker, true);
                self.update_span();
            }
            (menu::Cmd::OpenGroup, _) => {
                // Penceresi olmayan sabitlenmişleri sırayla başlat.
                let idle: Vec<usize> = self.dock.entries.iter().enumerate().filter(|(_, e)| e.pin.is_some() && e.windows.is_empty()).map(|(i, _)| i).collect();
                info!("çalışma alanı: {} uygulama açılıyor", idle.len());
                for i in idle {
                    self.dock.launch(i);
                }
            }
            (menu::Cmd::Settings, _) => procs::settings(),
            (menu::Cmd::RestoreTaskbar, _) => {
                config::update(|c| c.general.hide_taskbar = false);
                self.quit();
            }
            (menu::Cmd::Quit, _) => self.quit(),
            _ => {}
        }
    }

    /// Test: `dock-cmd {name, cmd}` — menüyü açmadan bir uygulamaya komut uygular.
    pub(super) fn cmd_event(&mut self, data: &serde_json::Value) {
        let s = |k: &str| data.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_lowercase();
        let (name, cmd) = (s("name"), s("cmd"));
        let Some(i) = self.dock.entries.iter().position(|e| e.name.to_lowercase().contains(&name)) else { return };
        let cmd = match cmd.as_str() {
            "suspend" => menu::Cmd::Suspend,
            "resume" => menu::Cmd::Resume,
            "kill" => menu::Cmd::Kill,
            "taskmgr" => menu::Cmd::TaskManager,
            _ => return,
        };
        let pids = procs::pids(&self.dock.entries[i]);
        self.run_cmd(cmd, Some(i), &pids);
    }

    /// Olay yoluna gönderir (kum havuzunda yol yok: sessizce atlanır).
    pub(super) fn send_bus(&self, ev: &Event) {
        if let Some(b) = self.bus.as_ref() {
            b.send(ev);
        }
    }

    pub(super) fn quit(&self) {
        if let Some(bus) = self.bus.as_ref().filter(|b| b.is_connected()) {
            bus.send(&Event::Custom { name: "quit".into(), data: Default::default() });
        } else {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    pub(super) fn win_key(&mut self, n: usize) {
        let apps: Vec<usize> = (0..self.dock.entries.len()).filter(|&i| self.dock.entries[i].kind == Kind::App).collect();
        if let Some(&i) = apps.get(n.saturating_sub(1)) {
            self.dock.activate(i, unsafe { GetForegroundWindow() });
        }
    }
}
