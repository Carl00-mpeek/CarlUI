//! Bu modül tarayıcı eklentisinden gelen indirme tekliflerine adanın nasıl
//! karar verdirdiğini çözüyor: teklif sıraya girer, ada "İndirme bilgisi"
//! kartını gösterir (bkz. `island/offer.rs`). Tarayıcıdaki indirme çoktan
//! iptal edilmiştir ve kart karar verilene dek bekler: "İndir" CarlUI'nın
//! indirme yöneticisini başlatır, "Sonra indir" işi listeye duraklatılmış
//! koyar, "İptal" hiçbir şey indirmez. Tam ekrandayken kart gizli sırada bekler. Karar
//! beklenirken dosya arka planda iner (bkz. `dlman::early`); reddedilirse silinir.

use crate::{bridge::Choice, *};

impl App {
    pub(crate) fn offers_arrived(&mut self) {
        if let Some(page) = bridge::take_stream() {
            self.stream_note(&page);
        }
        let before = self.offers.len();
        for mut o in bridge::take_offers() {
            o.fill();
            // IDM gibi: karar beklerken dosya arka planda inmeye başlar.
            if self.cfg.download.early {
                o.job = self.dl_early(o.url.clone(), o.headers.clone(), o.name.clone());
            }
            self.offers.push_back(o);
        }
        if self.offers.len() > before {
            self.offer_unfold();
        }
        // Sunucudan arkadan gelen ad ve boyut.
        self.offers.iter_mut().for_each(|o| {
            o.fill();
        });
        self.offer_folder_update();
        self.refresh(true);
    }

    /// Akışla oynatılan video (YouTube, Reels): dosya adresi yok, şimdilik indirilemez.
    fn stream_note(&mut self, page: &str) {
        info!("akışla oynatılan video indirilmek istendi: {page}");
        let title = t!("Bu video akışla oynatılıyor, şimdilik indirilemiyor", "This video is streamed and can't be downloaded yet");
        self.push_note(Note { app: t!("İndirmeler", "Downloads").into(), title: title.into(), body: page.into(), ..Default::default() });
    }

    /// Karttaki klasör satırı: öndeki dosyanın ineceği (tür) klasör.
    fn offer_folder_update(&mut self) {
        let sort = self.cfg.download.sort;
        if let Some(d) = self.offers.front().and_then(|o| crate::dlman::folder_for(&o.name, sort)) {
            self.offer_folder = d.display().to_string();
        }
    }

    /// Kart düğmeleri: 0 İndir, 1 Sonra indir (listeye duraklatılmış girer), 2 İptal.
    pub(crate) fn offer_choice(&mut self, b: u8) {
        let Some(mut o) = self.offers.pop_front() else { return };
        match b {
            0 | 1 if self.dl_refused(o.job) => {
                info!("sunucu CarlUI'ya dosya yerine sayfa gönderdi; indirme tarayıcıya bırakıldı: {}", o.name);
                o.answer(Choice::Browser);
                self.dl_discard(o.job);
            }
            0 | 1 => {
                o.answer(Choice::CarlUI);
                let id = if self.dl_adopt(o.job, None) { o.job } else { self.dl_start_with(o.url.clone(), o.headers.clone(), Some(o.name.clone()), None) };
                if b == 1 {
                    info!("indirme sonraya bırakıldı: {}", o.name);
                    self.dl_toggle(id);
                }
            }
            _ => {
                info!("indirme iptal edildi: {}", o.name);
                o.answer(Choice::Cancel);
                self.dl_discard(o.job);
            }
        }
        if !self.offers.is_empty() {
            self.offer_unfold();
        }
        self.offer_folder_update();
        self.refresh(true);
    }
}
