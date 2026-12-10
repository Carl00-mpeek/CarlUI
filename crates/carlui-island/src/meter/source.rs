//! Bu modül "hangi ses dinlenecek?" sorununu çözüyor: medyayı çalan uygulama
//! (Firefox, Spotify…) biliniyorsa yalnızca onun sesi yakalanır (bkz.
//! `app_client.rs`); Discord, oyun ya da bildirim sesi çubuklara hiç ulaşmaz.
//! Uygulama bulunamazsa ya da Windows buna izin vermezse karışık ses dinlenip
//! medyanın payı kadar alınır (bkz. `mix.rs`).

use super::{
    capture::{default_id, Capture},
    mix::{self, Smooth},
    sessions::Sessions,
};
use windows::core::Result;

pub struct Source {
    cap: Capture,
    /// Dinlenmek istenen süreç; `alone` ise gerçekten yalnız o dinleniyor.
    pid: Option<u32>,
    alone: bool,
    sess: Sessions,
    share: Smooth,
    /// Açıldığı sıradaki varsayılan çıkış aygıtı.
    device: Option<String>,
}

/// Dinlenecek süreç. Uygulamanın birden çok sesli süreci olabilir: sesi çıkan
/// seçilir, ama sesi çıkan şimdikinden boş yere vazgeçilmez.
pub fn pick(now: Option<u32>, media: &[(u32, f32)]) -> Option<u32> {
    let loud = media.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let cur = media.iter().filter(|m| Some(m.0) == now).map(|m| m.1).reduce(f32::max);
    if cur.is_some_and(|p| p > 0.0 || loud.1 <= 0.0) { now } else { Some(loud.0) }
}

impl Source {
    /// `app`: medya oturumunun kimliği (GSMTC). COM başlatılmış olmalı.
    pub fn open(app: &str) -> Result<Self> {
        let sess = Sessions::scan(app);
        let pid = pick(None, &sess.media());
        let device = default_id();
        if let Some(cap) = pid.and_then(|p| Capture::app(p).ok()) {
            return Ok(Self { cap, pid, alone: true, sess, share: Smooth::default(), device });
        }
        let cap = Capture::mix()?;
        // Kendi geri döngü oturumumuz da listede olsun diye yeniden taranır.
        Ok(Self { cap, pid, alone: false, sess: Sessions::scan(app), share: Smooth::default(), device })
    }

    /// Ses oturumlarını tazeler; kaynak artık yanlışsa (aygıt ya da süreç
    /// değişti) false döner, yeniden açılmalıdır.
    pub fn refresh(&mut self, app: &str) -> bool {
        self.sess = Sessions::scan(app);
        default_id() == self.device && pick(self.pid, &self.sess.media()) == self.pid
    }

    pub fn rate(&self) -> u32 {
        self.cap.rate
    }

    #[cfg(test)]
    pub fn alone(&self) -> bool {
        self.alone
    }

    /// Son çağrıdan beri gelen örnekleri `f`'e verir.
    pub fn read(&mut self, mut f: impl FnMut(f32)) -> Result<()> {
        if self.alone {
            return self.cap.read(f);
        }
        let l = self.sess.read();
        let g = mix::gain(self.share.update(mix::share(l.media, l.other)), l.volume);
        self.cap.read(|x| f(x * g))
    }
}
