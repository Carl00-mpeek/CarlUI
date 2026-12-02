//! 2FA kodunu (TOTP) otomatik girme. Ayrı bir kısayol yok: e-posta kodu için
//! kurulmuş "kod kutusu" yolu kullanılır.
//! - Tarayıcı: eklenti sayfada tek kullanımlık kod kutusu görünce `MailCode`
//!   sorar. Sayfanın adresine (`autofill::body_matches`, oltalamaya karşı sıkı
//!   eşleme) uyan kayıtta 2FA anahtarı varsa o anki kod hemen döner; Gmail'e
//!   bakılmaz. Kutunun yanında "Vault: 123456" çıkar, basınca yazılır (kasa
//!   kilitliyken basıldıysa kilit açılınca kendiliğinden).
//! - Masaüstü uygulaması: ada, "Vault" düğmesiyle girişten sonra ya da başlığı
//!   kod isteyen pencerede `AppMailCode` sorar; uygulamaya `app://` ile bağlı
//!   kayıtta 2FA anahtarı varsa düğme "Kod 123456" olur, basınca kod
//!   odaktaki kutuya klavye girdisi olarak (SendInput) yazılır.
//!
//! Kod panoya hiç konmaz. Aynı sitede birden çok 2FA'lı hesap varsa az önce
//! giriş bilgisi verilen kayıt seçilir; o da yoksa kod verilmez (yanlış
//! hesabın kodu yazılmasın).

use super::*;
use carlui_vault::autofill;
use std::time::Duration;

/// Giriş bilgisi verilen kayıt bu kadar süre "az önce doldurulan" sayılır
/// (2FA ekranı genelde hemen ardından gelir).
pub(super) const FILLED_TTL: Duration = Duration::from_secs(10 * 60);

impl App {
    /// Giriş bilgisi verilen kaydı not eder (2FA kodu hangi hesaptan verilecek).
    pub(super) fn note_filled(&mut self, id: &str) {
        self.filled = Some((id.to_string(), Instant::now()));
    }

    /// `matches` ile seçilen kayıtlardan 2FA kodu (kasa açık olmalı). Uygun
    /// kayıt yoksa ya da hangisi olduğu belirsizse `None`.
    pub(super) fn totp_code(&self, matches: impl Fn(&Body) -> bool) -> Option<Reply> {
        let v = self.vault.as_ref().filter(|v| v.is_open())?;
        let mut found = Vec::new();
        for it in v.items() {
            // Kayıt geçici olarak çözülür; `Body` düşerken bellekten silinir.
            let Ok(body) = v.decrypt(&it.id) else { continue };
            if !matches(&body) {
                continue;
            }
            if let Some((_, t)) = autofill::totp_of(&body) {
                found.push((it.id.as_str(), it.meta.name.as_str(), t));
            }
        }
        let ids: Vec<&str> = found.iter().map(|(id, _, _)| *id).collect();
        let last = self.filled.as_ref().filter(|(_, at)| at.elapsed() < FILLED_TTL).map(|(id, _)| id.as_str());
        let id = autofill::pick_totp(&ids, last)?;
        let (_, name, t) = found.iter().find(|(i, _, _)| *i == id)?;
        let code = t.code(now());
        Some(Reply { ok: true, code: code.to_string(), from: name.to_string(), same_site: true, totp: true, ..Default::default() })
    }

    /// Kod kaynağı var mı: bağlı Gmail ya da 2FA anahtarlı kayıt. Açıkken
    /// listenin 2FA kodlarına (`codes`, liste her açılışta kurulur), kilitliyken
    /// diskteki işarete bakılır.
    pub(super) fn has_code_source(&self) -> bool {
        self.mail_linked() || if self.is_open() { !self.codes.is_empty() } else { carlui_core::vaultlink::has_totp_hint() }
    }
}

/// 2FA işaret dosyasını kasadaki duruma getirir (değiştiyse).
pub(super) fn store_totp_hint(any: bool) {
    let path = carlui_core::vaultlink::totp_hint_file();
    if path.is_file() == any {
        return;
    }
    let r = if any { std::fs::write(&path, b"") } else { std::fs::remove_file(&path) };
    if let Err(e) = r {
        warn!("kasa: 2FA işareti yazılamadı: {e}");
    }
}
