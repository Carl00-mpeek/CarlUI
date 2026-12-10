//! Yanıt verilmeyen indirme kartı bir süre sonra yukarı doğru küçülür; ada
//! saate döner, yanında indirme simgesi kalır. Simgeye basınca kart yeniden
//! açılır ve indirme o an başlatılabilir (arka planda inmeye devam eder).

use crate::*;

/// Kartın kendi kendine küçülme zamanlayıcısı.
pub(crate) const TIMER_OFFER_FOLD: usize = 23;
/// Kart bu kadar yanıtsız kalırsa küçülür (kullanıcı işine dönebilsin).
const FOLD_MS: u32 = 5_000;

impl App {
    /// Kart göründü (yeni teklif ya da simgeden yeniden açıldı): süreyi baştan say.
    pub(crate) fn offer_unfold(&mut self) {
        self.offer_folded = false;
        unsafe {
            SetTimer(self.island.hwnd, TIMER_OFFER_FOLD, FOLD_MS, None);
        }
    }

    /// Süre doldu: fare kartın üstündeyse bekler, değilse kart küçülür.
    pub(crate) fn offer_fold_tick(&mut self) {
        if self.offers.is_empty() {
            unsafe {
                let _ = KillTimer(self.island.hwnd, TIMER_OFFER_FOLD);
            }
            return;
        }
        if self.island.view == View::Offer && self.island_hovered() {
            return;
        }
        unsafe {
            let _ = KillTimer(self.island.hwnd, TIMER_OFFER_FOLD);
        }
        self.offer_folded = true;
        self.refresh(false);
    }

    /// Küçülmüş, karar bekleyen bir kart var.
    pub(crate) fn offer_waiting(&self) -> bool {
        self.offer_folded && !self.offers.is_empty()
    }

    /// Haptaki simge için özet: süren indirme yoksa bekleyen kartın adı.
    pub(crate) fn dl_mini(&self) -> Option<dlman::Mini> {
        dlman::mini(&self.cfg.download).or_else(|| {
            let o = self.offers.front().filter(|_| self.offer_folded)?;
            Some(dlman::Mini { text: o.name.clone(), ..Default::default() })
        })
    }

    fn island_hovered(&self) -> bool {
        let mut p = POINT::default();
        let mut r = RECT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
            let _ = GetWindowRect(self.island.hwnd, &mut r);
        }
        let (x, y, k) = (p.x - r.left, p.y - r.top, self.island.pill_rect());
        x >= k.left && x < k.right && y >= k.top && y < k.bottom
    }
}
