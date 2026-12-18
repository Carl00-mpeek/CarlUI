//! Pencere durumu ve eylemler. Görünümler: kurulum (ilk parola), kurtarma
//! anahtarını gösterme, kilit, kurtarma anahtarıyla açma, yeni parola, liste,
//! düzenleyici ve güvenlik. Kasa açıkken listede yalnızca adlar vardır; bir
//! kaydın alanları "Düzenle"ye basınca çözülüp `Editor`'e konur, düzenleyici
//! kapanınca (kaydet/vazgeç/kilit) bellekten silinir.

use crate::{
    dialog,
    ui::{
        clip,
        textbox::{Key as TKey, TextBox},
    },
};
use carlui_core::{
    config::Config,
    info, t,
    vaultlink::{Offer, Reply, Request},
    warn,
};
use carlui_vault::{
    card::{self, Part},
    crypto::{Error, KdfParams},
    entry::{now, Attachment, Body, Category, Field, FieldKind, Format, Meta},
    throttle::Throttle,
    token::{TokenError, Tokens},
    totp::{self, Totp},
    vault::{Vault, MAX_FILE},
};
use std::{collections::HashMap, path::PathBuf, time::Instant};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{KillTimer, SetTimer},
};
use zeroize::Zeroizing;

pub mod appfill;
mod capture;
mod exporting;
pub mod importing;
pub mod passkeys;
pub mod leaks;
mod hello;
mod mailcodes;
mod actions;
mod browser_link;
mod keyboard;
mod saving;
mod totpfill;

pub const TIMER_CLIP: usize = 3;
/// Windows Hello imzası ya da sızıntı denetimi bitti (arka plan iş parçacığından).
pub const WM_APP_WORK: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 3;
/// En az parola uzunluğu.
const MIN_PASSWORD: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Focus {
    /// Form kutuları: 0 parola, 1 tekrar, 2 mevcut parola, 3 dışa aktarma
    /// için ana parola ya da yedek parolası.
    Form(usize),
    Search,
    Name,
    Label(usize),
    Value(usize),
}

#[derive(Clone, Debug)]
pub enum Act {
    Focus(Focus),
    Create,
    ToggleRecovery,
    Unlock,
    GoRecover,
    Recover,
    BackToLock,
    SetPassword,
    RecoveryDone,
    CopyRecovery,
    Filter(Option<Category>),
    Edit(String),
    New,
    Lock,
    Security,
    SetCategory(Category),
    Reveal(usize),
    /// Bu gizli alana güçlü parola üret (eskisinin yerine; görünür olur).
    Generate(usize),
    Copy(usize),
    RemoveField(usize),
    AddField(FieldKind),
    PickFile,
    ExportFile,
    RemoveFile,
    Save,
    Cancel,
    Delete,
    ChangePassword,
    NewRecovery,
    RemoveRecovery,
    OpenSettings,
    /// Kartın bir parçasını kopyala (ay, yıl, boşluksuz numara …).
    CopyPart(Part),
    /// Listedeki kaydın o anki 2FA kodunu kopyala.
    CopyCode(String),
    /// Passkey onayı: oluştur ya da (girişte) bu sıradaki passkey ile imzala.
    PasskeyApprove(usize),
    /// Passkey isteğini tarayıcının kendi akışına bırak.
    PasskeyDecline,
    /// Uygulama girişi: bu kaydı bağla ve uygulamaya yaz.
    AppPick(String),
    /// Uygulama girişi seçimini bırak.
    AppCancel,
    /// Düzenleyicide kayda bağlı passkey'i kaldır.
    RemovePasskey(usize),
    /// Başka bir uygulamanın dışa aktarım dosyasını seç ve önizle.
    Import,
    ImportConfirm,
    /// Dışa aktarma biçimi (şifreli yedek, CSV, JSON).
    ExportKind(carlui_vault::export::Kind),
    /// Şifreli yedekte ana parola yerine üretilen güçlü parola.
    ToggleExportGenerated,
    /// Ana parolayı doğrula ve dışa aktar.
    Export,
    /// Yedek parolasıyla `.carlvault` dosyasını aç.
    Restore,
    /// Yedek için üretilen parolayı kopyala.
    CopyBackupPassword,
    /// Üretilen parola saklandı: Güvenlik'e dön.
    BackupPasswordDone,
    /// Kilit ekranında Windows Hello ile aç.
    HelloUnlock,
    /// Güvenlik sayfasında Windows Hello ile açmayı aç/kapat.
    HelloToggle,
    /// Güvenlik sayfasında parolaları sızıntı listesinde ara (HIBP).
    LeakCheck,
    /// Güvenlik sayfasında Gmail'i bağla (Form(4) istemci kimliği, Form(5) sır).
    MailConnect,
    /// Süren Gmail bağlamasından vazgeç.
    MailCancel,
    /// Bu Gmail hesabının bağlantısını kaldır (iki adımlı).
    MailRemove(String),
    /// Gmail kurulum adımının Google Cloud sayfasını aç.
    MailStep(usize),
    /// İndirilen istemci JSON dosyasını seç.
    MailPickJson,
    /// Google'da Kitle sayfasını aç (yayınla / test kullanıcısı ekle).
    MailAudience,
    /// Kaydırılabilir alan (tekerlek hedefi, tıklanmaz).
    Scroll,
}

