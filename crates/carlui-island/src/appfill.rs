//! Masaüstü uygulamalarının giriş ekranında "Vault" düğmesi (Carl Vault ile
//! uygulamada giriş). Kendi iş parçacığında küçük, odak almayan bir pencere:
//! tıklamak öndeki uygulamadan odağı almaz (kullanıcının tıkladığı kutu odakta
//! kalır). Tıklanınca kasaya `Request::AppFill` gider; kasa kapalıysa açılır.
//!
//! Düğme ne zaman görünür (öndeki pencereye her 250 ms bakılır):
//! - Oyun, tam ekran, tarayıcı, CarlUI, masaüstü/görev çubuğu: hiçbir zaman.
//! - Yerel pencere (Win32/WPF/UWP/Qt): UI Automation ile görünür bir parola
//!   kutusu bulunursa, kutunun sağında. Tarama yalnızca ekranın çoğunu
//!   kaplamayan pencerelerde ve en çok 1,5 sn'de bir yapılır.
//! - Chromium/CEF/Electron pencereleri (Steam, Discord, Epic, Riot…) önce
//!   başlıklarına göre süzülür: başlık giriş ekranına benziyorsa ("Steam'e
//!   Giriş Yap", "Sign in") ya da yalnızca uygulama adıysa ("Discord",
//!   Discord'un giriş ekranında " - Discord"; diğer uygulamalarda kasada
//!   bağlıyken) ya da sayfa adı yerine adres yazıyorsa ("discord.com/app?_=…
//!   - Discord": Discord giriş sayfasına başlık vermez). Yalnızca bu
//!   pencerelerde UI Automation'a parola kutusu sorulur (Chromium
//!   erişilebilirlik ağacını ilk istekte kurar; uygulamayı yavaşlatmamak için
//!   başka Chromium pencerelerine sorulmaz). Kutu bulunursa düğme kutunun içinde,
//!   sağ ucunda (yanında QR kod olabilir: Steam, Discord);
//!   bulunamazsa başlık giriş ekranını açıkça söylüyorsa üst ortada, adres
//!   başlığında (yükleniyor ekranı olabilir) ve giriş sözcüğü sayfa adının
//!   içinde geçiyorsa ("Otomatik giriş — Claude") hiç görünmez.
//!
//! E-posta kodu: düğmeyle giriş yapıldıktan sonra (4 dk) ya da öndeki
//! uygulamanın başlığı açıkça kod istiyorsa ("Steam Guard", "Doğrulama"…;
//! sözcüğün bir sohbet ya da dosya adında geçmesi yetmez) ada,
//! pencere öndeyken birkaç saniyede bir kasaya `Request::AppMailCode` sorar.
//! Kasa bağlı Gmail'de kod bulursa ya da uygulamaya bağlı kayıtta 2FA anahtarı
//! (TOTP) varsa düğme "Kod 123456" olur (2FA kodu her soruşta tazelenir); basınca kod
//! odaktaki kutuya yazılır. Kendiliğinden hiçbir şey yazılmaz. Kasa
//! kapalıyken açılmaz; Gmail bağlı değilse ve 2FA anahtarlı kayıt yoksa bir
//! süre hiç sorulmaz.
//!
//! Tarayıcı: tek istisna Firefox'ta Mozilla hesabının 2FA sayfası (eklentiler
//! orada çalışamaz, bkz. `pagecode`). Boş kod kutusunun içinde "Kod 123456",
//! kasa kilitliyse "Vault" düğmesi çıkar; kod yalnızca basınca yazılır.

