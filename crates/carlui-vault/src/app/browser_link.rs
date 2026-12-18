//! Adadan ve tarayıcı eklentisinden gelen istekler: pano belirteci, 2FA içe
//! aktarma, giriş bulma ve doldurma, tarayıcıya geri dönme.

use super::*;

impl App {
    /// Değeri panoya verir: belirteç olarak (varsayılan) ya da `token_paste`
    /// kapalıysa değerin kendisi olarak. `slot` belirtecin kayıt içindeki yeri.
    pub(super) fn give(&mut self, entry: &str, slot: usize, label: &str, value: &str) {
        if value.is_empty() {
            return;
        }
        if !self.cfg.vault.token_paste {
            let field = label.rsplit(" · ").next().unwrap_or_default().to_string();
            self.copy(value, &field);
            return;
        }
        let issued = match self.tokens.issue(entry, slot, label, value, now_ms(), self.cfg.vault.token_ms()) {
            Ok(t) => t,
            Err(e) => return self.toast(e.to_string()),
        };
        let offer = Offer { token: issued.token.to_string(), label: issued.label, expires: issued.expires };
        let Some(seq) = clip::offer(self.hwnd, &offer) else {
            self.toast(t!("Panoya konamadı.", "Couldn't put it on the clipboard."));
            return;
        };
        self.clip_seq = Some(seq);
        let secs = (self.cfg.vault.token_ms() / 1000) as u32;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CLIP);
            SetTimer(self.hwnd, TIMER_CLIP, secs * 1000, None);
        }
        self.toast(t!(format!("Hazır · hedef pencerede Win+V ile seç ({secs} sn)"), format!("Ready · pick it with Win+V in the target window ({secs} s)")));
    }

    /// Adadan gelen istek: pano belirteci ya da tarayıcı eklentisi.
    pub fn link(&mut self, req: Request, client_pid: u32) -> Reply {
        if let Request::ImportTotp { uri } = req {
            return self.import_totp(Zeroizing::new(uri));
        }
        if let Request::AppFill { hwnd } = req {
            return self.app_request(hwnd, client_pid);
        }
        if let Request::AppMailCode { hwnd, since } = req {
            return self.app_mail_code(hwnd, since, client_pid);
        }
        let passkey = matches!(req, Request::PasskeyCreate { .. } | Request::PasskeyGet { .. } | Request::PasskeyWait { .. });
        if (passkey || matches!(req, Request::Find { .. } | Request::Fill { .. } | Request::Open { .. } | Request::Save { .. } | Request::MailCode { .. } | Request::SiteTotp { .. })) && !self.cfg.vault.browser_fill {
            return Reply::fallback(t!("Tarayıcıda doldurma Ayarlar'da kapalı.", "Browser filling is turned off in Settings."));
        }
        if let Request::Open { back } = req {
            return self.open_for_browser(back);
        }
        if let Request::PasskeyWait { ticket } = req {
            return self.passkey_wait(&ticket);
        }
        if passkey {
            return self.passkey_request(req);
        }
        // Kod kaynağı (Gmail ya da 2FA anahtarlı kayıt) yoksa kilitliyken de
        // "kilitli" denmez (eklenti düğme göstermesin).
        if matches!(req, Request::MailCode { .. } | Request::SiteTotp { .. }) && !self.has_code_source() {
            return Reply::no(t!("Carl Vault'ta Gmail bağlı değil, 2FA anahtarlı kayıt da yok.", "Carl Vault has no Gmail connected and no item with a 2FA key."));
        }
        if !self.is_open() {
            self.tokens.clear();
            return Reply { locked: true, ..Reply::no(t!("Carl Vault kilitli.", "Carl Vault is locked.")) };
        }
        match req {
            Request::Type { token, hwnd } => self.type_token(&token, hwnd, client_pid),
            Request::Find { url } => self.find_logins(&url),
            Request::Fill { url, id } => self.fill_login(&url, &id),
            Request::Save { url, user, password, commit, name } => self.save_login(&url, Zeroizing::new(user), Zeroizing::new(password), commit, &name),
            Request::MailCode { url, since } => self.mail_code(&url, since),
            Request::SiteTotp { url } => self.site_totp(&url),
            Request::ImportTotp { .. } | Request::AppFill { .. } | Request::AppMailCode { .. } | Request::Open { .. } | Request::PasskeyCreate { .. } | Request::PasskeyGet { .. } | Request::PasskeyWait { .. } => unreachable!(),
        }
    }

    pub(super) fn restore_window(&self) {
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_RESTORE};
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    /// Ekran görüntüsündeki 2FA QR'ı: kasa kilitliyken de kabul edilir, kayıt
    /// açılınca düzenleyicide hazır durur. Hiçbir şey kendiliğinden kaydedilmez.
    pub(super) fn import_totp(&mut self, uri: Zeroizing<String>) -> Reply {
        if uri.trim().get(..20).is_some_and(|p| p.eq_ignore_ascii_case("otpauth-migration://")) {
            self.restore_window();
            return self.import_migration(&uri);
        }
        if let Err(e) = Totp::parse(&uri) {
            return Reply::no(e.to_string());
        }
        self.import = Some((uri, Instant::now()));
        self.restore_window();
        info!("kasa: ekran görüntüsünden 2FA aktarımı geldi");
        let message = match &self.view {
            View::List => {
                self.go(View::List);
                t!("Carl Vault'ta yeni 2FA kaydı açıldı; Kaydet'e bas.", "A new 2FA item is open in Carl Vault; press Save.")
            }
            View::Edit(_) | View::Security | View::Import(_) | View::Restore | View::ShowBackupPassword { .. } => {
                self.toast(t!("Açık sayfayı kapatınca 2FA kaydı açılacak.", "The 2FA item opens when you close this page."));
                t!("Carl Vault'ta açık sayfa kapanınca 2FA kaydı açılacak.", "The 2FA item opens in Carl Vault once the open page is closed.")
            }
            _ => t!("Carl Vault'u açınca 2FA kaydı hazır olacak.", "The 2FA item will be ready once you unlock Carl Vault."),
        };
        Reply { ok: true, message: message.into(), ..Default::default() }
    }

    /// Sayfa içi "Carl Vault" düğmesi: kasa öne gelir. Kilitliyse parola bu
    /// pencereye yazılır (sayfaya değil: sayfa kendi kutularındaki tuşları
    /// okuyabilir); açılınca `return_to_browser` odağı geri verir.
    pub(super) fn open_for_browser(&mut self, back: isize) -> Reply {
        let open = self.is_open();
        self.back = (!open).then(|| (back, Instant::now()));
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_RESTORE};
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
        }
        carlui_core::win::force_foreground(self.hwnd);
        info!("kasa: tarayıcıdaki düğmeyle öne getirildi");
        Reply { ok: true, locked: !open, ..Default::default() }
    }

    /// Kilit eklentinin isteğiyle açıldıysa odağı o tarayıcıya geri ver.
    pub(super) fn return_to_browser(&mut self) {
        let Some((back, at)) = self.back.take() else { return };
        let hwnd = HWND(back as _);
        let exe = carlui_core::win::window_exe(hwnd);
        let name = exe.rsplit('\\').next().unwrap_or_default();
        if at.elapsed() > BACK_TTL || !crate::inject::is_browser(name) {
            return;
        }
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_MINIMIZE};
            let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
        }
        carlui_core::win::force_foreground(hwnd);
    }

    /// Pano belirteci: hedefi doğrula, belirteci tüket, değeri yaz.
    pub(super) fn type_token(&mut self, token: &str, hwnd: isize, client_pid: u32) -> Reply {
        let app = match crate::inject::check_target(HWND(hwnd as _), client_pid) {
            Ok(a) => a,
            Err(m) => {
                warn!("kasa: yapıştırma reddedildi: {m}");
                return Reply::no(m);
            }
        };
        let (value, label) = match self.tokens.take(token, now_ms()) {
            Ok(v) => v,
            Err(TokenError::Expired) => return Reply::no(t!("Süresi doldu; kasadan yeniden kopyala.", "It expired; copy it again from the vault.")),
            Err(TokenError::Unknown) => return Reply::no(t!("Bu kayıt artık geçerli değil.", "This item is no longer valid.")),
        };
        // Belirteç kullanıldı: panoda kaldıysa sil.
        self.clear_clipboard();
        if !crate::inject::type_text(&value) {
            return Reply::no(t!("Değer yazılamadı.", "Couldn't type the value."));
        }
        info!("kasa: bir alan {app} penceresine yazıldı");
        let field = label.rsplit(" · ").next().unwrap_or_default().to_string();
        self.toast(t!(format!("{field} → {app}"), format!("{field} → {app}")));
        Reply { ok: true, message: t!(format!("{field} yazıldı"), format!("{field} typed")), ..Default::default() }
    }

    /// Tarayıcı istekleri yalnızca ayar açıkken ve öndeki pencere tarayıcıyken.
    #[allow(clippy::result_large_err)]
    pub(super) fn browser_gate(&self) -> Result<String, Reply> {
        if !self.cfg.vault.browser_fill {
            return Err(Reply::no(t!("Tarayıcıda doldurma Ayarlar'da kapalı.", "Browser filling is turned off in Settings.")));
        }
        crate::inject::browser_in_front().ok_or_else(|| Reply::no(t!("Öndeki pencere bir tarayıcı değil.", "The window in front isn't a browser.")))
    }

    /// Sayfa adresine uyan kayıtlar (ad ve kullanıcı adı; parola yok).
    pub(super) fn find_logins(&mut self, url: &str) -> Reply {
        if let Err(r) = self.browser_gate() {
            return r;
        }
        let Some(v) = self.vault.as_ref() else { return Reply::no("") };
        let mut logins = Vec::new();
        for it in v.items() {
            // Kayıt geçici olarak çözülür; `Body` düşerken bellekten silinir.
            let Ok(body) = v.decrypt(&it.id) else { continue };
            if carlui_vault::autofill::body_matches(&body, url) {
                let (username, _) = carlui_vault::autofill::credentials(&body);
                logins.push(carlui_core::vaultlink::Login { id: it.id.clone(), name: it.meta.name.clone(), username });
            }
        }
        let message = if logins.is_empty() { t!("Bu site için kayıt yok.", "No item for this site.").to_string() } else { String::new() };
        Reply { ok: true, message, logins, ..Default::default() }
    }

    /// Seçilen kaydın giriş bilgileri; kayıt adresi sayfaya uymazsa verilmez.
    pub(super) fn fill_login(&mut self, url: &str, id: &str) -> Reply {
        let browser = match self.browser_gate() {
            Ok(b) => b,
            Err(r) => return r,
        };
        let Some(v) = self.vault.as_ref() else { return Reply::no("") };
        let Ok(body) = v.decrypt(id) else { return Reply::no(t!("Kayıt bulunamadı.", "Item not found.")) };
        if !carlui_vault::autofill::body_matches(&body, url) {
            warn!("kasa: doldurma reddedildi, kayıt adresi sayfaya uymuyor");
            return Reply::no(t!("Bu kayıt bu siteye ait değil.", "This item doesn't belong to this site."));
        }
        let (user, pass) = carlui_vault::autofill::credentials(&body);
        if pass.is_empty() && user.is_empty() {
            return Reply::no(t!("Kayıtta kullanıcı adı ya da parola yok.", "The item has no username or password."));
        }
        let name = v.items().iter().find(|i| i.id == id).map(|i| i.meta.name.clone()).unwrap_or_default();
        let host = url.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or_default().to_string();
        info!("kasa: {browser} içinde {host} için giriş bilgisi verildi");
        self.toast(t!(format!("{name} → {host}"), format!("{name} → {host}")));
        self.note_filled(id);
        Reply { ok: true, fill: Some((user, pass)), ..Default::default() }
    }
}
