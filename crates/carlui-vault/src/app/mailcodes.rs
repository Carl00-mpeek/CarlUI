//! Pencere tarafında e-posta kodları (bkz. `carlui_vault::mail`).
//!
//! - Kurulum: Güvenlik sayfasındaki adımlar Google Cloud'un ilgili
//!   sayfalarını açar; istemci kimliği/sırrı indirilen JSON dosyasından ya da
//!   elle girilir. Onay tarayıcıda yapılır, dönüş ayrı iş parçacığında beklenir.
//! - Birden çok Gmail hesabı bağlanabilir; hepsi aynı istemciyi kullanır, yeni
//!   hesap eklerken istemci yeniden sorulmaz.
//! - Kod sorma: eklenti kod kutusu görünce birkaç saniyede bir `MailCode`
//!   yollar. Arayüz iş parçacığı ağa çıkmaz: yanıt eldeki sonuçlardan hemen
//!   verilir, gerekirse arka planda tüm hesaplara bakılır, sonuç `WM_APP_WORK`
//!   ile döner. Okunan iletilerden yalnızca kod (ve gönderen) bellekte kalır.
//! - Kilitlenince erişim anahtarları ve kodlar silinir; süren bağlama durdurulur.

use super::{App, WM_APP_WORK};
use crate::ui::textbox::TextBox;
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
/// Bir bakışta hesap başına okunan en çok yeni ileti.
const READ_PER_ACCOUNT: usize = 6;

/// Kurulum adımlarının açtığı Google Cloud sayfaları.
pub const SETUP_URLS: [&str; 4] = [
    "https://console.cloud.google.com/projectcreate",
    "https://console.cloud.google.com/apis/library/gmail.googleapis.com",
    "https://console.cloud.google.com/auth/overview",
    "https://console.cloud.google.com/auth/clients/create",
];

/// Google Auth Platform'un Kitle sayfası: yayınla ya da test kullanıcısı ekle.
const AUDIENCE_URL: &str = "https://console.cloud.google.com/auth/audience";

#[derive(Default)]
pub struct MailState {
    /// Bağlama sürüyor (tarayıcıda onay bekleniyor).
    pub connecting: bool,
    cancel: Arc<AtomicBool>,
    /// Gmail'e bakılıyor.
    fetching: bool,
    last_fetch: Option<Instant>,
    /// Hesap adresi → kısa ömürlü erişim anahtarı.
    sessions: HashMap<String, Session>,
    /// Okunmuş iletiler: "adres\nkimlik" → bulunan kod (yoksa `None`).
    seen: HashMap<String, Option<Found>>,
    /// Son bağlama ya da kaydetme hatası (Güvenlik sayfasında görünür).
    pub error: Option<String>,
    /// Hesap adresi → son okuma hatası.
    pub errors: HashMap<String, String>,
    /// Son başarılı bakış.
    pub checked: Option<Instant>,
    /// Kurulum adımlarından açılanlar (✓ gösterilir).
    pub steps: [bool; 4],
}

