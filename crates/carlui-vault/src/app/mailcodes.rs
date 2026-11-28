//! Pencere tarafında e-posta kodları (bkz. `carlui_vault::mail`).
//!
//! - Bağlama: Güvenlik sayfasında istemci kimliği/sırrı girilir; onay
//!   tarayıcıda yapılır, dönüş ayrı iş parçacığında beklenir.
//! - Kod sorma: eklenti kod kutusu görünce birkaç saniyede bir `MailCode`
//!   yollar. Arayüz iş parçacığı ağa çıkmaz: yanıt eldeki sonuçlardan hemen
//!   verilir, gerekirse arka planda Gmail'e bakılır, sonuç `WM_APP_WORK` ile
//!   döner. Okunan iletilerden yalnızca kod (ve gönderen) bellekte kalır.
//! - Kilitlenince erişim anahtarı ve kodlar silinir; süren bağlama durdurulur.

use super::{App, WM_APP_WORK};
use carlui_core::{info, t, vaultlink::Reply, warn};
use carlui_vault::mail::{self, Found, Link, Session};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};
use zeroize::Zeroizing;

/// Gmail en sık bu kadar arayla sorulur.
const POLL_GAP: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct MailState {
    /// Bağlama sürüyor (tarayıcıda onay bekleniyor).
    pub connecting: bool,
    cancel: Arc<AtomicBool>,
    /// Gmail'e bakılıyor.
    fetching: bool,
    last_fetch: Option<Instant>,
    session: Option<Session>,
    /// Okunmuş iletiler: kimlik → bulunan kod (yoksa `None`).
    seen: HashMap<String, Option<Found>>,
    /// Son hata (Güvenlik sayfasında görünür).
    pub error: Option<String>,
    /// Son başarılı bakış.
    pub checked: Option<Instant>,
}

enum Done {
    Connected(Result<Link, mail::Error>),
    Fetched { session: Option<Session>, read: Vec<(String, Option<Found>)>, error: Option<mail::Error> },
}

static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());

