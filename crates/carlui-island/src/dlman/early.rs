//! "İndir"e basılmadan başlayan indirme (IDM gibi): kart açıkken dosya tür
//! klasörüne arka planda iner; kartta, listede ve hapta görünmez. Karar gelince
//! "İndir" işi listeye alır, "Sonra indir" listeye duraklatılmış koyar,
//! "İptal" işi durdurup inen her şeyi siler.

use super::*;
use std::path::Path;

impl App {
    /// Teklif gelince bekleyen iş olarak başlatır; kimliğini döndürür.
    pub(crate) fn dl_early(&mut self, url: String, headers: String, name: String) -> u64 {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let job = Arc::new(Job::new(id, url, headers, name, None, None));
        job.pending.store(true, Ordering::Relaxed);
        info!("indirme karar beklerken arka planda başladı: {}", job.url);
        self.dl_add(job);
        id
    }

    /// "İndir" ya da "Farklı kaydet": bekleyen işi listeye alır; iş yoksa `false`.
    pub(crate) fn dl_adopt(&mut self, id: u64, dest: Option<PathBuf>) -> bool {
        let Some(j) = find(id).filter(|j| j.pending.load(Ordering::Relaxed)) else { return false };
        if let Some(p) = dest {
            if let Ok(mut m) = j.moveto.lock() {
                if m.1 {
                    // Dosya çoktan indi: taşıma (başka sürücüyse kopyalama) arkada yapılır.
                    let j = j.clone();
                    std::thread::spawn(move || place(&j, &p));
                } else {
                    m.0 = Some(p);
                }
            }
        }
        j.pending.store(false, Ordering::Relaxed);
        info!("arka planda inen indirme onaylandı: {} ({} bayt inmişti)", j.url, j.got());
        // Çoktan bittiyse "İndirme bitti" penceresi şimdi açılır.
        self.dl_tick();
        true
    }

    /// Arka planda başlayan iş, sunucu dosya yerine sayfa gönderdiği için mi
    /// düştü? (Tarayıcının çerezleri ve onayıyla inebilir: ona geri verilir.)
    pub(crate) fn dl_refused(&self, id: u64) -> bool {
        find(id).is_some_and(|j| j.state.load(Ordering::Relaxed) == FAILED && j.error.lock().is_ok_and(|e| carlui_dl::page::refused(&e)))
    }

    /// "Tarayıcıya bırak" ya da "İptal": iş durur, inen dosya silinir.
    pub(crate) fn dl_discard(&mut self, id: u64) {
        let Some(j) = find(id) else { return };
        j.discard.store(true, Ordering::Relaxed);
        j.hidden.store(true, Ordering::Relaxed);
        j.pending.store(false, Ordering::Relaxed);
        j.ctl.cancel.store(true, Ordering::Relaxed);
        self.dl_tick();
    }
}

/// Bitince iş parçacığından: dosya asıl adını aldı; sonradan "Farklı kaydet"
/// seçildiyse oraya taşınır. Kilit, karttaki seçimle yarışmasın diye tutulur.
pub(super) fn settle(j: &Job, dest: PathBuf) {
    let Ok(mut m) = j.moveto.lock() else { return set_path(j, dest) };
    m.1 = true;
    let dest = match m.0.take() {
        Some(p) => relocate(&dest, &p),
        None => dest,
    };
    set_path(j, dest);
}

/// Kart kapandıktan sonra (bitmiş dosya için) seçilen yere taşır.
fn place(j: &Job, to: &Path) {
    let Ok(_m) = j.moveto.lock() else { return };
    if let Some(from) = j.path.lock().ok().and_then(|p| p.clone()) {
        set_path(j, relocate(&from, to));
    }
}

fn set_path(j: &Job, dest: PathBuf) {
    if let Ok(mut n) = j.name.lock() {
        *n = dest.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    }
    if let Ok(mut g) = j.path.lock() {
        *g = Some(dest);
    }
}

/// Taşır; olmazsa (başka sürücü) kopyalayıp siler. Başaramazsa eski yerinde kalır.
pub(super) fn relocate(from: &Path, to: &Path) -> PathBuf {
    if from == to {
        return to.to_path_buf();
    }
    // "Farklı kaydet" üzerine yazmayı zaten sordu.
    let _ = std::fs::remove_file(to);
    if std::fs::rename(from, to).is_ok() || (std::fs::copy(from, to).is_ok() && std::fs::remove_file(from).is_ok()) {
        return to.to_path_buf();
    }
    carlui_core::warn!("indirilen dosya {} konumuna taşınamadı", to.display());
    from.to_path_buf()
}

/// Karttaki ayar düğmesi: bu indirmenin bağlantı sayısını hemen değiştirir.
pub fn set_conns(id: u64, n: usize) {
    if let Some(j) = find(id) {
        j.ctl.set_conns(n);
    }
}
