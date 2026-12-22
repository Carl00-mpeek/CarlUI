//! Dock'ta fare: hover büyümesi, isabet testi, bas/bırak, sürükleyerek sıralama
//! ve sabitleme (sıra `config.toml`'a yazılır).

use super::*;

impl Dock {
    // ---- fare ---------------------------------------------------------------

    pub(super) fn animate_item(&self, i: usize, scale: f32, highlight: f32) -> Result<()> {
        let e = &self.entries[i];
        self.motion.scale(&e.icon, scale, 0.5, 42, 0)?;
        self.motion.animate(&e.hl, h!("Opacity"), highlight, 1.0, 35, 0)?;
        Ok(())
    }

    pub(super) fn set_hover(&mut self, idx: Option<usize>) -> Result<()> {
        if idx == self.hovered {
            return Ok(());
        }
        if let Some(old) = self.hovered.filter(|&o| o < self.entries.len()) {
            self.animate_item(old, 1.0, 0.0)?;
        }
        if let Some(new) = idx {
            self.animate_item(new, 1.14, 1.0)?;
        }
        self.hovered = idx;
        Ok(())
    }

    /// Menü (modal) kapandıktan ya da komut öğeleri yeniden kurduktan sonra:
    /// hover'ı imlecin gerçek konumuna göre yeniden kurar. Menü sürerken
    /// WM_MOUSELEAVE kaybolabiliyor, öğeler yeniden kurulunca da `hovered`
    /// sıfırlanıp ikon büyük kalabiliyordu; bu yüzden hepsi tek tek yerine oturur.
    pub fn resync_hover(&mut self) {
        if self.drag.is_some() {
            return;
        }
        let inside = self.cursor_in_region();
        let over = inside
            .then(|| unsafe {
                let mut pt = POINT::default();
                (GetCursorPos(&mut pt).is_ok() && ScreenToClient(self.hwnd, &mut pt).as_bool()).then_some(pt)
            })
            .flatten()
            .and_then(|pt| self.hit(pt.x, pt.y));
        self.mouse_inside = inside;
        self.press = None;
        for i in 0..self.entries.len() {
            if self.entries[i].leaving.is_none() && Some(i) != over {
                let _ = self.animate_item(i, 1.0, 0.0);
            }
        }
        if let Some(i) = over {
            let _ = self.animate_item(i, 1.14, 1.0);
        }
        self.hovered = over;
    }

    pub fn hovered(&self) -> Option<usize> {
        self.hovered.filter(|_| self.drag.is_none())
    }

    /// Basılı tutma/sürükleme sürerken öğe listesi yeniden kurulmamalı (indeksler kayar).
    pub fn is_interacting(&self) -> bool {
        self.press.is_some()
    }

    /// Basma/sürüklemeyi bırakmadan iptal et (bırakma mesajı hiç gelmediyse).
    pub fn cancel_press(&mut self) {
        let Some((i, _, _)) = self.press.take() else { return };
        if let Some(d) = self.drag.take() {
            if let Some(e) = self.entries.get(d.index) {
                let _ = self.motion.scale(&e.slot, 1.0, 0.7, 40, 0);
            }
            // Sürüklenen ikon imlecin bıraktığı yerde kalmasın: herkes eski sırasına döner.
            let _ = self.relayout(true);
        }
        if i < self.entries.len() {
            let _ = self.animate_item(i, 1.0, 0.0);
        }
        if self.hovered == Some(i) {
            self.hovered = None;
        }
    }

    /// Boyuna istemci konumunu dock ortasına göre çevirir.
    pub(super) fn local_a(&self, a: i32) -> f32 {
        a as f32 - self.len / 2.0
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let la = self.local_a(self.along_of(x, y));
        let across = if self.vert() { x } else { y };
        let lc = across as f32 - self.c0();
        if !(0.0..=self.m.h).contains(&lc) || self.slid_away {
            return None;
        }
        self.entries.iter().position(|e| e.leaving.is_none() && (la - e.x).abs() <= self.m.slot / 2.0)
    }

