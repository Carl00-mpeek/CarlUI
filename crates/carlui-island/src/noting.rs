//! Bildirim sırası: gösterme, kaçanlar ve teslim.

use super::*;

impl App {
    pub(super) fn show_next_note(&mut self) {
        unsafe {
            let _ = KillTimer(self.island.hwnd, TIMER_NOTE);
        }
        self.note = self.pending.pop_front();
        self.note_open = false;
        if self.note.is_some() {
            self.expanded = false;
            self.date = false;
            unsafe {
                SetTimer(self.island.hwnd, TIMER_NOTE, self.cfg.notify.duration_ms.clamp(1500, 15000), None);
            }
        }
        // Bildirimden bildirime geçerken de içerik yenilensin.
        self.refresh(true);
    }

    /// Oyun bitti: oyundayken gelen bildirimleri göster. Çoksa önce bir özet,
    /// ardından son üçü.
    pub(super) fn show_missed(&mut self) {
        if self.fullscreen || self.missed.is_empty() {
            return;
        }
        let all: Vec<Note> = self.missed.drain(..).collect();
        if all.len() > 3 {
            let mut apps: Vec<&str> = Vec::new();
            for n in &all {
                if !n.app.is_empty() && !apps.contains(&n.app.as_str()) {
                    apps.push(&n.app);
                }
            }
            let body = apps.iter().take(4).copied().collect::<Vec<_>>().join(", ");
            let summary = Note { app: "CarlUI".into(), aumid: String::new(), title: t!(format!("Oyundayken {} bildirim geldi", all.len()), format!("{} notifications arrived while gaming", all.len())), body, ..Default::default() };
            self.pending.push_back(summary);
        }
        let skip = all.len().saturating_sub(3);
        self.pending.extend(all.into_iter().skip(skip));
        info!("oyun bitti: {} bildirim gösteriliyor", self.pending.len());
        if self.note.is_none() && !self.spot.open && !self.clip.open {
            self.show_next_note();
        }
    }

    pub(super) fn push_note(&mut self, n: Note) {
        if !self.cfg.notify.enabled || self.cfg.notify.is_blocked(&n.app, &n.aumid) {
            return;
        }
        self.deliver(n, false);
    }

    /// `own`: kullanıcının kendi kurduğu hatırlatma, alarm ya da sayaç. Bildirim
    /// ayarlarıyla susturulmaz, oyundayken her zaman saklanır; sesini çağıran çalar.
    pub(crate) fn deliver(&mut self, n: Note, own: bool) {
        let key = format!("{}|{}", n.title, n.body);
        self.recent.retain(|(_, t)| t.elapsed() < Duration::from_secs(8));
        if !own && self.recent.iter().any(|(k, _)| *k == key) {
            return;
        }
        self.recent.push_back((key, Instant::now()));
        if self.fullscreen {
            // Oyun bölünmesin: sakla, çıkınca göster.
            if own || self.cfg.game.hold_notes {
                info!("bildirim oyun bitince gösterilecek: {} — {}", n.app, n.title);
                self.missed.push_back(n);
                while self.missed.len() > MISSED_MAX {
                    self.missed.pop_front();
                }
            }
            return;
        }
        if self.dnd && !own {
            info!("bildirim sessizce saklandı (rahatsız etme): {}", n.app);
            self.archive(n);
            self.refresh(true);
            return;
        }
        info!("bildirim: {} — {}", n.app, n.title);
        // Dock'taki hayvan adaya baksın: yalnızca olay adı, içerik yok.
        self.bus.send(&pet_signal::note());
        if !own && self.cfg.notify.sound == NotifySound::File {
            timing::play_file(&self.cfg.notify.sound_file);
        }
        self.pending.push_back(n);
        // Arama açıkken bildirimler sıraya girer, kapanınca gösterilir.
        if self.note.is_none() && !self.spot.open && !self.clip.open {
            self.show_next_note();
        }
    }
}