use crate::pagecode;
use carlui_core::{
    vaultlink::{ask, has_totp_hint, linked_apps, Reply, Request},
    win,
};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{Accessibility::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

/// Ayarlardaki Carl Vault → "Uygulamalarda "Vault" düğmesi".
pub static ENABLED: AtomicBool = AtomicBool::new(true);

const TIMER: usize = 1;
const WM_DONE: u32 = WM_APP + 1;
/// Kasanın e-posta kodu yanıtı geldi (`CODE_REPLY`).
const WM_CODE: u32 = WM_APP + 2;
/// Kod izleme bu kadar sürer.
const WATCH_FOR: Duration = Duration::from_secs(4 * 60);
/// Kasaya en sık bu arayla sorulur (kasa Gmail'e kendi sıklığıyla bakar).
const CODE_POLL: Duration = Duration::from_secs(4);
/// Gmail bağlı değil / ayar kapalı: bu süre hiç sorulmaz.
const MAIL_OFF: Duration = Duration::from_secs(5 * 60);
/// Kod isteyen pencere başlıklarındaki sözcükler (küçük harf).
const CODE_WORDS: [&str; 14] = ["steam guard", "doğrulama", "dogrulama", "verification", "verify", "two-factor", "two-step", "2fa", "güvenlik kodu", "security code", "onay kodu", "one-time", "tek kullanımlık", "confirm your email"];
/// "Sayfa - Uygulama" başlığında sayfa adı bunlardan biriyse (ya da tek başına bir
/// `CODE_WORDS` sözcüğüyse) kod isteniyor demektir (küçük harf).
const CODE_PHRASES: [&str; 22] = [
    "doğrulama kodu",
    "doğrulama kodunu gir",
    "doğrulama kodunu girin",
    "e-posta doğrulama",
    "e-posta doğrulaması",
    "e-postanı doğrula",
    "e-postanızı doğrulayın",
    "iki adımlı doğrulama",
    "iki faktörlü doğrulama",
    "iki aşamalı doğrulama",
    "kimlik doğrulama",
    "verification code",
    "enter verification code",
    "enter security code",
    "email verification",
    "verify email",
    "verify your email",
    "verify your identity",
    "two-factor authentication",
    "two-step verification",
    "2-step verification",
    "one-time code",
];

/// Kod sorusunun yanıtı: (pencere, yanıt; kasa kapalıysa `None`).
static CODE_REPLY: Mutex<Option<(isize, Option<Reply>)>> = Mutex::new(None);
/// Mozilla sayfası için kasanın yanıtı geldi (`PAGE_REPLY`).
const WM_PAGE: u32 = WM_APP + 3;
/// Mozilla sayfasındaki düğmenin işi bitti (wp: oldu mu).
const WM_PAGE_DONE: u32 = WM_APP + 4;
const PAGE_SCAN: Duration = Duration::from_millis(500);
static PAGE_REPLY: Mutex<Option<(isize, PageCode)>> = Mutex::new(None);

/// Kasanın Mozilla 2FA sayfası için yanıtı.
#[derive(Clone, PartialEq)]
enum PageCode {
    /// Uyan kayıt yok (ya da henüz sorulmadı): düğme yok.
    No,
    Locked,
    Code(String),
}

/// Öndeki Firefox penceresi; başka pencere öne gelince unutulur.
struct Page {
    hwnd: HWND,
    next: Instant,
    scans: u32,
    found: Option<pagecode::Found>,
    asking: bool,
    asked: Option<Instant>,
    code: PageCode,
}

const SCAN_EVERY: Duration = Duration::from_millis(1500);
/// Taraması bu kadar süren pencere bir daha taranmaz (çok büyük ağaç).
const SLOW_SCAN: Duration = Duration::from_millis(400);

/// Düğmenin hiç görünmeyeceği uygulamalar (anahtar; bkz. `win::app_key_of`).
const SKIP: [&str; 12] = ["explorer", "shellexperiencehost", "startmenuexperiencehost", "searchhost", "searchapp", "lockapp", "logonui", "consent", "credentialuibroker", "keepass", "keepassxc", "bitwarden"];
/// Giriş ekranı başlıklarındaki sözcükler (küçük harf).
const LOGIN_WORDS: [&str; 9] = ["giriş", "oturum aç", "sign in", "sign-in", "log in", "login", "anmelden", "connexion", "iniciar sesión"];

/// E-posta kodu beklenen uygulama penceresi.
struct Watch {
    hwnd: HWND,
    until: Instant,
    /// Bu zamandan (Unix ms) sonra gelen postalar.
    since: i64,
    asking: bool,
    asked: Option<Instant>,
    code: Option<String>,
}

/// Bulunan parola kutusu (ekran koordinatı).
#[derive(Clone, Copy)]
struct Field {
    r: RECT,
    /// Kutunun içinde düğmeye ayrılabilecek yerin sağ sınırı: içeride "parolayı
    /// göster" gibi bir düğme varsa onun solu, yoksa kutunun sağı.
    end: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Idle,
    Busy,
    Failed(Instant),
}

struct State {
    btn: HWND,
    ua: Option<IUIAutomation>,
    /// Gösterildiği pencere.
    target: HWND,
    look: Look,
    /// Son tarama: pencere, zaman, bulunan kutu.
    scanned: (HWND, Option<Instant>, Option<Field>),
    slow: Vec<isize>,
    /// En az bir kez taranmış pencereler.
    warm: Vec<isize>,
    /// Son günlüğe yazılan Chromium adayı (pencere, başlık kesin mi, kutu var mı).
    noted: Option<(isize, bool, bool)>,
    chromium: (HWND, bool),
    linked: (Vec<String>, Option<Instant>),
    size: (i32, i32),
    scale: f32,
    watch: Option<Watch>,
    /// Kod izlemesi bitmiş pencereler (başlıkları yüzünden yeniden başlamasın).
    watched: Vec<isize>,
    /// Yazılmış kodlar (yeniden önerilmez).
    used: Vec<String>,
    mail_off: Option<Instant>,
    /// Düğme şu an kod gösteriyor.
    showing: Option<String>,
    page: Option<Page>,
    /// Düğme şu an Mozilla sayfasında duruyor.
    on_page: bool,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with(|s| s.borrow_mut().as_mut().map(f))
}

pub fn start() {
    let _ = std::thread::Builder::new().name("appfill".into()).spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let class = w!("CarlUI.VaultAppButton");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(btn) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, class, w!("Vault"), WS_POPUP, 0, 0, 10, 10, None, None, inst, None) else {
            carlui_core::warn!("uygulama düğmesi penceresi açılamadı");
            return;
        };
        let _ = SetLayeredWindowAttributes(btn, COLORREF(0), 245, LWA_ALPHA);
        let ua: Option<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
        if let Some(u2) = ua.as_ref().and_then(|u| u.cast::<IUIAutomation2>().ok()) {
            let _ = u2.SetConnectionTimeout(1000);
            let _ = u2.SetTransactionTimeout(1000);
        }
        ST.with(|s| {
            *s.borrow_mut() = Some(State {
                btn,
                ua,
                target: HWND::default(),
                look: Look::Idle,
                scanned: (HWND::default(), None, None),
                slow: Vec::new(),
                warm: Vec::new(),
                noted: None,
                chromium: (HWND::default(), false),
                linked: (Vec::new(), None),
                size: (0, 0),
                scale: 1.0,
                watch: None,
                watched: Vec::new(),
                used: Vec::new(),
                mail_off: None,
                showing: None,
                page: None,
                on_page: false,
            })
        });
        SetTimer(btn, TIMER, 250, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    r
}

/// Başlıkta giriş sözcüğü geçiyor mu. Tek başına yetmez: sohbet, belge ya da
/// sayfa adı da olabilir ("Otomatik giriş — Claude"); parola kutusu da aranır.
fn login_hint(title: &str) -> bool {
    let t = title.to_lowercase();
    LOGIN_WORDS.iter().any(|w| t.contains(w))
}

/// Giriş sözcüklü başlık giriş ekranını açıkça söylüyor mu: ya bölümsüz
/// ("Sign in to Steam") ya da bir bölümü yalnızca giriş sözü ("Sign in - Uygulama").
fn login_sure(title: &str) -> bool {
    let parts = sections(title);
    login_hint(title) && (parts.len() < 2 || parts.iter().any(|p| p == "giriş yap" || LOGIN_WORDS.contains(&p.as_str())))
}

/// Başlığın bölümleri, küçük harfle ("Sayfa — Uygulama" → "sayfa", "uygulama").
fn sections(title: &str) -> Vec<String> {
    let t = title.trim().to_lowercase().replace(['–', '—', '|', '•', '·'], "-");
    t.split(" - ").map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect()
}

/// Başlık giriş ekranını açıkça söylüyor mu (parola kutusu bulunamasa da düğme çıkar).
fn login_title(title: &str, key: &str, linked: &[String]) -> bool {
    let t = title.trim().to_lowercase();
    if login_hint(&t) {
        return login_sure(&t);
    }
    // Discord başlığı "<sayfa> - Discord" biçiminde yazar; giriş ekranında sayfa adı
    // boş olduğundan başlık " - Discord" olur (eski sürümlerde yalnızca "Discord").
    // İçerideyken "Friends - Discord" gibi. PTB/Canary: "Discord PTB" → `discordptb`.
    // Steam'in ana penceresi de "Steam" olduğundan Steam yalnızca sözcükle.
    let b = t.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '|' | '•' | '·' | ':'));
    let squashed: String = b.chars().filter(|c| !c.is_whitespace()).collect();
    let bare = !b.is_empty() && (b == key || squashed == key || b == win::app_display(key).to_lowercase());
    bare && key != "steam" && (key.starts_with("discord") || linked.iter().any(|k| k == key))
}