    /// Bir öğenin dock'un iç kenarındaki ekran noktası (etiket/önizleme/menü
    /// konumu için): altta üst kenar, solda sağ kenar, sağda sol kenar.
    pub fn anchor(&self, i: usize) -> (i32, i32) {
        let a = (self.len / 2.0 + self.entries[i].x) as i32;
        let c0 = self.c0() as i32;
        let (wx, wy) = self.wpos;
        match self.side {
            DockPosition::Bottom => (wx + a, wy + c0),
            DockPosition::Left => (wx + c0 + self.m.h as i32, wy + a),
            DockPosition::Right => (wx + c0, wy + a),
        }
    }

    /// Menünün açılacağı nokta ve yönü (glassmenu::run_side için).
    pub fn menu_at(&self, i: usize) -> ((i32, i32), i32) {
        let (x, y) = self.anchor(i);
        let g = (6.0 * self.m.s) as i32;
        match self.side {
            DockPosition::Bottom => ((x, y - g), 0),
            DockPosition::Left => ((x + g, y), 1),
            DockPosition::Right => ((x - g, y), -1),
        }
    }

    /// Tray düğmesinin ekran dikdörtgeni ve dock'un iç kenarı (tray paneli balonu buradan çıkar).
    pub fn tray_button(&self, i: usize) -> (RECT, i32) {
        let (cx, cy) = self.icon_center(i);
        let half = (self.m.icon * 0.62) as i32;
        let r = RECT { left: cx - half, top: cy - half, right: cx + half, bottom: cy + half };
        let (ax, ay) = self.anchor(i);
        (r, if self.vert() { ax } else { ay })
    }

    /// Tray paneli açıkken düğmenin oku aşağı döner: yer boş kalmaz ve
    /// "buraya tıklayınca kapanır" der. Kapanınca yeniden yukarı bakar.
    pub fn set_tray_open(&self, open: bool) {
        if let Some(e) = self.entries.iter().find(|e| e.kind == Kind::Tray && e.leaving.is_none()) {
            let _ = self.motion.animate(&e.slot, h!("RotationAngleInDegrees"), self.tray_angle(open), 0.85, 70, 0);
            if let Some(p) = &e.plate {
                let _ = self.motion.fade(p, h!("Opacity"), if open { 1.0 } else { 0.0 }, 160, 0);
            }
        }
    }

    /// Tray okunun açısı: dock'un iç tarafına (panelin açılacağı yöne) bakar.
    pub(super) fn tray_angle(&self, open: bool) -> f32 {
        let base = match self.side {
            DockPosition::Bottom => 0.0,
            DockPosition::Left => 90.0,
            DockPosition::Right => -90.0,
        };
        if open { base + 180.0 } else { base }
    }

    /// İkonun ekran üzerindeki merkezi (test ve tanı için).
    pub fn icon_center(&self, i: usize) -> (i32, i32) {
        let (x, y) = self.anchor(i);
        let half = (self.m.h / 2.0) as i32;
        match self.side {
            DockPosition::Bottom => (x, y + half),
            DockPosition::Left => (x - half, y),
            DockPosition::Right => (x + half, y),
        }
    }

    pub fn scale(&self) -> f32 {
        self.m.s
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.mouse_inside = true;
        if let Some((i, px, py)) = self.press {
            let draggable = self.entries[i].kind == Kind::App;
            let (a, pa) = (self.along_of(x, y), self.along_of(px, py));
            if self.drag.is_none() && draggable && (a - pa).abs() as f32 > 6.0 * self.m.s {
                let grab = self.local_a(pa) - self.entries[i].x;
                let from = self.visual_apps().iter().position(|&k| k == i).unwrap_or(0);
                self.drag = Some(Drag { index: i, grab, from, at: from });
                // Önceki bırakmanın yaylanması sürüyorsa ikonu imleçten geri çekmesin.
                let _ = self.entries[i].slot.StopAnimation(&self.along_prop());
                let _ = self.motion.scale(&self.entries[i].slot, 1.12, 0.7, 40, 0);
                let _ = self.set_hover(None);
            }
            if self.drag.is_some() {
                let _ = self.drag_to(a);
            }
            return;
        }
        let _ = self.set_hover(self.hit(x, y));
    }