pub struct EdField {
    pub label: TextBox,
    pub value: TextBox,
    pub kind: FieldKind,
    /// Gizli alan şu an açık mı gösteriliyor.
    pub shown: bool,
}

pub struct Editor {
    pub id: Option<String>,
    pub name: TextBox,
    pub category: Category,
    pub fields: Vec<EdField>,
    pub file: Option<Attachment>,
    /// Kaydedilince eklenecek yeni dosya (ad, içerik).
    pub new_file: Option<(String, Zeroizing<Vec<u8>>)>,
    pub drop_file: bool,
    pub confirm_delete: bool,
    /// Kayda bağlı passkey'ler (düzenleyicide yalnızca görünür ve silinebilir).
    pub passkeys: Vec<carlui_vault::passkey::Passkey>,
    /// Açıldığı andaki ad ve alanların özeti (değişti mi diye bakmak için).
    snap: [u8; 32],
}

impl Editor {
    fn digest(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(self.name.as_str().trim().as_bytes());
        for f in &self.fields {
            h.update([0x1f]);
            h.update(f.label.as_str().trim().as_bytes());
            h.update([0x1e, f.kind as u8]);
            h.update(f.value.value().as_bytes());
        }
        for k in &self.passkeys {
            h.update([0x1d]);
            h.update(k.credential_id.as_bytes());
        }
        h.finalize().into()
    }

    /// Açıldığından beri bir şey değişti mi (ad, alanlar, dosya).
    pub fn dirty(&self) -> bool {
        self.new_file.is_some() || self.drop_file || self.digest() != self.snap
    }

    fn snapshot(mut self) -> Self {
        self.snap = self.digest();
        self
    }
    fn fields_of(list: &[Field]) -> Vec<EdField> {
        list.iter()
            .map(|f| {
                let value = if f.fmt == Format::Free { TextBox::new(&f.value, f.kind == FieldKind::Multiline) } else { TextBox::formatted(&f.value, f.fmt) };
                EdField { label: TextBox::new(&f.label, false), value, kind: f.kind, shown: false }
            })
            .collect()
    }

    fn new(category: Category) -> Self {
        Self { id: None, name: TextBox::new("", false), category, fields: Self::fields_of(&category.template()), file: None, new_file: None, drop_file: false, confirm_delete: false, passkeys: Vec::new(), snap: [0; 32] }.snapshot()
    }

    fn open(id: &str, meta: &Meta, body: &Body) -> Self {
        // Biçimsiz eski kart kaydı: alanlar etiketlerinden biçim alır (kaydedince kalıcı).
        let mut body = body.clone();
        card::upgrade(meta.category, &mut body);
        // Adres alanı olmayan 2FA kaydı: site yazılabilsin (kod orada girilir).
        if meta.category == Category::TwoFactor && !body.fields.iter().any(|f| f.kind == FieldKind::Url) {
            body.fields.push(Field::new(t!("Adres", "Website"), FieldKind::Url));
        }
        Self { id: Some(id.to_string()), name: TextBox::new(&meta.name, false), category: meta.category, fields: Self::fields_of(&body.fields), file: body.file.clone(), new_file: None, drop_file: false, confirm_delete: false, passkeys: body.passkeys.clone(), snap: [0; 32] }.snapshot()
    }