fn finish(h: isize, d: Done) {
    if let Ok(mut q) = DONE.lock() {
        q.push(d);
    }
    unsafe {
        let _ = PostMessageW(HWND(h as _), WM_APP_WORK, WPARAM(0), LPARAM(0));
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn open_url(url: &str) {
    use windows::{
        core::{w, HSTRING, PCWSTR},
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    unsafe {
        let _ = ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

impl App {
    pub fn mail_linked(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| v.has_mail_link())
    }

    /// Bağlı hesabın adresi (kasa açıkken).
    pub fn mail_account(&self) -> Option<String> {
        self.vault.as_ref()?.mail_link().ok().flatten().map(|l| l.email.clone())
    }

    pub(super) fn mail_connect(&mut self) {
        if self.mail.connecting || !self.is_open() {
            return;
        }
        let id = self.form[4].as_str().trim().to_string();
        let secret = Zeroizing::new(self.form[5].as_str().trim().to_string());
        if !id.ends_with(".apps.googleusercontent.com") || id.contains(char::is_whitespace) {
            self.mail.error = Some(t!("İstemci kimliği \"….apps.googleusercontent.com\" ile bitmeli.", "The client ID must end with \".apps.googleusercontent.com\".").into());
            return;
        }
        if secret.is_empty() {
            self.mail.error = Some(t!("İstemci sırrını da gir.", "Enter the client secret too.").into());
            return;
        }
        self.mail.error = None;
        self.mail.connecting = true;
        self.mail.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.mail.cancel.clone();
        let h = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let r = mail::connect(&id, &secret, open_url, &cancel);
            finish(h, Done::Connected(r));
        });
        self.toast(t!("Tarayıcıda Google hesabını seçip izin ver", "Pick your Google account in the browser and allow access"));
    }

    pub(super) fn mail_cancel(&mut self) {
        self.mail.cancel.store(true, Ordering::Relaxed);
    }

    pub(super) fn mail_remove(&mut self) {
        let Some(v) = self.vault.as_mut() else { return };
        let old = v.mail_link().ok().flatten();
        match v.set_mail_link(None) {
            Ok(()) => {
                self.mail_forget();
                self.mail.error = None;
                if let Some(l) = old {
                    // Google tarafında da izni geri al (sonucu beklenmez).
                    let token = Zeroizing::new(l.refresh_token.clone());
                    std::thread::spawn(move || mail::revoke(&token));
                }
                info!("kasa: Gmail bağlantısı kaldırıldı");
                self.toast(t!("Gmail bağlantısı kaldırıldı", "Gmail disconnected"));
            }
            Err(e) => self.mail.error = Some(e.to_string()),
        }
    }

    /// Bellekteki erişim anahtarını ve kodları siler (kilitlenince).
    pub(super) fn mail_forget(&mut self) {
        self.mail.cancel.store(true, Ordering::Relaxed);
        self.mail.session = None;
        self.mail.seen.clear();
        self.mail.checked = None;
        self.mail.last_fetch = None;
    }

    /// Eklentinin sorusu: eldeki en yeni kod hemen, gerekirse arka planda bakılır.
    pub(super) fn mail_code(&mut self, url: &str, since: i64) -> Reply {
        if let Err(r) = self.browser_gate() {
            return r;
        }
        self.mail_lookup(since, |d| mail::same_site(d, url))
    }

    /// Adanın uygulama düğmesinin sorusu (`Request::AppMailCode`): pencere
    /// doğrulanır, uygulamanın sitesinden gelen kod öne alınır.
    pub(super) fn app_mail_code(&mut self, hwnd: isize, since: i64, client_pid: u32) -> Reply {
        if !self.cfg.vault.app_fill {
            return Reply::no(t!("Uygulamalarda doldurma Ayarlar'da kapalı.", "App filling is turned off in Settings."));
        }
        if !self.mail_linked() {
            return Reply::no(t!("Carl Vault'ta Gmail bağlı değil.", "Gmail isn't connected in Carl Vault."));
        }
        let key = match super::appfill::app_target(HWND(hwnd as _), client_pid) {
            Ok(k) => k,
            Err(m) => return Reply::no(m),
        };
        if !self.is_open() {
            return Reply { locked: true, ..Reply::no(t!("Carl Vault kilitli.", "Carl Vault is locked.")) };
        }
        self.mail_lookup(since, |d| mail::app_site(d, &key))
    }

    /// Eldeki en uygun kod (`mine`: gönderen istenen siteden mi); gerekirse
    /// arka planda Gmail'e bakılır.
    fn mail_lookup(&mut self, since: i64, mine: impl Fn(&str) -> bool) -> Reply {
        let Some(v) = self.vault.as_ref() else { return Reply::no("") };
        if !v.has_mail_link() {
            return Reply::no(t!("Carl Vault'ta Gmail bağlı değil.", "Gmail isn't connected in Carl Vault."));
        }
        let floor = now_ms() - mail::MAX_AGE_MS;
        let since = since.max(floor);
        // Hata varken (ör. ağ yok) daha seyrek denenir.
        let gap = if self.mail.error.is_some() { Duration::from_secs(30) } else { POLL_GAP };
        let due = !self.mail.fetching && self.mail.last_fetch.is_none_or(|t| t.elapsed() >= gap);
        if let Some(link) = due.then(|| v.mail_link().ok().flatten()).flatten() {
            self.mail_fetch(link, since);
        }
        // Aynı siteden gelen, yoksa en yeni kod.
        let best = self
            .mail
            .seen
            .values()
            .flatten()
            .filter(|f| f.at_ms >= since)
            .max_by_key(|f| (mine(&f.domain), f.at_ms));
        match best {
            Some(f) => Reply { ok: true, code: f.code.clone(), from: f.from.clone(), same_site: mine(&f.domain), busy: self.mail.fetching, ..Default::default() },
            None => Reply { ok: true, busy: self.mail.fetching, message: self.mail.error.clone().unwrap_or_default(), ..Default::default() },
        }
    }

    fn mail_fetch(&mut self, link: Link, since: i64) {
        self.mail.fetching = true;
        self.mail.last_fetch = Some(Instant::now());
        let mut session = self.mail.session.take();
        let known: Vec<String> = self.mail.seen.keys().cloned().collect();
        let h = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let mut read = Vec::new();
            let r = (|| {
                let token = mail::access(&link, &mut session)?;
                for id in mail::list(&token, since)?.into_iter().filter(|i| !known.contains(i)).take(6) {
                    read.push((id.clone(), mail::read(&token, &id)?));
                }
                Ok::<(), mail::Error>(())
            })();
            finish(h, Done::Fetched { session, read, error: r.err() });
        });
    }

    pub fn mail_done(&mut self) {
        let jobs = DONE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        for d in jobs {
            match d {
                Done::Connected(r) => {
                    self.mail.connecting = false;
                    match r {
                        Ok(link) => {
                            let saved = match self.vault.as_mut().filter(|v| v.is_open()) {
                                Some(v) => v.set_mail_link(Some(&link)).map_err(|e| e.to_string()),
                                None => Err(t!("Kasa kilitlendi; bağlantı kaydedilmedi.", "The vault locked; the connection wasn't saved.").into()),
                            };
                            match saved {
                                Ok(()) => {
                                    self.form[4].clear();
                                    self.form[5].clear();
                                    self.mail_forget();
                                    self.mail.cancel = Arc::new(AtomicBool::new(false));
                                    info!("kasa: Gmail bağlandı");
                                    self.toast(t!(format!("Gmail bağlandı · {}", link.email), format!("Gmail connected · {}", link.email)));
                                    self.restore_window();
                                }
                                Err(e) => self.mail.error = Some(e),
                            }
                        }
                        Err(e) => {
                            warn!("kasa: Gmail bağlanamadı: {e}");
                            self.mail.error = Some(e.to_string());
                        }
                    }
                }
                Done::Fetched { session, read, error } => {
                    self.mail.fetching = false;
                    if !self.is_open() || !self.mail_linked() {
                        continue; // bu arada kilitlendi ya da bağlantı kaldırıldı
                    }
                    self.mail.session = session;
                    let cutoff = now_ms() - mail::MAX_AGE_MS;
                    self.mail.seen.retain(|_, f| f.as_ref().is_none_or(|f| f.at_ms >= cutoff));
                    if self.mail.seen.len() > 200 {
                        self.mail.seen.clear();
                    }
                    for (id, f) in read {
                        self.mail.seen.insert(id, f);
                    }
                    match error {
                        None => {
                            self.mail.error = None;
                            self.mail.checked = Some(Instant::now());
                        }
                        Some(e) => {
                            warn!("kasa: Gmail okunamadı: {e}");
                            if matches!(e, mail::Error::Relink(_)) {
                                self.mail.session = None;
                            }
                            self.mail.error = Some(e.to_string());
                        }
                    }
                }
            }
        }
    }
}