    pub fn mouse_leave(&mut self) {
        self.mouse_inside = false;
        if self.drag.is_none() {
            self.press = None;
            let _ = self.set_hover(None);
        }
    }

    pub fn mouse_down(&mut self, x: i32, y: i32) {
        if let Some(i) = self.hit(x, y) {
            self.press = Some((i, x, y));
            let _ = self.animate_item(i, 0.9, 1.0);
        }
    }

    /// Bırakınca tıklanan öğeyi döndürür (sürükleme değilse).
    pub fn mouse_up(&mut self, gfx: &Gfx, tracker: &Tracker, x: i32, y: i32) -> Option<usize> {
        let (p, _, _) = self.press.take()?;
        let apps = self.visual_apps();
        if let Some(drag) = self.drag.take() {
            let _ = self.motion.scale(&self.entries[drag.index].slot, 1.0, 0.7, 40, 0);
            self.finish_drag(gfx, tracker, drag, &apps);
            return None;
        }
        // Tıklamadan sonra vurgu söner (iz kalmasın); fare kımıldayınca hover yeniden başlar.
        let over = self.hit(x, y) == Some(p);
        let _ = self.animate_item(p, 1.0, 0.0);
        self.hovered = None;
        over.then_some(p)
    }

    // ---- sürükle-bırak ------------------------------------------------------