    fn body(&self) -> Body {
        Body {
            fields: self.fields.iter().map(|f| Field { label: f.label.as_str().trim().to_string(), value: f.value.value().to_string(), kind: f.kind, fmt: f.value.fmt }).collect(),
            file: if self.drop_file { None } else { self.file.clone() },
            passkeys: self.passkeys.clone(),
        }
    }

    /// Ekran görüntüsündeki QR'dan gelen 2FA: ad ve hesap otpauth etiketinden,
    /// anahtar alanına adresin tamamı (hane/süre/algoritma korunsun).
    fn import(uri: &str) -> Self {
        let mut e = Self::new(Category::TwoFactor);
        let (issuer, account) = totp::names(uri);
        e.name = TextBox::new(if issuer.is_empty() { &account } else { &issuer }, false);
        let mut account = Some(account);
        for f in e.fields.iter_mut() {
            match f.kind {
                FieldKind::Text => {
                    if let Some(a) = account.take() {
                        f.value = TextBox::new(&a, false);
                    }
                }
                FieldKind::Totp => f.value = TextBox::new(uri, false),
                _ => {}
            }
        }
        e
    }

    fn untouched(&self) -> bool {
        self.fields.iter().all(|f| f.value.text.is_empty())
    }
}

pub enum View {
    Setup,
    /// Kurtarma anahtarı bir kez gösterilir; `security` ise Güvenlik'e döner.
    ShowRecovery { key: Zeroizing<String>, security: bool },
    Locked,
    Recover,
    NewPassword,
    List,
    Edit(Box<Editor>),
    Security,
    /// İçe aktarma önizlemesi (bkz. `importing`).
    Import(Box<importing::Preview>),
    /// İçe aktarmada `.carlvault` seçildi: yedek parolası sorulur.
    Restore,
    /// Yedek için üretilen parola bir kez gösterilir.
    ShowBackupPassword {
        password: Zeroizing<String>,
    },
}

pub struct App {
    pub hwnd: HWND,
    pub cfg: Config,
    pub dir: PathBuf,
    pub vault: Option<Vault>,
    pub view: View,
    pub form: [TextBox; 6],
    pub want_recovery: bool,
    pub focus: Option<Focus>,
    pub search: TextBox,
    pub filter: Option<Category>,
    pub error: Option<String>,
    pub notice: Option<(String, Instant)>,
    pub scroll: f32,
    pub max_scroll: f32,
    pub caret_since: Instant,
    pub clip_seq: Option<u32>,
    /// Art arda yanlış parola: bekleme süresi (diskte, bkz. `throttle`).
    throttle: Throttle,
    pub confirm_remove_recovery: bool,
    /// Bu Gmail hesabının bağlantısını kaldırma onayı bekleniyor.
    pub confirm_mail_remove: Option<String>,
    /// Panoya verilen tek kullanımlık belirteçler (Aşama 2).
    pub tokens: Tokens,
    /// Ekran görüntüsü aracından gelen, henüz açılmamış 2FA (otpauth adresi).
    /// Kasa açılınca ya da açık kayıt kapanınca düzenleyiciye konur.
    import: Option<(Zeroizing<String>, Instant)>,
    /// QR'dan gelen Google Authenticator aktarımı: kasa açılınca önizlenir.
    batch: Option<(Box<carlui_vault::import::Batch>, Instant)>,
    /// Son içe aktarma denemesinin hatası (güvenlik sayfasında, düğmenin altında).
    pub import_error: Option<String>,
    /// Dışa aktarma seçimi ve son denemenin hatası (Güvenlik sayfasında).
    pub export_kind: carlui_vault::export::Kind,
    pub export_generated: bool,
    pub export_error: Option<String>,
    /// Parolası sorulan yedek dosyası (içerik, dosya adı).
    restore: Option<(Zeroizing<Vec<u8>>, String)>,
    /// Sayfa içi düğmeyle açılış: kilit açılınca odak bu tarayıcı penceresine döner.
    back: Option<(isize, Instant)>,
    /// Listede gösterilen 2FA kodları: kayıt kimliği → (alan sırası, anahtar).
    /// Liste açılınca kurulur, kilitlenince silinir (anahtarlar Zeroizing).
    pub codes: HashMap<String, (usize, Totp)>,
    /// Passkey'i olan kayıtlar (listede işaretlenir; `codes` ile birlikte kurulur).
    pub with_passkey: std::collections::HashSet<String>,
    /// Tarayıcıdan gelen, onay bekleyen passkey isteği (bkz. `passkeys`).
    pub passkey: Option<passkeys::PasskeyAsk>,
    /// Sonuçlanan passkey isteği: köprü `PasskeyWait` ile alır.
    passkey_done: Option<(String, Reply)>,
    /// Adadaki uygulama düğmesinden gelen, kayıt seçimi bekleyen istek.
    pub app: Option<appfill::AppAsk>,
    /// Windows Hello penceresi açık (imza bekleniyor).
    pub hello_busy: bool,
    /// Sızıntı denetimi: çalışıyor mu ve son sonuç.
    pub leak: crate::app::leaks::LeakState,
    /// Gmail kodları: bağlama, arka plan bakışı ve bulunan kodlar.
    pub mail: mailcodes::MailState,
    /// Son giriş bilgisi verilen kayıt (tarayıcıda ya da uygulamada) ve zamanı:
    /// aynı sitede birden çok 2FA'lı hesap varsa kod bundan verilir.
    filled: Option<(String, Instant)>,
}