enum Done {
    Connected(Result<Link, mail::Error>),
    Fetched { sessions: HashMap<String, Session>, read: Vec<(String, Option<Found>)>, errors: Vec<(String, mail::Error)> },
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

fn seen_key(email: &str, id: &str) -> String {
    format!("{email}\n{id}")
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

    /// Bağlı hesapların adresleri (kasa açıkken).
    pub fn mail_accounts(&self) -> Vec<String> {
        self.vault.as_ref().and_then(|v| v.mail_links().ok()).unwrap_or_default().iter().map(|l| l.email.clone()).collect()
    }

    /// Kurulum adımı: Google Cloud'da ilgili sayfayı aç.
    pub(super) fn mail_open_step(&mut self, i: usize) {
        if let Some(u) = SETUP_URLS.get(i) {
            open_url(u);
            self.mail.steps[i] = true;
        }
    }

    /// Google'da Kitle sayfasını aç (uygulamayı yayınla ya da test kullanıcısı ekle).
    pub(super) fn mail_open_audience(&mut self) {
        open_url(AUDIENCE_URL);
    }

    /// İndirilen `client_secret_….json` dosyasını seç; kimlik ve sır dolar.
    pub(super) fn mail_pick_json(&mut self) {
        let Some(path) = crate::dialog::open(self.hwnd) else { return };
        if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 64 * 1024 {
            self.mail.error = Some(t!("Bu bir Google istemci dosyası değil.", "This isn't a Google client file.").into());
            return;
        }
        let text = Zeroizing::new(std::fs::read_to_string(&path).unwrap_or_default());
        match mail::client_from_json(&text) {
            Some((id, secret)) => {
                self.form[4] = TextBox::new(&id, false);
                self.form[5] = TextBox::new(&secret, false);
                self.mail.error = None;
                self.mail.steps[3] = true;
            }
            None => {
                self.mail.error = Some(
                    t!(
                        "Dosyada istemci kimliği bulunamadı. Google Cloud'da \"Masaüstü uygulaması\" istemcisinin JSON'unu indir.",
                        "No client ID found in the file. Download the JSON of a \"Desktop app\" client in Google Cloud."
                    )
                    .into(),
                )
            }
        }
    }

    /// Yeni Gmail hesabı bağla. İlk hesapta istemci formdan (Form(4) kimlik ya
    /// da JSON içeriği, Form(5) sır), sonrakilerde kayıtlı hesaptan alınır.
    pub(super) fn mail_connect(&mut self) {
        if self.mail.connecting || !self.is_open() {
            return;
        }
        let known = self.vault.as_ref().and_then(|v| v.mail_links().ok()).unwrap_or_default();
        let (id, secret) = match known.first() {
            Some(l) => (l.client_id.clone(), Zeroizing::new(l.client_secret.clone())),
            None => match mail::client_from_json(self.form[4].as_str()) {
                Some(c) => c,
                None => (self.form[4].as_str().trim().to_string(), Zeroizing::new(self.form[5].as_str().trim().to_string())),
            },
        };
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

    /// Bir hesabın bağlantısını kaldır (Google tarafında da izin geri alınır).
    pub(super) fn mail_remove(&mut self, email: &str) {
        let Some(v) = self.vault.as_mut() else { return };
        let mut links = match v.mail_links() {
            Ok(l) => l,
            Err(e) => {
                self.mail.error = Some(e.to_string());
                return;
            }
        };
        let Some(i) = links.iter().position(|l| l.email == email) else { return };
        let old = links.remove(i);
        match v.set_mail_links(&links) {
            Ok(()) => {
                self.mail.sessions.remove(email);
                self.mail.errors.remove(email);
                let prefix = seen_key(email, "");
                self.mail.seen.retain(|k, _| !k.starts_with(&prefix));
                self.mail.error = None;
                let token = Zeroizing::new(old.refresh_token.clone());
                std::thread::spawn(move || mail::revoke(&token));
                info!("kasa: bir Gmail hesabının bağlantısı kaldırıldı");
                self.toast(t!(format!("Bağlantı kaldırıldı · {email}"), format!("Disconnected · {email}")));
            }
            Err(e) => self.mail.error = Some(e.to_string()),
        }
    }

    /// Bellekteki erişim anahtarlarını ve kodları siler (kilitlenince).
    pub(super) fn mail_forget(&mut self) {
        self.mail.cancel.store(true, Ordering::Relaxed);
        self.mail.sessions.clear();
        self.mail.seen.clear();
        self.mail.errors.clear();
        self.mail.checked = None;
        self.mail.last_fetch = None;
    }

    /// Eklentinin sorusu: eldeki en yeni kod hemen, gerekirse arka planda bakılır.
    pub(super) fn mail_code(&mut self, url: &str, since: i64) -> Reply {
        if let Err(r) = self.browser_gate() {
            return r;
        }
        // Sayfaya uyan kayıtta 2FA anahtarı varsa posta beklenmez (bkz. `totpfill`).
        if let Some(r) = self.totp_code(|b| carlui_vault::autofill::body_matches(b, url)) {
            return r;
        }
        self.mail_lookup_or_wait(since, |d| mail::same_site(d, url))
    }

    /// Gmail bağlı değil ama 2FA anahtarlı kayıtlar var: boş, olumlu yanıt.
    /// Olumsuz yanıtta eklenti ve ada kod sormayı tümden bırakırdı; oysa başka
    /// sitelerde/uygulamalarda 2FA kodu verilebilir.
    fn mail_lookup_or_wait(&mut self, since: i64, mine: impl Fn(&str) -> bool) -> Reply {
        if !self.mail_linked() && self.has_code_source() {
            return Reply { ok: true, ..Default::default() };
        }
        self.mail_lookup(since, mine)
    }

    /// Adanın uygulama düğmesinin sorusu (`Request::AppMailCode`): pencere
    /// doğrulanır, uygulamanın sitesinden gelen kod öne alınır.
    pub(super) fn app_mail_code(&mut self, hwnd: isize, since: i64, client_pid: u32) -> Reply {
        if !self.cfg.vault.app_fill {
            return Reply::no(t!("Uygulamalarda Vault düğmesi Ayarlar'da kapalı.", "The Vault button in apps is turned off in Settings."));
        }
        if !self.has_code_source() {
            return Reply::no(t!("Carl Vault'ta Gmail bağlı değil, 2FA anahtarlı kayıt da yok.", "Carl Vault has no Gmail connected and no item with a 2FA key."));
        }
        let key = match super::appfill::app_target(HWND(hwnd as _), client_pid) {
            Ok(k) => k,
            Err(m) => return Reply::no(m),
        };
        if !self.is_open() {
            return Reply { locked: true, ..Reply::no(t!("Carl Vault kilitli.", "Carl Vault is locked.")) };
        }
        // Uygulamaya bağlı (`app://`) kayıtta 2FA anahtarı varsa posta beklenmez.
        if let Some(r) = self.totp_code(|b| carlui_vault::autofill::body_app_matches(b, &key)) {
            return r;
        }
        self.mail_lookup_or_wait(since, |d| mail::app_site(d, &key))
    }

    /// Tüm hesaplardaki en uygun kod (`mine`: gönderen istenen siteden mi);
    /// gerekirse arka planda hesaplara bakılır.
    fn mail_lookup(&mut self, since: i64, mine: impl Fn(&str) -> bool) -> Reply {
        let Some(v) = self.vault.as_ref() else { return Reply::no("") };
        if !v.has_mail_link() {
            return Reply::no(t!("Carl Vault'ta Gmail bağlı değil.", "Gmail isn't connected in Carl Vault."));
        }
        if self.mail.last_fetch.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            info!("kasa: e-posta kodu soruldu");
        }
        let floor = now_ms() - mail::MAX_AGE_MS;
        let since = since.max(floor);
        // Hata varken (ör. ağ yok) daha seyrek denenir.
        let gap = if self.mail.errors.is_empty() { POLL_GAP } else { Duration::from_secs(30) };
        let due = !self.mail.fetching && self.mail.last_fetch.is_none_or(|t| t.elapsed() >= gap);
        if let Some(links) = due.then(|| v.mail_links().ok()).flatten().filter(|l| !l.is_empty()) {
            self.mail_fetch(links, since);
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
            None => {
                let message = self.mail.errors.iter().min_by(|a, b| a.0.cmp(b.0)).map(|(a, e)| format!("{a}: {e}")).unwrap_or_default();
                Reply { ok: true, busy: self.mail.fetching, message, ..Default::default() }
            }
        }
    }

    fn mail_fetch(&mut self, links: Vec<Link>, since: i64) {
        self.mail.fetching = true;
        self.mail.last_fetch = Some(Instant::now());
        let mut sessions = std::mem::take(&mut self.mail.sessions);
        let known: Vec<String> = self.mail.seen.keys().cloned().collect();
        let h = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let mut read = Vec::new();
            let mut errors = Vec::new();
            for link in &links {
                let mut session = sessions.remove(&link.email);
                let r = (|| {
                    let token = mail::access(link, &mut session)?;
                    for id in mail::list(&token, since)?.into_iter().filter(|i| !known.contains(&seen_key(&link.email, i))).take(READ_PER_ACCOUNT) {
                        read.push((seen_key(&link.email, &id), mail::read(&token, &id)?));
                    }
                    Ok::<(), mail::Error>(())
                })();
                if let Some(s) = session {
                    sessions.insert(link.email.clone(), s);
                }
                if let Err(e) = r {
                    errors.push((link.email.clone(), e));
                }
            }
            finish(h, Done::Fetched { sessions, read, errors });
        });
    }

    fn mail_connected(&mut self, link: Link) {
        let saved = match self.vault.as_mut().filter(|v| v.is_open()) {
            Some(v) => v.mail_links().and_then(|mut all| {
                // Aynı hesap yeniden bağlanırsa yenileme anahtarı güncellenir.
                match all.iter_mut().find(|l| l.email.eq_ignore_ascii_case(&link.email)) {
                    Some(l) => *l = link.clone(),
                    None => all.push(link.clone()),
                }
                v.set_mail_links(&all)
            }),
            None => {
                self.mail.error = Some(t!("Kasa kilitlendi; bağlantı kaydedilmedi.", "The vault locked; the connection wasn't saved.").into());
                return;
            }
        };
        match saved {
            Ok(()) => {
                self.form[4].clear();
                self.form[5].clear();
                self.mail.sessions.remove(&link.email);
                self.mail.errors.remove(&link.email);
                self.mail.last_fetch = None;
                self.mail.steps = [false; 4];
                info!("kasa: Gmail hesabı bağlandı");
                self.toast(t!(format!("Gmail bağlandı · {}", link.email), format!("Gmail connected · {}", link.email)));
                self.restore_window();
            }
            Err(e) => self.mail.error = Some(e.to_string()),
        }
    }

    pub fn mail_done(&mut self) {
        let jobs = DONE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        for d in jobs {
            match d {
                Done::Connected(r) => {
                    self.mail.connecting = false;
                    match r {
                        Ok(link) => self.mail_connected(link),
                        Err(e) => {
                            warn!("kasa: Gmail bağlanamadı: {e}");
                            self.mail.error = Some(e.to_string());
                        }
                    }
                }
                Done::Fetched { mut sessions, read, errors } => {
                    self.mail.fetching = false;
                    if !self.is_open() || !self.mail_linked() {
                        continue; // bu arada kilitlendi ya da bağlantı kaldırıldı
                    }
                    // Bu arada kaldırılan hesapların sonuçları atılır.
                    let accounts = self.mail_accounts();
                    let live = |key: &str| accounts.iter().any(|a| key.split('\n').next() == Some(a.as_str()));
                    sessions.retain(|e, _| live(e));
                    for (e, s) in sessions {
                        self.mail.sessions.entry(e).or_insert(s);
                    }
                    let cutoff = now_ms() - mail::MAX_AGE_MS;
                    self.mail.seen.retain(|_, f| f.as_ref().is_none_or(|f| f.at_ms >= cutoff));
                    if self.mail.seen.len() > 400 {
                        self.mail.seen.clear();
                    }
                    for (key, f) in read.into_iter().filter(|(k, _)| live(k)) {
                        self.mail.seen.insert(key, f);
                    }
                    self.mail.errors.clear();
                    for (email, e) in errors.into_iter().filter(|(a, _)| live(a)) {
                        warn!("kasa: Gmail okunamadı: {e}");
                        if matches!(e, mail::Error::Relink(_)) {
                            self.mail.sessions.remove(&email);
                        }
                        self.mail.errors.insert(email, e.to_string());
                    }
                    if self.mail.errors.len() < accounts.len() {
                        self.mail.checked = Some(Instant::now());
                    }
                }
            }
        }
    }
}
