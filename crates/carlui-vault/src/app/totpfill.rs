//! 2FA kodunu (TOTP) otomatik girme. Ayrı bir kısayol yok: e-posta kodu için
//! kurulmuş "kod kutusu" yolu kullanılır.
//! - Tarayıcı: eklenti sayfada tek kullanımlık kod kutusu görünce `MailCode`
//!   sorar. Sayfanın adresine (`autofill::body_matches`, oltalamaya karşı sıkı
//!   eşleme) uyan kayıtta 2FA anahtarı varsa o anki kod hemen döner; Gmail'e
//!   bakılmaz. Eklenti kodu boş 2FA kutusuna kendiliğinden yazar; kutunun
//!   2FA istediği kesin değilse (ya da az önce yazdıysa) yanında
//!   "Vault: 123456" düğmesi çıkar, basınca yazılır.
//! - Masaüstü uygulaması: ada, "Vault" düğmesiyle girişten sonra ya da başlığı
//!   kod isteyen pencerede `AppMailCode` sorar; uygulamaya `app://` ile bağlı
//!   kayıtta 2FA anahtarı varsa düğme "Kod 123456" olur, basınca kod
//!   odaktaki kutuya klavye girdisi olarak (SendInput) yazılır.
//! - Eklentilerin çalışamadığı sayfa (accounts.firefox.com): ada sayfanın
//!   adresini UI Automation ile doğrular ve `SiteTotp` sorar; düğme kod
//!   kutusunun içinde çıkar, basınca yazılır.
//!
//! QR'dan ya da içe aktarmadan gelen 2FA kaydında adres yoktur. Böyle kayıt,
//! sayfaya/uygulamaya uyan giriş kaydıyla aynı adı taşıyorsa onun sayılır
//! (`autofill::totp_linked`); sayfa adresi 2FA kaydının adıyla eşlenmez.
//!
//! Kod panoya hiç konmaz. Aynı sitede birden çok 2FA'lı hesap varsa az önce
//! giriş bilgisi verilen kaydın hesabı seçilir; o da belli değilse kod
//! verilmez (yanlış hesabın kodu yazılmasın).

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
        let last = self.filled.as_ref().filter(|(_, at)| at.elapsed() < FILLED_TTL).map(|(id, _)| id.as_str());
        let mut found = Vec::new();
        // Sayfaya uyan kayıtlar (giriş) ve adresi olmayabilecek 2FA kayıtları.
        // Gövdeler geçici olarak çözülür; `Body` düşerken bellekten silinir.
        let (mut logins, mut others) = (Vec::new(), Vec::new());
        for it in v.items() {
            let Ok(body) = v.decrypt(&it.id) else { continue };
            let direct = matches(&body);
            if let Some((_, t)) = autofill::totp_of(&body) {
                if direct {
                    found.push((it, autofill::totp_account(&body), t, true));
                } else {
                    others.push((it, body, t));
                    continue;
                }
            }
            if direct {
                logins.push((it, body));
            }
        }
        for (it, body, t) in others {
            if logins.iter().any(|(l, b)| autofill::totp_linked(&it.meta.name, &body, &l.meta.name, b)) {
                found.push((it, autofill::totp_account(&body), t, false));
            }
        }
        // Girişi yapılan hesap: az önce doldurulan kayıt, yoksa sayfadaki tek kayıt.
        let login = logins.iter().find(|(l, _)| Some(l.id.as_str()) == last).or(match logins.as_slice() {
            [one] => Some(one),
            _ => None,
        });
        let user = login.map(|(_, b)| autofill::credentials(b).0);
        let at = now();
        let list: Vec<_> = found.iter().map(|(it, account, t, direct)| autofill::TotpCandidate { id: &it.id, account: account.clone(), code: t.code(at).to_string(), direct: *direct }).collect();
        let Some(i) = autofill::choose_totp(&list, last, user.as_deref()) else {
            // Eklenti birkaç saniyede bir sorar; aynı durum bir kez yazılır.
            static LOGGED: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);
            let state = Some((logins.len(), list.len()));
            if LOGGED.lock().is_ok_and(|mut l| std::mem::replace(&mut *l, state) != state) {
                info!("kasa: 2FA kodu verilmedi (uyan giriş: {}, 2FA adayı: {})", logins.len(), list.len());
            }
            return None;
        };
        Some(Reply { ok: true, code: list[i].code.clone(), from: found[i].0.meta.name.clone(), same_site: true, totp: true, ..Default::default() })
    }

    /// Adanın tarayıcı düğmesinin sorusu (`Request::SiteTotp`): yalnızca 2FA
    /// anahtarından üretilen kod, posta yok.
    pub(super) fn site_totp(&self, url: &str) -> Reply {
        if let Err(r) = self.browser_gate() {
            return r;
        }
        self.totp_code(|b| autofill::body_matches(b, url)).unwrap_or(Reply { ok: true, ..Default::default() })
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