/// Bekleyen 2FA aktarımı bu kadar sonra unutulur.
const IMPORT_TTL: std::time::Duration = std::time::Duration::from_secs(300);
/// Eklentinin "kilidi aç" isteği bu kadar sonra unutulur (eklenti de 2 dk bekler).
const BACK_TTL: std::time::Duration = std::time::Duration::from_secs(120);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn check_new(a: &str, b: &str) -> Result<(), String> {
    if a.chars().count() < MIN_PASSWORD {
        return Err(t!(format!("Parola en az {MIN_PASSWORD} karakter olmalı."), format!("The password must be at least {MIN_PASSWORD} characters.")));
    }
    if a != b {
        return Err(t!("Parolalar aynı değil.", "The passwords don't match.").into());
    }
    Ok(())
}

impl App {
    pub fn new(hwnd: HWND, cfg: Config) -> Self {
        let dir = carlui_vault::vault::default_dir();
        let throttle = Throttle::load(&dir);
        let (vault, view, error) = if Vault::exists(&dir) {
            match Vault::load(&dir) {
                Ok(v) => (Some(v), View::Locked, None),
                Err(e) => {
                    warn!("kasa okunamadı: {e}");
                    (None, View::Locked, Some(e.to_string()))
                }
            }
        } else {
            (None, View::Setup, None)
        };
        Self {
            hwnd,
            cfg,
            dir,
            vault,
            view,
            form: std::array::from_fn(|_| TextBox::new("", false)),
            want_recovery: true,
            focus: Some(Focus::Form(0)),
            search: TextBox::new("", false),
            filter: None,
            error,
            notice: None,
            scroll: 0.0,
            max_scroll: 0.0,
            caret_since: Instant::now(),
            clip_seq: None,
            throttle,
            confirm_remove_recovery: false,
            confirm_mail_remove: None,
            tokens: Tokens::default(),
            import: None,
            batch: None,
            import_error: None,
            export_kind: Default::default(),
            export_generated: false,
            export_error: None,
            restore: None,
            codes: HashMap::new(),
            with_passkey: Default::default(),
            passkey: None,
            passkey_done: None,
            app: None,
            back: None,
            hello_busy: false,
            leak: Default::default(),
            mail: Default::default(),
            filled: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| v.is_open())
    }

    fn clear_forms(&mut self) {
        for f in &mut self.form {
            f.clear();
        }
    }