    /// Görünen (çıkmayan) öğeler ekrandaki sırayla; sürüklenen öğe imlecin altındaki sırada.
    pub(super) fn visual_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.entries.len()).filter(|&i| self.entries[i].leaving.is_none()).collect();
        if let Some(d) = &self.drag {
            let first = order.iter().position(|&i| self.entries[i].group == 1);
            let from = order.iter().position(|&i| i == d.index);
            if let (Some(first), Some(from)) = (first, from) {
                reorder::shift(&mut order, from, first + d.at);
            }
        }
        order
    }

    /// Uygulamalar (sabitlenmişler ve açıklar) ekrandaki sırayla.
    fn visual_apps(&self) -> Vec<usize> {
        self.visual_order().into_iter().filter(|&i| self.entries[i].group == 1).collect()
    }

    /// Dock yeniden kurulurken yenisine verilecek uygulama sırası.
    pub fn app_order(&self) -> Vec<String> {
        self.order.clone()
    }

    /// `a`: imlecin boyuna istemci konumu.
    pub(super) fn drag_to(&mut self, a: i32) -> Result<()> {
        let Some((di, grab, cur)) = self.drag.as_ref().map(|d| (d.index, d.grab, d.at)) else { return Ok(()) };
        let lx = self.local_a(a) - grab;
        self.entries[di].slot.SetOffset(self.pv(lx - self.m.slot / 2.0, 0.0))?;

        let apps = self.visual_apps();
        let Some(&first) = apps.first() else { return Ok(()) };
        let at = reorder::target(lx, self.entries[first].x, self.m.slot, apps.len(), cur);
        // Sıra değişmediyse dizilime dokunma: her fare hareketinde yaylar baştan
        // başlarsa komşular yerinden kıpırdayamaz.
        if at == cur {
            return Ok(());
        }
        if let Some(d) = self.drag.as_mut() {
            d.at = at;
        }
        self.relayout(true)
    }

    /// `apps`: bırakıldığı andaki uygulama sırası.
    pub(super) fn finish_drag(&mut self, gfx: &Gfx, tracker: &Tracker, drag: Drag, apps: &[usize]) {
        let di = drag.index;
        if drag.at != drag.from {
            let mut keys: Vec<String> = apps.iter().map(|&i| self.entries[i].key.clone()).collect();
            let others: Vec<bool> = apps.iter().filter(|&&i| i != di).map(|&i| self.entries[i].pin.is_some()).collect();
            let pin = match self.entries[di].pin.clone() {
                Some(p) => Some(p),
                // Açık uygulama sabitlenmişlerin yanına bırakıldı: sabitlenir.
                None if reorder::pins_at(&others, drag.at) => {
                    let p = self.pin_from_entry(di);
                    self.add_to_active(&p);
                    keys[drag.at] = pin_key(&p);
                    Some(p)
                }
                None => None,
            };
            self.order = keys;
            if let Some(pin) = pin {
                let key = pin_key(&pin);
                let mut pins: Vec<Pinned> = self.cfg.dock.pinned.clone();
                pins.retain(|q| pin_key(q) != key);
                // Çalışma alanı etkinse sıra görünenler arasında: gerçek yere çevir.
                let k = others[..drag.at].iter().filter(|&&p| p).count();
                let at = self.cfg.dock.abs_pin_index(&pins, k);
                pins.insert(at, pin);
                // Yalnızca açık uygulamaların arasında gezdiyse ayar aynı kalır.
                if pins != self.cfg.dock.pinned {
                    self.save_pins(pins);
                }
            }
            carlui_core::info!("dock sırası güncellendi");
        }
        let _ = self.sync(gfx, tracker, true);
    }

    pub(super) fn pin_from_entry(&self, i: usize) -> Pinned {
        let e = &self.entries[i];
        // Açık pencereden: Windows'un seçtiği kısayol (başlatıcı), yardımcı süreç değil.
        if let Some(p) = e.windows.iter().find_map(|&w| crate::apps::pin_for_window(w)) {
            carlui_core::info!("sabitlendi: {} → {}", p.name, p.path);
            return p;
        }
        // Çözücü kısayol bulamadıysa: yardımcı sürecin üst klasöründeki başlatıcı.
        if !e.exe.is_empty() {
            if let Some(mut p) = crate::apps::launcher_for_helper(&e.exe, &crate::apps::start_menu_links()) {
                if p.aumid.is_empty() {
                    p.aumid = e.app.aumid.clone();
                }
                carlui_core::info!("sabitlendi (başlatıcı): {} → {}", p.name, p.path);
                return p;
            }
        }
        let path = if !e.app.aumid.is_empty() && e.exe.is_empty() {
            format!("shell:AppsFolder\\{}", e.app.aumid)
        } else {
            e.exe.clone()
        };
        Pinned { name: e.name.clone(), path, args: String::new(), icon: String::new(), aumid: e.app.aumid.clone(), exe: e.exe.clone() }
    }

    /// Sabitle / sabitlemeyi kaldır (menüden).
    pub fn toggle_pin(&mut self, gfx: &Gfx, tracker: &Tracker, i: usize) {
        let mut pins: Vec<Pinned> = self.cfg.dock.pinned.clone();
        match &self.entries[i].pin {
            Some(p) => {
                let key = pin_key(p);
                pins.retain(|q| pin_key(q) != key);
            }
            None => {
                let p = self.pin_from_entry(i);
                self.add_to_active(&p);
                pins.push(p);
            }
        }
        self.save_pins(pins);
        let _ = self.sync(gfx, tracker, true);
    }

    /// Etkin çalışma alanı varken sabitlenen uygulama o gruba da girer (yoksa kaybolurdu).
    fn add_to_active(&mut self, p: &Pinned) {
        let Some(name) = self.cfg.dock.active().map(|g| g.name.clone()) else { return };
        let key = p.group_key();
        let add = |c: &mut carlui_core::config::Config| {
            if let Some(g) = c.dock.groups.iter_mut().find(|g| g.name == name) {
                if !g.apps.contains(&key) {
                    g.apps.push(key.clone());
                }
            }
        };
        add(&mut self.cfg);
        let _ = carlui_core::config::update(add);
    }

    /// Sabitlenmişleri kaydeder; dosyadaki öbür ayarlara (başka süreçlerin
    /// yazdıklarına) dokunmaz.
    fn save_pins(&mut self, pins: Vec<Pinned>) {
        self.cfg.dock.pinned = pins.clone();
        if carlui_core::config::update(|c| c.dock.pinned = pins).is_none() {
            carlui_core::warn!("sabitlenmişler kaydedilemedi: config.toml okunamadı");
        }
    }
}
