//! Adanın indirme kumandası: başlat, duraklat/sürdür, iptal, bitince haber
//! ver; İndirmeler uygulamasından gelen komutlar.

use super::{
    keep,
    run::{run, Opts, CANCEL, PAUSE},
    *,
};
use carlui_dl::{
    cmd::Cmd,
    store::{Item, State},
};

impl App {
    fn dl_opts(&self) -> Opts {
        Opts { conns: self.cfg.download.connections.clamp(1, 64) as usize, sort: self.cfg.download.sort, base: self.cfg.download.base() }
    }

    pub(crate) fn dl_start(&mut self, url: String) {
        self.dl_start_with(url, String::new(), None, None);
    }

    pub(crate) fn dl_start_with(&mut self, url: String, headers: String, name: Option<String>, dest: Option<PathBuf>) -> u64 {
        let name = dest.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).or(name).unwrap_or_else(|| name_from_url(&url));
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let job = Arc::new(Job::new(id, url, headers, name, dest, None));
        info!("indirme başladı: {}", job.url);
        self.dl_add(job);
        id
    }

    /// Geçmişteki bir kaydı (duraklatılmış, yarıda kalmış) aynı yere sürdürür.
    fn dl_start_item(&mut self, it: Item) {
        let target = (!it.path.is_empty()).then(|| PathBuf::from(&it.path));
        let job = Arc::new(Job::new(it.id, it.url, String::new(), it.name, None, target));
        job.ctl.got.store(it.got, Ordering::Relaxed);
        job.ctl.total.store(it.total, Ordering::Relaxed);
        info!("indirme sürdürülüyor: {}", job.url);
        self.dl_add(job);
    }

    pub(super) fn dl_add(&mut self, job: Arc<Job>) {
        if let Ok(mut v) = JOBS.lock() {
            v.push(job.clone());
        }
        self.dl_spawn(job);
        keep::save();
    }

    /// İşi ayrı iş parçacığında çalıştırır (ilk başlatma ve sürdürme).
    fn dl_spawn(&mut self, job: Arc<Job>) {
        let hwnd = self.island.hwnd.0 as isize;
        let o = self.dl_opts();
        std::thread::Builder::new()
            .name("download".into())
            .spawn(move || {
                let r = run(&job, o);
                let mut state = match &r {
                    Ok(()) => DONE,
                    Err(e) if e == CANCEL => CANCELLED,
                    Err(e) if e == PAUSE => PAUSED,
                    Err(e) => {
                        if let Ok(mut g) = job.error.lock() {
                            *g = e.clone();
                        }
                        FAILED
                    }
                };
                if state != DONE && job.cancelling() {
                    // İptal, bağlantılar kapanırken başka bir sonla yarıştı: yarım dosya kalmasın.
                    if state != CANCELLED {
                        keep::drop_part(&keep::item(&job));
                    }
                    state = CANCELLED;
                } else if matches!(state, PAUSED | FAILED) && job.again.load(Ordering::Relaxed) {
                    // Duraklarken "Sürdür" denmişti: zamanlayıcı yeniden başlatır.
                    state = PAUSED;
                }
                job.ctl.speed.store(0f64.to_bits(), Ordering::Relaxed);
                job.state.store(state, Ordering::Relaxed);
                unsafe {
                    let _ = PostMessageW(HWND(hwnd as _), WM_TIMER, WPARAM(TIMER_DL), LPARAM(0));
                }
            })
            .ok();
        unsafe {
            SetTimer(self.island.hwnd, TIMER_DL, 1000, None);
        }
        self.refresh(true);
    }

    /// Duraklat ya da sürdür (adadaki düğme).
    pub(crate) fn dl_toggle(&mut self, id: u64) {
        let Some(j) = find(id) else { return };
        match j.state.load(Ordering::Relaxed) {
            RUNNING if !j.paused() => {
                info!("indirme duraklatıldı: {}", j.url);
                j.ctl.pause.store(true, Ordering::Relaxed);
                self.refresh(true);
            }
            PAUSED => {
                info!("indirme sürdürülüyor: {} ({} bayt sonrası)", j.url, j.got());
                j.again.store(false, Ordering::Relaxed);
                j.ctl.pause.store(false, Ordering::Relaxed);
                j.state.store(RUNNING, Ordering::Relaxed);
                self.dl_spawn(j);
            }
            // Duraklatma isteği verildi, bağlantılar henüz kapanmadı (yavaş sunucuda
            // sürebilir): beklemeden sürdürülür. Hâlâ açık bağlantılar devam eder;
            // hepsi kapanmışsa iş parçacığı çıkınca yeniden başlatılır.
            RUNNING => {
                info!("indirme duraklarken sürdürüldü: {}", j.url);
                j.again.store(true, Ordering::Relaxed);
                j.ctl.pause.store(false, Ordering::Relaxed);
                self.refresh(true);
            }
            _ => {}
        }
        keep::save();
    }

    /// Tek indirmeyi iptal eder; yarım dosya silinir.
    pub(crate) fn dl_cancel_one(&mut self, id: u64) {
        let Some(j) = find(id) else { return };
        j.ctl.cancel.store(true, Ordering::Relaxed);
        j.again.store(false, Ordering::Relaxed);
        if j.state.load(Ordering::Relaxed) == PAUSED {
            // Çalışan iş parçacığı yok: yarım dosyayı burada sil.
            keep::drop_part(&keep::item(&j));
            j.state.store(CANCELLED, Ordering::Relaxed);
            self.dl_tick();
        } else {
            // Bağlantılar arkada kapanır (yavaş sunucuda birkaç saniye sürebilir);
            // satır hemen kalkar, iş parçacığı çıkınca yarım dosya silinir.
            info!("indirme iptal ediliyor: {}", j.url);
            keep::save();
            self.refresh(true);
        }
    }

    /// Süren indirmeleri iptal eder (arama: "indirmeyi iptal et").
    pub(crate) fn dl_cancel(&mut self) {
        for j in live() {
            self.dl_cancel_one(j.id);
        }
    }

    pub(crate) fn dl_tick(&mut self) {
        // Duraklarken "Sürdür" denen ve duraklamış olarak çıkan işler.
        for j in jobs() {
            if j.state.load(Ordering::Relaxed) == PAUSED && !j.paused() && !j.cancelling() && j.again.swap(false, Ordering::Relaxed) {
                info!("indirme sürdürülüyor: {} ({} bayt sonrası)", j.url, j.got());
                j.state.store(RUNNING, Ordering::Relaxed);
                self.dl_spawn(j);
            }
        }
        let finished: Vec<Arc<Job>> = {
            let Ok(mut v) = JOBS.lock() else { return };
            let (done, keep): (Vec<_>, Vec<_>) = v.drain(..).partition(|j| !j.pending.load(Ordering::Relaxed) && matches!(j.state.load(Ordering::Relaxed), DONE | FAILED | CANCELLED));
            *v = keep;
            done
        };
        for j in finished {
            if j.hidden.load(Ordering::Relaxed) {
                if j.discard.load(Ordering::Relaxed) {
                    // Kart reddedildi: inen ne varsa silinir.
                    let it = keep::item(&j);
                    match j.state.load(Ordering::Relaxed) {
                        DONE => {
                            let _ = std::fs::remove_file(&it.path);
                        }
                        _ => keep::drop_part(&it),
                    }
                }
                keep::remove(j.id);
                continue;
            }
            let it = keep::item(&j);
            keep::upsert(it.clone());
            let name = j.name();
            match j.state.load(Ordering::Relaxed) {
                DONE => {
                    info!("indirme bitti: {name} ({} bayt)", j.got());
                    self.dl_done(&it);
                }
                FAILED => {
                    carlui_core::warn!("indirme başarısız: {} — {}", j.url, it.error);
                    self.push_note(Note { app: t!("İndirmeler", "Downloads").into(), title: t!("İndirilemedi", "Download failed").into(), body: format!("{name} · {}", it.error), ..Default::default() });
                }
                _ => info!("indirme iptal edildi: {name}"),
            }
        }
        keep::save();
        unsafe {
            if running().is_empty() && crate::bridge::browser().is_empty() {
                let _ = KillTimer(self.island.hwnd, TIMER_DL);
            } else {
                // Tarayıcı bildirmeyi bırakınca hap da bir tık sonra kapansın.
                SetTimer(self.island.hwnd, TIMER_DL, 1000, None);
            }
        }
        if running().is_empty() && crate::bridge::browser().is_empty() {
            self.dl_open = false;
        }
        if matches!(self.island.view, View::Clock | View::Media | View::Date | View::Hidden | View::Hub | View::Offer | View::Download) {
            self.refresh(true);
        }
    }

    /// Bitti: "Aç / Klasörü aç" penceresi; kapalıysa, tam ekrandaysa ya da
    /// açılamazsa ada bildirimi.
    fn dl_done(&mut self, it: &Item) {
        if self.cfg.download.done_window && !self.fullscreen && !it.path.is_empty() {
            let exe = carlui_core::paths::sibling_exe("carlui-downloads.exe");
            match std::process::Command::new(exe).arg("--done").arg(&it.path).spawn() {
                Ok(_) => return,
                Err(e) => carlui_core::warn!("indirme penceresi açılamadı: {e}"),
            }
        }
        self.push_note(Note {
            app: t!("İndirmeler", "Downloads").into(),
            title: t!("İndirme tamamlandı", "Download complete").into(),
            body: format!("{} · {}", it.name, carlui_sys::bytes(it.got as f64)),
            file: (!it.path.is_empty()).then(|| it.path.clone()),
            ..Default::default()
        });
    }

    /// İndirmeler uygulamasından gelen komut.
    pub(crate) fn dl_command(&mut self, data: &serde_json::Value) {
        let Some(cmd) = Cmd::from_json(data) else { return };
        match cmd {
            Cmd::Add(url) => self.dl_start(url),
            Cmd::Pause(id) => {
                if find(id).is_some_and(|j| !j.paused() && j.state.load(Ordering::Relaxed) == RUNNING) {
                    self.dl_toggle(id);
                }
            }
            Cmd::Resume(id) | Cmd::Retry(id) => match find(id) {
                Some(j) if j.state.load(Ordering::Relaxed) == PAUSED => self.dl_toggle(id),
                Some(_) => {}
                None => match keep::get(id) {
                    Some(it) if it.state == State::Done => self.dl_start(it.url),
                    Some(it) => self.dl_start_item(it),
                    None => {}
                },
            },
            Cmd::Cancel(id) => match find(id) {
                Some(_) => self.dl_cancel_one(id),
                None => {
                    if let Some(mut it) = keep::get(id).filter(|i| i.state.live()) {
                        keep::drop_part(&it);
                        it.state = State::Cancelled;
                        keep::upsert(it);
                    }
                }
            },
            Cmd::Remove(id) => {
                if let Some(j) = find(id) {
                    j.hidden.store(true, Ordering::Relaxed);
                    self.dl_cancel_one(id);
                }
                if let Some(it) = keep::remove(id) {
                    keep::drop_part(&it);
                }
            }
            Cmd::Clear => keep::clear().iter().for_each(keep::drop_part),
        }
        keep::save();
    }

    /// Açılışta: kimlik sayacı ve geçmiş (yarıda kalanlar duraklatılmış görünür).
    pub(crate) fn dl_restore(&mut self) {
        let paused = keep::load();
        if !paused.is_empty() {
            info!("{} yarım indirme duraklatılmış olarak listede", paused.len());
        }
        keep::save();
    }
}