    fn go(&mut self, v: View) {
        // Listeye dönerken bekleyen 2FA aktarımı varsa onun kaydı açılır; QR'dan
        // gelen toplu aktarım (Google Authenticator) varsa önizlemesi.
        let to_list = matches!(v, View::List) && self.is_open();
        let batch = to_list.then(|| self.batch.take()).flatten().filter(|(_, at)| at.elapsed() < IMPORT_TTL);
        let pending = (to_list && batch.is_none()).then(|| self.import.take()).flatten().filter(|(_, at)| at.elapsed() < IMPORT_TTL);
        self.view = match (batch, pending) {
            (Some((b, _)), _) => View::Import(Box::new(self.preview(*b, String::new()))),
            (None, Some((uri, _))) => View::Edit(Box::new(Editor::import(&uri))),
            (None, None) => v,
        };
        if matches!(self.view, View::List) {
            self.refresh_codes();
        }
        // Parolası sorulan yedek yalnızca o sayfadayken bellekte tutulur.
        if !matches!(self.view, View::Restore) {
            self.restore = None;
        }
        if to_list {
            self.passkey_unlocked();
        }
        self.scroll = 0.0;
        self.error = None;
        self.import_error = None;
        self.export_error = None;
        self.confirm_remove_recovery = false;
        self.confirm_mail_remove = None;
        self.focus = match self.view {
            View::Setup | View::Locked | View::Recover | View::NewPassword => Some(Focus::Form(0)),
            View::Security => Some(Focus::Form(2)),
            View::Restore => Some(Focus::Form(3)),
            View::Edit(ref e) if e.id.is_none() => Some(Focus::Name),
            _ => None,
        };
    }