/// "<sayfa> - <Uygulama>" başlığında sayfa adı bir adres mi
/// ("discord.com/app?_=1795366828405 - Discord"). Sayfa kendine başlık
/// vermediğinde Chromium adresi yazar: Discord'un giriş ekranı böyle görünür
/// ama yükleniyor ekranı da öyle; bu yüzden yalnızca parola kutusu bulunursa
/// giriş ekranı sayılır.
fn url_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    let page = t.rsplit_once(" - ").map_or(t.as_str(), |(p, _)| p).trim();
    !page.is_empty() && !page.contains(char::is_whitespace) && page.contains('.') && page.contains('/')
}

/// Başlık e-posta kodu istiyor mu: ya bölümsüz ve içinde kod sözcüğü var ("Steam
/// Guard", "Doğrulama kodu") ya da bir bölümü yalnızca kod isteği ("Verify your
/// email - Epic Games"). Sözcük sohbet, dosya ya da kanal adının içindeyse
/// ("Vault 2FA kodları — Claude") sayılmaz.
fn code_title(title: &str) -> bool {
    match sections(title).as_slice() {
        [one] => CODE_WORDS.iter().any(|w| one.contains(w)),
        parts => parts.iter().any(|p| CODE_WORDS.contains(&p.as_str()) || CODE_PHRASES.contains(&p.as_str())),
    }
}

/// Düğmenin parola kutusuna göre yeri. `inside`: kutunun içinde, sağ ucunda
/// (en az düğme kadar yazı yeri kalıyorsa); yoksa sağında, pencereye sığmıyorsa
/// yine içinde.
fn spot(f: Field, win: RECT, (bw, bh): (i32, i32), inside: bool) -> (i32, i32) {
    let r = f.r;
    let y = r.top + (r.bottom - r.top - bh) / 2;
    if inside && r.bottom - r.top >= bh && f.end - r.left >= bw * 2 + 6 {
        return (f.end - 6 - bw, y);
    }
    let x = if r.right + 6 + bw <= win.right { r.right + 6 } else { (r.right - bw - 4).max(r.left) };
    (x, y)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Kodu odaktaki kutuya harf harf yazar (tek haneli kutu dizileri kendiliğinden
/// ilerler). Pencere önden çekilirse ya da `go` yanlışsa durur; kod başka yere
/// gitmez. Hepsi yazıldıysa `true`.
pub fn type_code(target: HWND, code: &str, go: impl Fn() -> bool) -> bool {
    std::thread::sleep(Duration::from_millis(60));
    for u in code.encode_utf16() {
        if unsafe { GetForegroundWindow() } != target || !go() {
            carlui_core::warn!("uygulama düğmesi: pencere ya da kutu önde değil; kod yazılmadı");
            return false;
        }
        let key = |up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: u, dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE }, time: 0, dwExtraInfo: 0 } },
        };
        unsafe {
            SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    carlui_core::info!("uygulama düğmesi: kod yazıldı");
    true
}

/// İsteği kasaya yollar; kasa çalışmıyorsa başlatıp yeniden dener.
fn ask_starting(req: &Request) -> bool {
    let mut reply = ask(req);
    if reply.is_err() {
        let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("carlui-vault.exe")));
        if exe.is_some_and(|e| std::process::Command::new(e).spawn().is_ok()) {
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(250));
                reply = ask(req);
                if reply.is_ok() {
                    break;
                }
            }
        }
    }
    match &reply {
        Ok(r) if r.ok => true,
        Ok(r) => {
            carlui_core::warn!("uygulama düğmesi: kasa reddetti: {}", r.message);
            false
        }
        Err(e) => {
            carlui_core::warn!("uygulama düğmesi: kasaya ulaşılamadı: {e}");
            false
        }
    }
}

/// Kutunun sağ yarısındaki düğmelerin ("parolayı göster") solu; yoksa kutunun sağı.
unsafe fn inner_end(ua: &IUIAutomation, root: &IUIAutomationElement, r: RECT) -> i32 {
    let buttons = || {
        let cond = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0)).ok()?;
        let list = root.FindAll(TreeScope_Descendants, &cond).ok()?;
        Some((0..list.Length().ok()?).filter_map(|i| list.GetElement(i).ok()?.CurrentBoundingRectangle().ok()).collect::<Vec<_>>())
    };
    end_before(r, &buttons().unwrap_or_default())
}