    fn toast(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), Instant::now()));
    }

    /// Kasayı kilitler: ana anahtar, adlar, açık düzenleyici ve formlar silinir.
    pub fn lock(&mut self, why: &str) {
        if !self.is_open() {
            return;
        }
        if let Some(v) = self.vault.as_mut() {
            v.lock();
        }
        self.clear_forms();
        self.search.clear();
        self.leak.report = None;
        self.mail_forget();
        self.codes.clear();
        self.tokens.clear();
        self.with_passkey.clear();
        self.passkey_drop();
        self.import = None;
        self.restore = None;
        self.app = None;
        self.back = None;
        self.filled = None;
        self.clear_clipboard();
        self.go(View::Locked);
        info!("kasa kilitlendi ({why})");
    }

    pub fn clear_clipboard(&mut self) {
        if let Some(seq) = self.clip_seq.take() {
            clip::clear_if(self.hwnd, seq);
        }
    }

    fn copy(&mut self, text: &str, what: &str) {
        let Some(seq) = clip::copy_secret(self.hwnd, text) else {
            self.toast(t!("Panoya kopyalanamadı.", "Couldn't copy to the clipboard."));
            return;
        };
        self.clip_seq = Some(seq);
        let secs = self.cfg.vault.clear_clipboard_seconds;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CLIP);
            if secs > 0 {
                SetTimer(self.hwnd, TIMER_CLIP, (secs * 1000) as u32, None);
            }
        }
        self.toast(if secs > 0 { t!(format!("{what} kopyalandı · {secs} sn sonra panodan silinecek"), format!("{what} copied · cleared from the clipboard in {secs} s")) } else { t!(format!("{what} kopyalandı"), format!("{what} copied")) });
    }

    /// Düzenleyicideki alanı panoya verir: belirteç olarak (varsayılan) ya da
    /// `token_paste` kapalıysa değerin kendisi olarak.
    fn copy_field(&mut self, i: usize) {
        let Some((entry, label, value)) = (match &self.view {
            View::Edit(e) => e.fields.get(i).map(|f| {
                let name = e.name.as_str().trim();
                let field = f.label.as_str().trim();
                // 2FA alanında anahtar değil, o anki kod kopyalanır.
                let (field, value) = match f.kind {
                    FieldKind::Totp => (t!("2FA kodu", "2FA code"), Totp::parse(f.value.as_str()).map(|t| t.code(now())).unwrap_or_default()),
                    _ => (field, f.value.value()),
                };
                let label = if name.is_empty() { field.to_string() } else { format!("{name} · {field}") };
                (e.id.clone().unwrap_or_default(), label, value)
            }),
            _ => None,
        }) else {
            return;
        };
        self.give(&entry, i, &label, &value);
    }

    /// Kartın bir parçası (siteler ay/yıl/numarayı farklı biçimde ister).
    fn copy_part(&mut self, part: Part) {
        let View::Edit(e) = &self.view else { return };
        let body = e.body();
        let Some(value) = part.value(&body) else {
            return self.toast(t!("Kartta bu bilgi yok.", "The card doesn't have this."));
        };
        let name = e.name.as_str().trim();
        let label = if name.is_empty() { part.title().to_string() } else { format!("{name} · {}", part.title()) };
        let entry = e.id.clone().unwrap_or_default();
        self.give(&entry, part.slot(), &label, &value);
    }

    fn fail(&mut self, e: Error) {
        if e == Error::WrongKey {
            self.throttle.fail(&self.dir, now());
        }
        self.error = Some(e.to_string());
    }

    /// Ekranda 2FA kodu var mı (kod ve geri sayım her saniye yenilenir):
    /// düzenleyicide 2FA alanı ya da listede 2FA'lı kayıt.
    pub fn ticking(&self) -> bool {
        match &self.view {
            View::Edit(e) => e.fields.iter().any(|f| f.kind == FieldKind::Totp),
            View::List => !self.codes.is_empty(),
            _ => false,
        }
    }

    /// Listedeki 2FA kodları için anahtarları bir kez çözer (her karede
    /// çözmemek için). Kayıt başına ilk geçerli 2FA alanı alınır.
    fn refresh_codes(&mut self) {
        self.codes.clear();
        self.with_passkey.clear();
        let Some(v) = self.vault.as_ref() else { return };
        let mut apps = Vec::new();
        for it in v.items() {
            let Ok(body) = v.decrypt(&it.id) else { continue };
            apps.extend(carlui_vault::autofill::body_apps(&body));
            if !body.passkeys.is_empty() {
                self.with_passkey.insert(it.id.clone());
            }
            if let Some(c) = carlui_vault::autofill::totp_of(&body) {
                self.codes.insert(it.id.clone(), c);
            }
        }
        appfill::store_apps(apps);
        totpfill::store_totp_hint(!self.codes.is_empty());
    }

    /// Listedeki kaydın o anki kodu (düzenleyicideki kopyala ile aynı yol:
    /// belirteç ya da doğrudan pano).
    fn copy_code(&mut self, id: &str) {
        let Some((slot, t)) = self.codes.get(id) else { return };
        let (slot, code) = (*slot, t.code(now()));
        let name = self.vault.as_ref().and_then(|v| v.items().iter().find(|i| i.id == id)).map(|i| i.meta.name.clone()).unwrap_or_default();
        let field = t!("2FA kodu", "2FA code");
        let label = if name.trim().is_empty() { field.to_string() } else { format!("{} · {field}", name.trim()) };
        self.give(id, slot, &label, &code);
    }

    pub fn wait_left(&self) -> Option<u64> {
        self.throttle.left(now())
    }

    /// Ayar dosyası değişti.
    pub fn reload(&mut self, cfg: Config) {
        self.cfg = cfg;
    }

    /// Boşta kalma denetimi (zamanlayıcıdan).
    pub fn check_idle(&mut self) {
        self.passkey_expired();
        self.app_expired();
        if !self.is_open() {
            return;
        }
        self.tokens.sweep(now_ms());
        let limit = self.cfg.vault.auto_lock_minutes.max(1) as u64 * 60_000;
        if crate::ui::idle_ms() >= limit {
            self.lock(t!("boşta", "idle"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_dirty() {
        let body = Body { fields: vec![Field { label: "Parola".into(), value: "x".into(), kind: FieldKind::Secret, fmt: Format::Free }], file: None, passkeys: Vec::new() };
        let meta = Meta { name: "GitHub".into(), category: Category::Password, updated: 0 };
        let mut e = Editor::open("id", &meta, &body);
        assert!(!e.dirty(), "açılır açılmaz değişmemiş sayılır");
        e.fields[0].value = TextBox::new("y", false);
        assert!(e.dirty());
        e.fields[0].value = TextBox::new("x", false);
        assert!(!e.dirty(), "eski değere dönünce değişmemiş");
        e.name = TextBox::new("GitLab", false);
        assert!(e.dirty());
        assert!(!Editor::new(Category::Password).dirty(), "boş yeni kayıt");
        assert!(Editor::import("otpauth://totp/GitHub:carl?secret=JBSWY3DPEHPK3PXP").dirty(), "QR'dan dolu gelen kaydedilmemiş sayılır");
    }
}