fn end_before(r: RECT, buttons: &[RECT]) -> i32 {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    buttons.iter().filter(|b| b.right > b.left && b.left > cx && b.left < r.right && b.top <= cy && b.bottom >= cy).map(|b| b.left).min().unwrap_or(r.right)
}

impl State {
    fn linked(&mut self) -> &[String] {
        if self.linked.1.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.linked = (linked_apps(), Some(Instant::now()));
        }
        &self.linked.0
    }

    /// Penceredeki görünür parola kutusu.
    fn password_field(&mut self, hwnd: HWND) -> Option<Field> {
        let fresh = self.scanned.0 == hwnd && self.scanned.1.is_some_and(|t| t.elapsed() < SCAN_EVERY);
        if fresh {
            return self.scanned.2;
        }
        if self.slow.contains(&(hwnd.0 as isize)) {
            return None;
        }
        // Chromium erişilebilirlik ağacını ilk istekte kurar: o tarama yavaş ve boş
        // olabilir. İlk taramada pencere atlanacaklara konmaz ve boş sonuç kısa tutulur.
        let first = !self.warm.contains(&(hwnd.0 as isize));
        if first {
            if self.warm.len() > 64 {
                self.warm.clear();
            }
            self.warm.push(hwnd.0 as isize);
        }
        let started = Instant::now();
        let found = self.ua.as_ref().and_then(|ua| unsafe {
            let pass = ua.CreatePropertyCondition(UIA_IsPasswordPropertyId, &VARIANT::from(true)).ok()?;
            let shown = ua.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false)).ok()?;
            let cond = ua.CreateAndCondition(&pass, &shown).ok()?;
            let root = ua.ElementFromHandle(hwnd).ok()?;
            let el = root.FindFirst(TreeScope_Descendants, &cond).ok()?;
            if !el.CurrentIsEnabled().ok()?.as_bool() {
                return None;
            }
            let r = el.CurrentBoundingRectangle().ok()?;
            if r.right <= r.left || r.bottom <= r.top {
                return None;
            }
            // Düğme yalnızca Chromium pencerelerinde kutunun içine konur.
            let end = if self.chromium == (hwnd, true) { inner_end(ua, &root, r) } else { r.right };
            Some(Field { r, end })
        });
        if started.elapsed() > SLOW_SCAN && !first {
            carlui_core::info!("uygulama düğmesi: {} taraması yavaş, bu pencere atlanacak", win::class_name(hwnd));
            if self.slow.len() > 64 {
                self.slow.clear();
            }
            self.slow.push(hwnd.0 as isize);
        }
        // İlk tarama boşsa 300 ms sonra yeniden bakılır (1,5 sn yerine).
        let at = if first && found.is_none() { Instant::now().checked_sub(SCAN_EVERY - Duration::from_millis(300)) } else { None };
        self.scanned = (hwnd, Some(at.unwrap_or_else(Instant::now)), found);
        found
    }

    /// Düğmenin görünebileceği bir uygulama penceresiyse anahtarı.
    fn app_of(&mut self, fg: HWND) -> Option<String> {
        unsafe {
            if fg.is_invalid() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() || GetAncestor(fg, GA_ROOT) != fg {
                return None;
            }
        }
        let class = win::class_name(fg);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") || class.starts_with("CarlUI.") {
            return None;
        }
        let exe = win::window_exe(fg);
        if exe.is_empty() || win::is_browser(&exe) {
            return None;
        }
        let key = win::app_key_of(&exe);
        if key.is_empty() || key.starts_with("carlui") || SKIP.contains(&key.as_str()) {
            return None;
        }
        if win::game_in_front() || win::window_like_game(fg) {
            return None;
        }
        let dpi = unsafe { GetDpiForWindow(fg) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        Some(key)
    }

    /// Düğme bu pencerede nerede görünmeli (sol üst köşe, ekran koordinatı).
    fn place(&mut self, fg: HWND, key: &str) -> Option<(i32, i32)> {
        let size = self.button_size();
        let wr = rect(fg);
        if self.chromium.0 != fg {
            self.chromium = (fg, win::is_chromium_window(fg));
        }
        if self.chromium.1 {
            let t = title(fg);
            let linked = self.linked().to_vec();
            let sure = login_title(&t, key, &linked);
            if !sure && !url_title(&t) && !login_hint(&t) {
                return None;
            }
            // Giriş ekranına benzeyen pencere: kutuyu sor. Chromium ağacı ilk istekte
            // kurulur; ilk tarama boş dönebilir, sonraki taramada kutu bulunur.
            let field = self.password_field(fg).filter(|f| f.r.left >= wr.left && f.r.right <= wr.right && f.r.top >= wr.top && f.r.bottom <= wr.bottom);
            let note = (fg.0 as isize, sure, field.is_some());
            if self.noted != Some(note) {
                self.noted = Some(note);
                carlui_core::info!("uygulama düğmesi: {key} giriş ekranı adayı ({t:?}): başlık kesin={sure}, parola kutusu={}", field.is_some());
            }
            if let Some(f) = field {
                return Some(spot(f, wr, size, true));
            }
            // Başlık adresse (yükleniyor ekranı da olabilir) ya da giriş sözcüğü sayfa
            // adının içinde geçiyorsa kutu olmadan gösterilmez.
            return sure.then(|| (wr.left + (wr.right - wr.left - size.0) / 2, wr.top + (8.0 * self.scale) as i32));
        }
        // Yerel: ekranın çoğunu kaplayan pencereler (IDE, ofis…) taranmaz.
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi);
        }
        let area = |r: RECT| ((r.right - r.left).max(0) as i64) * ((r.bottom - r.top).max(0) as i64);
        if unsafe { IsZoomed(fg) }.as_bool() || area(wr) * 10 > area(mi.rcWork) * 6 {
            return None;
        }
        self.password_field(fg).map(|f| spot(f, wr, size, false))
    }

    fn tick(&mut self) {
        if let Look::Failed(at) = self.look {
            if at.elapsed() > Duration::from_millis(2500) {
                self.look = Look::Idle;
                unsafe {
                    let _ = InvalidateRect(self.btn, None, true);
                }
            }
        }
        if self.look == Look::Busy {
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.btn {
            return;
        }
        if let Some((pos, code)) = self.page_spot(fg) {
            if !self.on_page || self.showing != code {
                (self.on_page, self.showing) = (true, code);
                unsafe {
                    let _ = InvalidateRect(self.btn, None, true);
                }
            }
            return self.put(fg, Some(pos));
        }
        self.on_page = false;
        let key = if ENABLED.load(Ordering::Relaxed) { self.app_of(fg) } else { None };
        self.track(fg, key.is_some());
        let code = key.as_ref().and(self.watch.as_ref()).filter(|w| w.hwnd == fg).and_then(|w| w.code.clone());
        if self.showing != code {
            self.showing = code;
            unsafe {
                let _ = InvalidateRect(self.btn, None, true);
            }
        }
        let (w, _) = self.button_size();
        let spot = key.and_then(|k| self.place(fg, &k));
        // Kod varken pencere giriş ekranı değilse düğme üst ortada durur.
        let spot = spot.or_else(|| {
            self.showing.as_ref()?;
            let wr = rect(fg);
            Some((wr.left + (wr.right - wr.left - w) / 2, wr.top + (8.0 * self.scale) as i32))
        });
        self.put(fg, spot);
    }

    /// Köşenin çapı (GDI yarıçap değil çap ister).
    fn corner(&self, w: i32, h: i32) -> i32 {
        (carlui_core::corner::at(w as f32, h as f32, self.scale) * 2.0).round() as i32
    }

    /// Düğmeyi `spot`'a koyar; `None` ise gizler.
    fn put(&mut self, fg: HWND, spot: Option<(i32, i32)>) {
        let (w, h) = self.button_size();
        unsafe {
            match spot {
                Some((x, y)) => {
                    self.target = fg;
                    if self.size != (w, h) {
                        self.size = (w, h);
                        let d = self.corner(w, h);
                        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
                        let _ = SetWindowRgn(self.btn, rgn, true);
                    }
                    let _ = SetWindowPos(self.btn, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
                None => {
                    if IsWindowVisible(self.btn).as_bool() {
                        let _ = ShowWindow(self.btn, SW_HIDE);
                    }
                    self.target = HWND::default();
                }
            }
        }
    }

    /// Öndeki pencere Mozilla'nın 2FA sayfasıysa düğmenin yeri ve göstereceği
    /// kod (kasa kilitliyse `None`).
    fn page_spot(&mut self, fg: HWND) -> Option<((i32, i32), Option<String>)> {
        if !crate::bridge::VAULT_FILL.load(Ordering::Relaxed) || !pagecode::candidate(fg, &title(fg)) || unsafe { IsIconic(fg) }.as_bool() {
            self.page = None;
            return None;
        }
        let ua = self.ua.clone()?;
        let now = Instant::now();
        let p = match &mut self.page {
            Some(p) if p.hwnd == fg => p,
            p => p.insert(Page { hwnd: fg, next: now, scans: 0, found: None, asking: false, asked: None, code: PageCode::No }),
        };
        if now >= p.next {
            let had = p.found.is_some();
            p.found = pagecode::find(&ua, fg);
            p.scans += 1;
            // Firefox erişilebilirliği ilk istekte kurar; o taramalar yavaş olabilir.
            let slow = now.elapsed() > SLOW_SCAN && p.scans > 3;
            p.next = Instant::now() + if slow { Duration::from_secs(10) } else { PAGE_SCAN };
            if !had && p.found.is_some() {
                carlui_core::info!("uygulama düğmesi: Mozilla 2FA sayfası doğrulandı");
            }
        } else if p.found.as_mut().is_some_and(|f| f.refresh().is_none()) {
            p.found = None;
        }
        let f = p.found.as_ref().filter(|f| f.empty)?;
        let r = f.r;
        // Kilitliyken sık sorulur: kilit açılınca kod hemen çıksın.
        let every = if p.code == PageCode::Locked { Duration::from_secs(1) } else { CODE_POLL };
        if !p.asking && p.asked.is_none_or(|t| t.elapsed() >= every) {
            p.asking = true;
            p.asked = Some(now);
            let (h, btn) = (fg.0 as isize, self.btn.0 as isize);
            let _ = std::thread::Builder::new().name("appfill-page".into()).spawn(move || {
                let code = match ask(&Request::SiteTotp { url: pagecode::SITE.into() }) {
                    Ok(r) if r.locked => PageCode::Locked,
                    Ok(r) if r.ok && !r.code.is_empty() => PageCode::Code(r.code),
                    Ok(_) => PageCode::No,
                    // Kasa çalışmıyor: 2FA'lı kayıt varsa düğme kasayı açar.
                    Err(_) if has_totp_hint() => PageCode::Locked,
                    Err(_) => PageCode::No,
                };
                if let Ok(mut g) = PAGE_REPLY.lock() {
                    *g = Some((h, code));
                }
                unsafe {
                    let _ = PostMessageW(HWND(btn as _), WM_PAGE, WPARAM(0), LPARAM(0));
                }
            });
        }
        let code = match &p.code {
            PageCode::No => return None,
            PageCode::Locked => None,
            PageCode::Code(c) => Some(c.clone()),
        };
        let wr = rect(fg);
        if r.left < wr.left || r.right > wr.right || r.top < wr.top || r.bottom > wr.bottom {
            return None;
        }
        let dpi = unsafe { GetDpiForWindow(fg) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let size = self.size_for(code.as_deref());
        Some((spot(Field { r, end: r.right }, wr, size, true), code))
    }

    fn on_page_reply(&mut self) {
        let Some((h, code)) = PAGE_REPLY.lock().ok().and_then(|mut g| g.take()) else { return };
        if let Some(p) = self.page.as_mut().filter(|p| p.hwnd.0 as isize == h) {
            p.asking = false;
            p.code = code;
            self.tick();
        }
    }

    /// Mozilla sayfasındaki düğme: kodu yazar ya da kilitli kasayı öne getirir.
    fn click_page(&mut self) {
        let typing = self.showing.is_some();
        self.look = Look::Busy;
        unsafe {
            if typing {
                let _ = ShowWindow(self.btn, SW_HIDE);
            } else {
                let _ = InvalidateRect(self.btn, None, true);
            }
        }
        let (h, btn) = (self.target.0 as isize, self.btn.0 as isize);
        let _ = std::thread::Builder::new().name("appfill-page".into()).spawn(move || {
            let ok = if typing {
                let done = pagecode::fill(HWND(h as _));
                if let Err(e) = &done {
                    carlui_core::warn!("uygulama düğmesi: Mozilla kodu yazılmadı: {e}");
                }
                done.is_ok()
            } else {
                ask_starting(&Request::Open { back: h })
            };
            unsafe {
                let _ = PostMessageW(HWND(btn as _), WM_PAGE_DONE, WPARAM(ok as usize), LPARAM(0));
            }
        });
    }

    /// Düğmenin boyutu (kod gösterirken kodun uzunluğuna göre geniş).
    fn button_size(&self) -> (i32, i32) {
        self.size_for(self.showing.as_deref())
    }

    fn size_for(&self, code: Option<&str>) -> (i32, i32) {
        let w = match code {
            Some(c) => 66.0 + 8.5 * c.chars().count() as f32,
            None => 86.0,
        };
        ((w * self.scale) as i32, (28.0 * self.scale) as i32)
    }

    fn remember(&mut self, hwnd: HWND) {
        if self.watched.len() > 64 {
            self.watched.clear();
        }
        self.watched.push(hwnd.0 as isize);
    }

    /// `hwnd` için e-posta kodu izlemesini başlatır (`back`: bu kadar önceki postalar da sayılır).
    fn start_watch(&mut self, hwnd: HWND, back: Duration) {
        if self.mail_off.is_some_and(|t| t.elapsed() < MAIL_OFF) {
            return;
        }
        self.watched.retain(|h| *h != hwnd.0 as isize);
        carlui_core::info!("uygulama düğmesi: {} için kod bekleniyor ({:?})", win::app_key_of(&win::window_exe(hwnd)), title(hwnd));
        self.watch = Some(Watch { hwnd, until: Instant::now() + WATCH_FOR, since: now_ms() - back.as_millis() as i64, asking: false, asked: None, code: None });
    }

    /// İzlemeyi sürdürür: süresi dolanı bırakır, kod isteyen başlıkta başlatır,
    /// izlenen pencere öndeyse kasaya sorar.
    fn track(&mut self, fg: HWND, eligible: bool) {
        let ended = self.watch.as_ref().is_some_and(|w| Instant::now() > w.until || !unsafe { IsWindow(w.hwnd) }.as_bool());
        if ended {
            if let Some(w) = self.watch.take() {
                self.remember(w.hwnd);
            }
        }
        if self.watch.is_none() && eligible && !self.watched.contains(&(fg.0 as isize)) && code_title(&title(fg)) {
            self.start_watch(fg, Duration::from_secs(3 * 60));
        }
        let btn = self.btn.0 as isize;
        let Some(w) = self.watch.as_mut() else { return };
        if w.hwnd != fg || w.asking || w.asked.is_some_and(|t| t.elapsed() < CODE_POLL) {
            return;
        }
        w.asking = true;
        w.asked = Some(Instant::now());
        let (hwnd, since) = (w.hwnd.0 as isize, w.since);
        let _ = std::thread::Builder::new().name("appfill-code".into()).spawn(move || {
            // Kasa kapalıysa açılmaz: kod isteyen her pencerede kasa başlamasın.
            let reply = ask(&Request::AppMailCode { hwnd, since }).ok();
            if let Ok(mut g) = CODE_REPLY.lock() {
                *g = Some((hwnd, reply));
            }
            unsafe {
                let _ = PostMessageW(HWND(btn as _), WM_CODE, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// Kasanın kod yanıtı.
    fn on_code(&mut self) {
        let Some((h, reply)) = CODE_REPLY.lock().ok().and_then(|mut g| g.take()) else { return };
        let Some(w) = self.watch.as_mut().filter(|w| w.hwnd.0 as isize == h) else { return };
        w.asking = false;
        match reply {
            Some(r) if r.locked => {} // kilit açılınca kod çıkar
            Some(r) if r.ok => {
                if !r.code.is_empty() && !self.used.contains(&r.code) {
                    w.code = Some(r.code);
                }
            }
            other => {
                // Kasa kapalı (yalnızca bu pencere) ya da Gmail bağlı değil / ayar kapalı.
                let hwnd = w.hwnd;
                self.watch = None;
                self.remember(hwnd);
                if let Some(r) = other {
                    carlui_core::info!("uygulama düğmesi: kod sorulmayacak: {}", r.message);
                    self.mail_off = Some(Instant::now());
                }
            }
        }
    }

    fn click(&mut self) {
        if self.look == Look::Busy || self.target.is_invalid() {
            return;
        }
        if self.on_page {
            return self.click_page();
        }
        if let Some(code) = self.showing.take() {
            let target = self.target;
            self.used.push(code.clone());
            self.watch = None;
            self.remember(target);
            unsafe {
                let _ = ShowWindow(self.btn, SW_HIDE);
            }
            let h = target.0 as isize;
            let _ = std::thread::Builder::new().name("appfill-type".into()).spawn(move || type_code(HWND(h as _), &code, || true));
            return;
        }
        self.look = Look::Busy;
        unsafe {
            let _ = InvalidateRect(self.btn, None, true);
        }
        let target = self.target.0 as isize;
        let btn = self.btn.0 as isize;
        let _ = std::thread::Builder::new().name("appfill-ask".into()).spawn(move || {
            let ok = ask_starting(&Request::AppFill { hwnd: target });
            unsafe {
                let _ = PostMessageW(HWND(btn as _), WM_DONE, WPARAM(ok as usize), LPARAM(0));
            }
        });
    }

    fn paint(&self, hwnd: HWND) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let failed = matches!(self.look, Look::Failed(_));
            let bg = CreateSolidBrush(COLORREF(if failed { 0x002A2A6E } else { 0x00261E1C }));
            FillRect(dc, &r, bg);
            let _ = DeleteObject(bg);
            let edge = CreateSolidBrush(COLORREF(0x00FFC24C));
            let d = self.corner(r.right, r.bottom);
            let rgn = CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, d, d);
            let _ = FrameRgn(dc, rgn, edge, 1, 1);
            let _ = DeleteObject(rgn);
            let _ = DeleteObject(edge);
            SetBkMode(dc, TRANSPARENT);
            let px = |v: f32| -(v * self.scale) as i32;
            let glyph = CreateFontW(px(13.0), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe MDL2 Assets"));
            let text = CreateFontW(px(13.0), 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI"));
            let pad = (10.0 * self.scale) as i32;
            let gw = (18.0 * self.scale) as i32;
            let old = SelectObject(dc, glyph);
            SetTextColor(dc, COLORREF(0x00FFC24C));
            let mut gr = RECT { left: pad, top: 0, right: pad + gw, bottom: r.bottom };
            let icon = if failed {
                "\u{E783}"
            } else if self.showing.is_some() && self.on_page {
                "\u{E8D7}" // anahtar
            } else if self.showing.is_some() {
                "\u{E715}" // posta
            } else {
                "\u{E72E}"
            };
            let mut g: Vec<u16> = icon.encode_utf16().collect();
            DrawTextW(dc, &mut g, &mut gr, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
            SelectObject(dc, text);
            SetTextColor(dc, COLORREF(0x00F2F2F2));
            let label = match (&self.showing, self.look) {
                (_, Look::Busy) => "…".to_string(),
                (_, Look::Failed(_)) => carlui_core::t!("Olmadı", "Failed").to_string(),
                (Some(code), Look::Idle) => format!("{} {code}", carlui_core::t!("Kod", "Code")),
                (None, Look::Idle) => "Vault".to_string(),
            };
            let mut tr = RECT { left: pad + gw + (4.0 * self.scale) as i32, top: 0, right: r.right - pad / 2, bottom: r.bottom };
            let mut l: Vec<u16> = label.encode_utf16().collect();
            DrawTextW(dc, &mut l, &mut tr, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS);
            SelectObject(dc, old);
            let _ = DeleteObject(glyph);
            let _ = DeleteObject(text);
            let _ = EndPaint(hwnd, &ps);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wp.0 == TIMER => {
            with(|s| s.tick());
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with(|s| s.click());
            LRESULT(0)
        }
        WM_DONE => {
            with(|s| {
                s.look = if wp.0 != 0 { Look::Idle } else { Look::Failed(Instant::now()) };
                if wp.0 != 0 {
                    // Kasa öne geldi ya da yazıyor: düğme yeni öndeki pencereye göre yeniden konur.
                    let _ = ShowWindow(s.btn, SW_HIDE);
                    // Giriş sonrası site e-postayla kod yollayabilir.
                    let target = s.target;
                    s.start_watch(target, Duration::from_secs(60));
                }
                let _ = InvalidateRect(s.btn, None, true);
            });
            LRESULT(0)
        }
        WM_CODE => {
            with(|s| s.on_code());
            LRESULT(0)
        }
        WM_PAGE => {
            with(|s| s.on_page_reply());
            LRESULT(0)
        }
        WM_PAGE_DONE => {
            with(|s| {
                s.look = if wp.0 != 0 { Look::Idle } else { Look::Failed(Instant::now()) };
                if let Some(p) = s.page.as_mut() {
                    (p.next, p.asked) = (Instant::now(), None);
                }
                let _ = InvalidateRect(s.btn, None, true);
                s.tick();
            });
            LRESULT(0)
        }
        WM_PAINT => {
            if with(|s| s.paint(hwnd)).is_none() {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::{code_title, end_before, login_hint, login_title, spot, url_title, Field, RECT};

    const fn rc(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    /// Steam giriş penceresi: parola kutusunun 40 px sağında QR kod durur.
    #[test]
    fn button_stays_off_the_qr() {
        let (win, pass, qr_left, size) = (rc(0, 0, 705, 440), rc(32, 200, 428, 241), 468, (86, 28));
        let (x, y) = spot(Field { r: pass, end: pass.right }, win, size, true);
        assert!(x >= pass.left + size.0 && x + size.0 <= pass.right && x + size.0 < qr_left);
        assert!(y >= pass.top && y + size.1 <= pass.bottom);
        // Yerel pencerelerde yeri değişmedi: kutunun sağında.
        assert_eq!(spot(Field { r: pass, end: pass.right }, win, size, false), (434, 206));
        // Dar kutuda içeri konmaz, yazıyı kapatmasın.
        let narrow = rc(32, 200, 180, 241);
        assert_eq!(spot(Field { r: narrow, end: narrow.right }, win, size, true).0, 186);
    }

    /// "Parolayı göster" düğmesi kapanmaz.
    #[test]
    fn button_stays_off_the_eye() {
        let pass = rc(32, 200, 428, 241);
        let eye = rc(396, 208, 420, 232);
        let sign_in = rc(80, 280, 380, 320);
        assert_eq!(end_before(pass, &[sign_in, eye]), 396);
        assert_eq!(end_before(pass, &[sign_in]), 428);
        let (x, _) = spot(Field { r: pass, end: 396 }, rc(0, 0, 705, 440), (86, 28), true);
        assert!(x + 86 <= eye.left);
    }

    /// Canlı pencerede adım adım: `CARLUI_HWND=<ondalık> cargo test -p carlui-island live_window -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_window() {
        use super::*;
        let h: isize = std::env::var("CARLUI_HWND").unwrap().parse().unwrap();
        let hwnd = HWND(h as _);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let ua: Option<IUIAutomation> = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
        let mut s = State { btn: HWND::default(), ua, target: HWND::default(), look: Look::Idle, scanned: (HWND::default(), None, None), slow: Vec::new(), warm: Vec::new(), noted: None, watch: None, watched: Vec::new(), used: Vec::new(), mail_off: None, showing: None, page: None, on_page: false, chromium: (HWND::default(), false), linked: (Vec::new(), None), size: (0, 0), scale: 1.0 };
        let t = title(hwnd);
        let exe = win::window_exe(hwnd);
        println!("title={t:?} exe={exe} key={} chromium={} game={} game_front={}", win::app_key_of(&exe), win::is_chromium_window(hwnd), win::window_like_game(hwnd), win::game_in_front());
        println!("login_title={} url_title={}", login_title(&t, &win::app_key_of(&exe), &[]), url_title(&t));
        for i in 0..4 {
            s.scanned.1 = None;
            let started = Instant::now();
            println!("scan {i}: {:?} {:?}", s.password_field(hwnd).map(|f| (f.r.left, f.r.top, f.r.right, f.r.bottom, f.end)), started.elapsed());
            std::thread::sleep(Duration::from_millis(300));
        }
        s.scanned.1 = None;
        println!("place={:?}", s.app_of(hwnd).and_then(|k| s.place(hwnd, &k)));
        unsafe {
            let ua = s.ua.as_ref().unwrap();
            let edits = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_EditControlTypeId.0)).unwrap();
            let list = ua.ElementFromHandle(hwnd).unwrap().FindAll(TreeScope_Descendants, &edits).unwrap();
            for i in 0..list.Length().unwrap() {
                let e = list.GetElement(i).unwrap();
                println!("edit {i}: {:?} pw={:?} off={:?}", e.CurrentName().map(|n| n.to_string()), e.CurrentIsPassword().map(|b| b.as_bool()), e.CurrentIsOffscreen().map(|b| b.as_bool()));
            }
            // Gerçek Win32 parola kutusu: koşul çalışıyor mu.
            let host = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("pwtest"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200, None, None, None, None).unwrap();
            let _pw = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(0x20), 10, 10, 200, 24, host, None, None, None).unwrap();
            println!("win32 password: {:?}", s.password_field(host).map(|f| (f.r.left, f.r.top, f.r.right, f.r.bottom, f.end)));
            let _ = DestroyWindow(host);
        }
    }

    #[test]
    fn url_titles() {
        assert!(url_title("discord.com/app?_=1795366828405 - Discord"), "Discord giriş ekranı");
        assert!(url_title("https://discord.com/login - Discord"));
        assert!(!url_title("Friends - Discord"));
        assert!(!url_title("#genel | Sunucu - Discord"));
        assert!(!url_title(" - Discord"));
        assert!(!url_title("Steam"));
    }

    #[test]
    fn code_titles() {
        assert!(code_title("Steam Guard"));
        assert!(code_title("Doğrulama kodu"));
        assert!(code_title("Verify your email - Epic Games"));
        assert!(!code_title("Visual Studio Code"));
        assert!(!code_title("Friends - Discord"));
        assert!(!code_title(""));
        for t in ["Uygulama | Doğrulama kodu", "Steam Guard - Steam", "Two-Factor Authentication — Uygulama"] {
            assert!(code_title(t), "{t}");
        }
        for t in ["Vault 2FA kodları otomatik giriş — Claude", "verify.rs - CarlUI - Visual Studio Code", "#doğrulama | Sunucu - Discord"] {
            assert!(!code_title(t), "{t}: sayfa adı, kod isteği değil");
        }
    }

    #[test]
    fn login_titles() {
        let none: Vec<String> = Vec::new();
        assert!(login_title("Steam'e Giriş Yap", "steam", &none));
        assert!(login_title("Sign in to Steam", "steam", &none));
        assert!(!login_title("Steam", "steam", &["steam".into()]), "Steam ana penceresi");
        assert!(login_title("Discord", "discord", &none));
        assert!(login_title(" - Discord", "discord", &none), "güncel Discord giriş ekranı");
        assert!(login_title(" - Discord PTB", "discordptb", &none));
        assert!(!login_title("Friends - Discord", "discord", &none));
        assert!(!login_title("#genel | Sunucu - Discord", "discord", &none));
        assert!(!login_title(" - ", "discord", &none));
        assert!(!login_title(" - Steam", "steam", &["steam".into()]));
        assert!(!login_title("Riot Client", "riotclientux", &none));
        assert!(login_title("Riotclientux", "riotclientux", &["riotclientux".into()]));
        assert!(!login_title("Untitled - Notepad", "notepad", &none));
        assert!(login_title("Sign in - Epic Games", "epicgameslauncher", &none));
        assert!(login_title("Uygulama | Giriş Yap", "uygulama", &none));
        for t in ["Vault 2FA kodları otomatik giriş — Claude", "login.rs - CarlUI - Visual Studio Code", "#giriş | Sunucu - Discord"] {
            assert!(!login_title(t, "claude", &none) && login_hint(t), "{t}: yalnızca parola kutusuyla");
        }
    }
}
