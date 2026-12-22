//! Arama ve pano sayfasındaki "Spotify" bölümü: hesabı bağlama rehberi (uygulama
//! oluştur, dönüş adresini ekle, Client ID'yi yapıştır → Bağlan), bağlantı
//! durumu ve "Bağlantıyı kes". Bağlanma (PKCE, tarayıcıda onay) arka plan iş
//! parçacığında yürür; pencere donmaz. Anahtarlar `carlui_spotify` içinde
//! DPAPI ile şifrelenip saklanır, ayar dosyasına hiçbir şey yazılmaz.

use crate::{
    input::{Form, Input},
    ui::{Flow, P},
    Act, App,
};
use carlui_ui::{
    paint::{Align, ORANGE, R, TEXT},
    tween,
};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::HWND,
        Graphics::{Direct2D::D2D1_ANTIALIAS_MODE_ALIASED, Gdi::InvalidateRect},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

const DASHBOARD: &str = "https://developer.spotify.com/dashboard";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpotifyAct {
    /// Client ID alanına yazmaya başla.
    Edit,
    /// Yazılan kimlikle bağlan (tarayıcıda onay açılır).
    Connect,
    /// Süren bağlanma denemesinden vazgeç.
    Cancel,
    Disconnect,
    /// Spotify geliştirici panosunu tarayıcıda aç.
    Dashboard,
    /// Dönüş adresini panoya kopyala.
    CopyRedirect,
    /// Soloist API anahtarı alanına yazmaya başla.
    KeyEdit,
    /// Yazılan anahtarı şifreleyip sakla.
    KeySave,
    /// Kayıtlı anahtarı sil (Soloist durur).
    KeyClear,
    /// Soloist'i indir ya da güncelle.
    Download,
    /// Süren indirmeden vazgeç.
    DownloadCancel,
    /// Güvenlik duvarında Soloist'e yerel ağ izni ver (yönetici onayı sorulur).
    Firewall,
    /// Özet kartını aç / kapat.
    Toggle(Fold),
}

const INFO: (&str, &str) = (
    "Ada aramasında \"sp <şarkı>\" yazıp Enter'a basınca şarkı Spotify penceresi öne gelmeden çalar; \"sp @<liste>\" çalma listelerini gösterir. Bunun için kendi Spotify geliştirici uygulamanın Client ID'si gerekir; istemci sırrı istenmez. Bağlantı anahtarı yalnızca bu Windows kullanıcısında çözülebilecek biçimde şifrelenip saklanır. Spotify'a yalnızca aradığın şarkı ya da liste adı ve çalma isteği gider.",
    "Type \"sp <song>\" in island search and press Enter to play it without bringing the Spotify window forward; \"sp @<playlist>\" lists your playlists. This needs the Client ID of your own Spotify developer app; no client secret is asked for. The connection token is stored encrypted so that only this Windows user can read it. Only the song or playlist name you search for and the play request are sent to Spotify.",
);

#[derive(Default)]
struct State {
    /// Alana yazılan kimlik (alan kapansa da kalır); ilk çizimde kayıtlıdan dolar.
    id: Option<String>,
    connecting: bool,
    cancel: Arc<AtomicBool>,
    /// Son denemenin sonucu: hata metni ya da başarı.
    last: Option<Result<(), String>>,
    /// "Kopyalandı" geri bildirimi.
    copied: bool,
    /// Arka plan denemesinin sonucu (pencere iş parçacığı çizimde alır).
    shared: Arc<Mutex<Option<Result<(), String>>>>,
    /// Soloist anahtar alanına yazılan metin (yalnızca bellekte; ekranda maskeli).
    key: String,
    /// Anahtar kaydedilemediyse nedeni.
    key_err: Option<String>,
    downloading: bool,
    dl_cancel: Arc<AtomicBool>,
    /// İnen / toplam bayt.
    dl_prog: Arc<(AtomicU64, AtomicU64)>,
    dl_shared: Arc<Mutex<Option<Result<(), String>>>>,
    /// Son indirmenin hatası.
    dl_err: Option<String>,
    /// Ağ izni ekleniyor (yönetici onayı bekleniyor).
    fw_busy: bool,
    fw_shared: Arc<Mutex<Option<Result<(), String>>>>,
    fw_err: Option<String>,
    /// Açılır kartlar (varsayılan kapalı).
    open_account: bool,
    open_soloist: bool,
    /// Kart içeriklerinin son ölçülen yüksekliği (açılma animasyonu için).
    h_account: f32,
    h_soloist: f32,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

fn a(x: SpotifyAct) -> Act {
    Act::Spotify(x)
}

/// Alandaki kimlik; daha önce yazılmadıysa kayıtlı olan.
fn id_text() -> String {
    with(|s| s.id.get_or_insert_with(carlui_spotify::client_id).clone())
}

/// "0123…cdef" (kimliğin tamamı gösterilmez).
fn short_id(id: &str) -> String {
    let id = id.trim();
    let n = id.chars().count();
    if n <= 10 {
        return id.to_string();
    }
    let head: String = id.chars().take(4).collect();
    let tail: String = id.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
}

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    // Biten bağlanma denemesinin sonucunu al.
    with(|s| {
        if s.connecting {
            if let Some(r) = s.shared.lock().ok().and_then(|mut v| v.take()) {
                s.connecting = false;
                s.last = Some(r);
            }
        }
    });
    f.section_info(p, "Spotify", t!(INFO.0, INFO.1));
    let connecting = with(|s| s.connecting);
    let connected = carlui_spotify::connected() && !connecting;
    let id = short_id(&carlui_spotify::client_id());
    let summary = if connecting {
        t!("Tarayıcıda Spotify onayı bekleniyor…", "Waiting for Spotify approval in the browser…").to_string()
    } else if connected {
        t!(format!("Bağlı · Client ID {id}"), format!("Connected · Client ID {id}"))
    } else {
        t!("Bağlı değil · kurulum adımları için tıkla", "Not connected · click for the setup steps").to_string()
    };
    fold(p, f, t!("Hesap", "Account"), &summary, None, Fold::Account, |p, f| {
        if connected {
            let r = f.row(p, t!("Bu hesaptan çık", "Sign out of this account"), "", 190.0);
            let btn = R::new(r.right() - 16.0 - 170.0, r.y + (r.h - 34.0) / 2.0, 170.0, 34.0);
            p.button(btn, Some('\u{E8D8}'), t!("Bağlantıyı kes", "Disconnect"), a(SpotifyAct::Disconnect), true, true);
        } else {
            guide(app, p, f);
        }
        f.note(
            p,
            t!(
                "Arka planda çalma Spotify Premium ister. Soloist kuruluysa ses Soloist'ten gelir; değilse Spotify masaüstü uygulamasının açık olması gerekir. Premium yoksa ya da bağlantı kurulamazsa şarkı eskisi gibi Spotify penceresi üzerinden çalınır.",
                "Background playback needs Spotify Premium. With Soloist set up the sound comes from Soloist; otherwise the Spotify desktop app must be open. Without Premium, or if the connection fails, the song is played through the Spotify window as before."
            ),
        );
    });
    soloist(app, p, f);
}

const SOLOIST_INFO: (&str, &str) = (
    "Soloist, Spotify'ın penceresiz küçük oynatıcısıdır; 1 GB'ı aşan masaüstü uygulaması yerine arka planda çalar. Arama yine yukarıdaki Web API bağlantısıyla yapılır. İlk \"sp\" Soloist'i başlatır, \"sp kapat\" kapatır. Program Spotify'ın resmî adresinden indirilir; her sürüm yayımlandıktan 90 gün sonra çalışmayı bırakır, o zaman Güncelle'ye bas.",
    "Soloist is Spotify's small windowless player; it plays in the background instead of the desktop app, which takes over 1 GB. Searching still uses the Web API connection above. The first \"sp\" starts Soloist and \"sp close\" stops it. It is downloaded from Spotify's official address; each build stops working 90 days after release, then press Update.",
);

/// "Spotify Soloist" bölümü: oynatıcıyı indirme/güncelleme ve API anahtarı.
fn soloist(app: &App, p: &mut P, f: &mut Flow) {
    use carlui_spotify::soloist as so;
    // Biten indirmenin ve ağ izninin sonucunu al.
    let just_installed = with(|s| {
        if s.fw_busy {
            if let Some(r) = s.fw_shared.lock().ok().and_then(|mut v| v.take()) {
                s.fw_busy = false;
                s.fw_err = r.err();
            }
        }
        if s.downloading {
            if let Some(r) = s.dl_shared.lock().ok().and_then(|mut v| v.take()) {
                s.downloading = false;
                let ok = r.is_ok();
                // Vazgeçmek hata sayılmaz.
                s.dl_err = r.err().filter(|_| !s.dl_cancel.load(Ordering::Relaxed));
                return ok;
            }
        }
        false
    });
    // İlk kurulumdan hemen sonra izin de istenir: kullanıcı ayrıca bir şey
    // aramak zorunda kalmaz (onay penceresini Windows gösterir).
    if just_installed && !so::lan_allowed() {
        allow_lan(app.hwnd.0 as isize);
    }
    f.section_info(p, "Spotify Soloist", t!(SOLOIST_INFO.0, SOLOIST_INFO.1));

    let (downloading, done, total, err) = with(|s| (s.downloading, s.dl_prog.0.load(Ordering::Relaxed), s.dl_prog.1.load(Ordering::Relaxed), s.dl_err.clone()));
    let installed = so::installed();
    let expired = so::expired();
    let mb = |b: u64| b as f64 / 1_048_576.0;

    // Özet kart: kapalıyken yalnızca durum görünür.
    let (summary, scolor) = if downloading {
        (t!(format!("İndiriliyor… {:.1} MB", mb(done)), format!("Downloading… {:.1} MB", mb(done))), None)
    } else if err.is_some() {
        (t!("Son indirme başarısız oldu", "The last download failed").to_string(), Some(ORANGE))
    } else if !installed {
        (t!("İndirilmemiş · kurmak için tıkla", "Not downloaded · click to set up").to_string(), None)
    } else if expired {
        (t!("Sürümün süresi doldu · güncellemek için tıkla", "Build expired · click to update").to_string(), Some(ORANGE))
    } else if !so::has_key() {
        (t!("İndirildi · API anahtarı gerekli", "Downloaded · API key needed").to_string(), None)
    } else if !so::lan_allowed() {
        (t!("Ağ izni gerekli · telefon \"CarlUI\"yi göremez", "Network access needed · your phone can't see \"CarlUI\"").to_string(), Some(ORANGE))
    } else if so::running() {
        (t!("Hazır · Çalışıyor", "Ready · Running").to_string(), None)
    } else {
        (t!("Hazır · ilk \"sp\" ile açılır", "Ready · starts with the first \"sp\"").to_string(), None)
    };
    fold(p, f, t!("Kurulum", "Setup"), &summary, scolor, Fold::Soloist, move |p, f| {
        setup(app, p, f, downloading, done, total, err, installed, expired);
    });
}

/// "Kurulum" kartının içi: oynatıcı, API anahtarı ve eşleştirme notu.
#[allow(clippy::too_many_arguments)]
fn setup(app: &App, p: &mut P, f: &mut Flow, downloading: bool, done: u64, total: u64, err: Option<String>, installed: bool, expired: bool) {
    use carlui_spotify::soloist as so;
    let mb = |b: u64| b as f64 / 1_048_576.0;
    let (sub, color) = if downloading {
        let t = if total > 0 { format!("{:.1} / {:.1} MB", mb(done), mb(total)) } else { format!("{:.1} MB", mb(done)) };
        (t!(format!("İndiriliyor… {t}"), format!("Downloading… {t}")), None)
    } else if let Some(e) = err {
        (e, Some(ORANGE))
    } else if !installed {
        (
            t!(
                "İndirilmemiş · indirip kullanmak Spotify'ın geliştirici koşullarını kabul etmek demektir.",
                "Not downloaded · downloading and using it means accepting Spotify's developer terms."
            )
            .to_string(),
            None,
        )
    } else if expired {
        (t!("Bu sürümün süresi doldu; Güncelle'ye bas.", "This build has expired; press Update.").to_string(), Some(ORANGE))
    } else {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let days = so::installed_at().map(|at| now.saturating_sub(at) / 86_400).unwrap_or(0);
        let when = match days {
            0 => t!("Bugün indirildi".to_string(), "Downloaded today".to_string()),
            d => t!(format!("{d} gün önce indirildi"), format!("Downloaded {d} days ago")),
        };
        let run = if so::running() { t!(" · Çalışıyor", " · Running") } else { "" };
        (format!("{when}{run}"), None)
    };
    let r = f.row_sub(p, t!("Oynatıcı", "Player"), "", &sub, color, 140.0);
    let btn = R::new(r.right() - 16.0 - 124.0, r.y + (r.h - 34.0) / 2.0, 124.0, 34.0);
    if downloading {
        p.button(btn, Some('\u{E711}'), t!("Vazgeç", "Cancel"), a(SpotifyAct::DownloadCancel), true, false);
    } else if installed {
        p.button(btn, Some('\u{E72C}'), t!("Güncelle", "Update"), a(SpotifyAct::Download), true, expired);
    } else {
        p.button(btn, Some('\u{E896}'), t!("İndir", "Download"), a(SpotifyAct::Download), true, false);
    }

    key_row(app, p, f);
    if !so::has_key() {
        let r = f.row_sub(
            p,
            t!("Anahtar al", "Get a key"),
            "",
            t!("Panoda \"Spotify Soloist API Key\" → anahtar oluştur (Premium hesap gerekir).", "On the dashboard: \"Spotify Soloist API Key\" → create a key (needs a Premium account)."),
            None,
            120.0,
        );
        let btn = R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 34.0) / 2.0, 104.0, 34.0);
        p.button(btn, Some('\u{E8A7}'), t!("Aç", "Open"), a(SpotifyAct::Dashboard), true, false);
    }
    if installed {
        lan_row(p, f);
    }
    f.note(
        p,
        t!(
            "İlk kullanımda Soloist'i açık tut (\"sp aç\"), telefonda Spotify'ı aynı Wi-Fi'de aç ve Bağlan › cihazlar listesinden \"CarlUI\"yi bir kez seç; sonra \"sp\" doğrudan Soloist'te çalar. \"sp stop\" duraklatır, \"sp start\" kaldığı yerden sürdürür. Anahtar bu Windows kullanıcısına özel şifrelenip saklanır, ancak Soloist'e komut satırıyla verildiği için aynı kullanıcının çalıştırdığı programlar görebilir.",
            "On first use keep Soloist running (\"sp open\"), open Spotify on your phone on the same Wi-Fi and pick \"CarlUI\" once under Connect › devices; after that \"sp\" plays straight on Soloist. \"sp stop\" pauses, \"sp start\" resumes where it left off. The key is stored encrypted for this Windows user, but since it is passed to Soloist on the command line, programs run by the same user can see it."
        ),
    );
}

/// "Yerel ağ izni" satırı: telefonun Soloist'i bulup eşleşebilmesi için
/// güvenlik duvarı kuralı. Yoksa "İzin ver" yönetici onayı sorar.
fn lan_row(p: &mut P, f: &mut Flow) {
    let (busy, err) = with(|s| (s.fw_busy, s.fw_err.clone()));
    let ok = !busy && carlui_spotify::soloist::lan_allowed();
    let (sub, color) = if busy {
        (t!("Windows yönetici onayı bekleniyor…", "Waiting for Windows admin approval…").to_string(), None)
    } else if ok {
        (t!("Verildi · telefon aynı ağda \"CarlUI\"yi görür", "Granted · your phone sees \"CarlUI\" on the same network").to_string(), None)
    } else if let Some(e) = err {
        (e, Some(ORANGE))
    } else {
        (
            t!(
                "Güvenlik duvarı telefonun Soloist'e bağlanmasını engelliyor. Yalnızca yerel ağ için izin verilir.",
                "The firewall blocks your phone from reaching Soloist. Access is allowed for the local network only."
            )
            .to_string(),
            Some(ORANGE),
        )
    };
    let r = f.row_sub(p, t!("Yerel ağ izni", "Network access"), "", &sub, color, 140.0);
    if ok {
        return;
    }
    let btn = R::new(r.right() - 16.0 - 124.0, r.y + (r.h - 34.0) / 2.0, 124.0, 34.0);
    p.button(btn, Some('\u{E7EF}'), t!("İzin ver", "Allow"), a(SpotifyAct::Firewall), !busy, true);
}

/// Kuralı arka planda ekler; Windows'un onay penceresi bu pencerenin üstünde çıkar.
fn allow_lan(h: isize) {
    let shared = with(|s| {
        if s.fw_busy {
            return None;
        }
        s.fw_busy = true;
        s.fw_err = None;
        Some(s.fw_shared.clone())
    });
    let Some(shared) = shared else { return };
    std::thread::spawn(move || {
        let r = carlui_spotify::soloist::allow_lan(h);
        if let Ok(mut v) = shared.lock() {
            *v = Some(r);
        }
        unsafe {
            let _ = InvalidateRect(HWND(h as _), None, false);
        }
    });
}

/// API anahtarı satırı: kayıtlıysa ipucu ve Sil; değilse maskeli alan ve Kaydet.
fn key_row(app: &App, p: &mut P, f: &mut Flow) {
    use carlui_spotify::soloist as so;
    if let Some(hint) = so::key_hint() {
        let sub = t!(format!("Kayıtlı · {hint}"), format!("Saved · {hint}"));
        let r = f.row_sub(p, t!("API anahtarı", "API key"), "", &sub, None, 120.0);
        let btn = R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 34.0) / 2.0, 104.0, 34.0);
        p.button(btn, Some('\u{E74D}'), t!("Sil", "Delete"), a(SpotifyAct::KeyClear), true, false);
        return;
    }
    let err = with(|s| s.key_err.clone());
    let (sub, color) = match err {
        Some(e) => (e, Some(ORANGE)),
        None => (t!("Panodaki Soloist API anahtarını yapıştır, sonra Kaydet.", "Paste the Soloist API key from the dashboard, then Save.").to_string(), None),
    };
    let r = f.row_sub(p, t!("API anahtarı", "API key"), "", &sub, color, 400.0);
    let btn = R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 34.0) / 2.0, 104.0, 34.0);
    let field = R::new(btn.x - 8.0 - 280.0, btn.y, 280.0, 34.0);
    let editing = app.input.as_ref().filter(|i| i.kind == Form::SoloistKey);
    p.round(field, 6.0, 0x000000, if editing.is_some() { 0.26 } else { 0.18 });
    p.outline(field, 6.0, if editing.is_some() { p.accent } else { 0xFFFFFF }, if editing.is_some() { 0.62 } else { 0.12 });
    let tr = R::new(field.x + 10.0, field.y, field.w - 20.0, field.h);
    let val = editing.map(|i| i.name.clone()).unwrap_or_else(|| with(|s| s.key.clone()));
    let shown = mask(&val);
    if shown.is_empty() {
        p.text("spak_…", tr, 13.0, false, TEXT, 0.3, Align::Left);
    } else {
        if editing.is_some_and(|i| i.all.on()) {
            p.marked(tr, p.fonts.width(&shown, 13.0, false));
        }
        p.text(&shown, tr, 13.0, false, TEXT, 0.95, Align::Left);
    }
    if let Some(i) = editing.filter(|i| !i.all.on()) {
        if (i.since.elapsed().as_millis() / 530) % 2 == 0 {
            let cx = (tr.x + p.fonts.width(&shown, 13.0, false) + 1.0).min(tr.right());
            p.fill(R::new(cx, field.y + 9.0, 1.5, field.h - 18.0), p.accent, 1.0);
        }
    }
    p.hit(field, a(SpotifyAct::KeyEdit));
    p.button(btn, Some('\u{E74E}'), t!("Kaydet", "Save"), a(SpotifyAct::KeySave), so::valid_key(val.trim()), false);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fold {
    Account,
    Soloist,
}

/// Açılır özet kartı: başlık, durum satırı ve sağda ok; kartın tamamına
/// tıklamak aşağı açar ya da kapatır. Ayrıntılar (`body`) kartın altında
/// perde gibi açılır: içerik kırpılır, alttaki bölümler yumuşakça kayar.
/// Geçiş sürerken içerideki düğmeler tıklanmaz.
fn fold(p: &mut P, f: &mut Flow, label: &str, sub: &str, color: Option<u32>, which: Fold, body: impl FnOnce(&mut P, &mut Flow)) {
    let open = with(|s| match which {
        Fold::Account => s.open_account,
        Fold::Soloist => s.open_soloist,
    });
    let t = tween::to(tween::key(("spotify-fold", which as u8)), if open { 1.0 } else { 0.0 }, 14.0);
    let r = f.row_sub(p, label, "", sub, color, 40.0);
    if p.hover(r) {
        p.row(r, 0.4);
    }
    // Ok aşağıdan yukarıya geçerken iki simge birbirine karışır.
    let chev = R::new(r.right() - 16.0 - 24.0, r.y, 24.0, r.h);
    if t < 1.0 {
        p.glyph('\u{E70D}', chev, 12.0, TEXT, 0.7 * (1.0 - t));
    }
    if t > 0.0 {
        p.glyph('\u{E70E}', chev, 12.0, TEXT, 0.7 * t);
    }
    p.hit(r, a(SpotifyAct::Toggle(which)));
    if t <= 0.0 {
        return;
    }
    f.flush(p);
    let y0 = f.y;
    let hits = p.hits.len();
    let moving = t < 1.0;
    if moving {
        // Yükseklik önceki karede ölçülür; ilk karede perde kapalı başlar.
        let h = with(|s| match which {
            Fold::Account => s.h_account,
            Fold::Soloist => s.h_soloist,
        });
        let clip = R::new(f.x - 24.0, y0, f.w + 48.0, h * t);
        unsafe { p.rt.PushAxisAlignedClip(&clip.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
    }
    body(p, f);
    f.flush(p);
    let h = (f.y - y0).max(0.0);
    with(|s| match which {
        Fold::Account => s.h_account = h,
        Fold::Soloist => s.h_soloist = h,
    });
    if moving {
        unsafe { p.rt.PopAxisAlignedClip() };
        p.hits.truncate(hits);
        f.y = y0 + h * t;
    }
}

/// Anahtar ekranda hiç görünmez: baştaki "spak_" dışında her harf nokta olur
/// (alana sığsın diye en çok 28 nokta).
fn mask(k: &str) -> String {
    let k = k.trim();
    let (head, rest) = if k.starts_with("spak_") { k.split_at(5) } else { ("", k) };
    let n = rest.chars().count().min(28);
    format!("{head}{}", "•".repeat(n))
}

/// Bağlı değilken: üç adımlı rehber.
fn guide(app: &App, p: &mut P, f: &mut Flow) {
    let r = f.row_sub(
        p,
        t!("1. Uygulama oluştur", "1. Create an app"),
        "",
        t!("developer.spotify.com/dashboard → Create app (ad ve açıklama serbest).", "developer.spotify.com/dashboard → Create app (any name and description)."),
        None,
        120.0,
    );
    let btn = R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 34.0) / 2.0, 104.0, 34.0);
    p.button(btn, Some('\u{E8A7}'), t!("Aç", "Open"), a(SpotifyAct::Dashboard), true, false);

    let copied = with(|s| s.copied);
    let sub = t!(
        format!("Redirect URI olarak {} ekle ve \"Web API\"yi seç.", carlui_spotify::REDIRECT),
        format!("Add {} as the Redirect URI and select \"Web API\".", carlui_spotify::REDIRECT)
    );
    let r = f.row_sub(p, t!("2. Dönüş adresi", "2. Redirect URI"), "", &sub, None, 140.0);
    let btn = R::new(r.right() - 16.0 - 124.0, r.y + (r.h - 34.0) / 2.0, 124.0, 34.0);
    let label = if copied { t!("Kopyalandı", "Copied") } else { t!("Kopyala", "Copy") };
    p.button(btn, Some(if copied { '\u{E73E}' } else { '\u{E8C8}' }), label, a(SpotifyAct::CopyRedirect), true, false);

    id_row(app, p, f);
}

/// 3. adım: Client ID alanı ve Bağlan / Vazgeç; altında durum ya da hata.
fn id_row(app: &App, p: &mut P, f: &mut Flow) {
    let (connecting, last) = with(|s| (s.connecting, s.last.clone()));
    let (sub, color) = match (&last, connecting) {
        (_, true) => (t!("Tarayıcıda Spotify onayı bekleniyor…", "Waiting for Spotify approval in the browser…").to_string(), None),
        (Some(Err(e)), _) => (e.clone(), Some(ORANGE)),
        _ => (t!("Uygulama sayfasındaki Client ID'yi yapıştır, sonra Bağlan.", "Paste the Client ID from the app page, then Connect.").to_string(), None),
    };
    let r = f.row_sub(p, t!("3. Client ID", "3. Client ID"), "", &sub, color, 400.0);
    let btn = R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 34.0) / 2.0, 104.0, 34.0);
    let field = R::new(btn.x - 8.0 - 280.0, btn.y, 280.0, 34.0);
    let editing = app.input.as_ref().filter(|i| i.kind == Form::SpotifyId);
    p.round(field, 6.0, 0x000000, if editing.is_some() { 0.26 } else { 0.18 });
    p.outline(field, 6.0, if editing.is_some() { p.accent } else { 0xFFFFFF }, if editing.is_some() { 0.62 } else { 0.12 });
    let tr = R::new(field.x + 10.0, field.y, field.w - 20.0, field.h);
    let val = editing.map(|i| i.name.clone()).unwrap_or_else(id_text);
    if val.is_empty() {
        p.text(t!("32 harf ve rakam", "32 letters and digits"), tr, 13.0, false, TEXT, 0.3, Align::Left);
    } else {
        if editing.is_some_and(|i| i.all.on()) {
            p.marked(tr, p.fonts.width(&val, 13.0, false));
        }
        p.text(&val, tr, 13.0, false, TEXT, 0.95, Align::Left);
    }
    if let Some(i) = editing.filter(|i| !i.all.on()) {
        if (i.since.elapsed().as_millis() / 530) % 2 == 0 {
            let cx = (tr.x + p.fonts.width(&val, 13.0, false) + 1.0).min(tr.right());
            p.fill(R::new(cx, field.y + 9.0, 1.5, field.h - 18.0), p.accent, 1.0);
        }
    }
    if !connecting {
        p.hit(field, a(SpotifyAct::Edit));
    }
    if connecting {
        p.button(btn, Some('\u{E711}'), t!("Vazgeç", "Cancel"), a(SpotifyAct::Cancel), true, false);
    } else {
        let ok = carlui_spotify::valid_client_id(val.trim());
        p.button(btn, Some('\u{E71B}'), t!("Bağlan", "Connect"), a(SpotifyAct::Connect), ok, false);
    }
}

/// Eylemler (pencere iş parçacığında).
pub fn act(app: &mut App, x: SpotifyAct) {
    // Alana yazarken başka bir yere tıklamak yazmayı bitirir (metin zaten eşlenmiş).
    if x != SpotifyAct::Edit && app.input.as_ref().is_some_and(|i| i.kind == Form::SpotifyId) {
        app.input = None;
    }
    if x != SpotifyAct::KeyEdit && x != SpotifyAct::KeySave && app.input.as_ref().is_some_and(|i| i.kind == Form::SoloistKey) {
        app.input = None;
    }
    if x != SpotifyAct::CopyRedirect {
        with(|s| s.copied = false);
    }
    match x {
        SpotifyAct::Edit => {
            let mut i = Input::new(Form::SpotifyId);
            i.name = id_text();
            app.input = Some(i);
        }
        SpotifyAct::Connect => connect(app),
        SpotifyAct::Cancel => with(|s| s.cancel.store(true, Ordering::Relaxed)),
        SpotifyAct::Disconnect => {
            carlui_spotify::disconnect();
            with(|s| s.last = None);
        }
        SpotifyAct::Dashboard => open(DASHBOARD),
        SpotifyAct::CopyRedirect => {
            let ok = carlui_ui::textarea::set_clipboard(carlui_spotify::REDIRECT);
            with(|s| s.copied = ok);
        }
        SpotifyAct::KeyEdit => {
            let mut i = Input::new(Form::SoloistKey);
            i.name = with(|s| s.key.clone());
            app.input = Some(i);
        }
        SpotifyAct::KeySave => {
            let key = app.input.take().filter(|i| i.kind == Form::SoloistKey).map(|i| i.name).unwrap_or_else(|| with(|s| s.key.clone()));
            submit_key(&key);
        }
        SpotifyAct::KeyClear => {
            carlui_spotify::soloist::clear_key();
            with(|s| {
                s.key.clear();
                s.key_err = None;
            });
        }
        SpotifyAct::Download => download(app),
        SpotifyAct::DownloadCancel => with(|s| s.dl_cancel.store(true, Ordering::Relaxed)),
        SpotifyAct::Firewall => allow_lan(app.hwnd.0 as isize),
        SpotifyAct::Toggle(which) => {
            // Kapanan kartın içindeki alan da kapanır.
            let kind = match which {
                Fold::Account => Form::SpotifyId,
                Fold::Soloist => Form::SoloistKey,
            };
            if app.input.as_ref().is_some_and(|i| i.kind == kind) {
                app.input = None;
            }
            with(|s| match which {
                Fold::Account => s.open_account ^= true,
                Fold::Soloist => s.open_soloist ^= true,
            });
        }
    }
}

/// Client ID alanında Enter: bağlan.
pub fn submit(app: &mut App) {
    connect(app);
}

/// Anahtarı şifreleyip saklar; olmazsa hatayı satıra yazar ve false döner.
pub fn submit_key(key: &str) -> bool {
    let key = key.trim();
    let err = if !carlui_spotify::soloist::valid_key(key) {
        Some(t!("Anahtar \"spak_\" ile başlamalı; panodan tamamını kopyala.", "The key should start with \"spak_\"; copy all of it from the dashboard."))
    } else if !carlui_spotify::soloist::set_key(key) {
        Some(t!("Anahtar kaydedilemedi.", "Could not save the key."))
    } else {
        None
    };
    with(|s| {
        s.key_err = err.map(str::to_string);
        if err.is_none() {
            // Kaydedilen anahtar bellekte tutulmaz.
            s.key.clear();
        }
    });
    err.is_none()
}

/// Alan her tuşta durumla eşlenir (Esc'te de yazılan metin kalır).
pub fn sync(app: &App) {
    if let Some(i) = app.input.as_ref().filter(|i| i.kind == Form::SpotifyId) {
        let q = i.name.trim().to_string();
        with(|s| {
            s.id = Some(q);
            s.last = None;
        });
    }
    if let Some(i) = app.input.as_ref().filter(|i| i.kind == Form::SoloistKey) {
        let q = i.name.clone();
        with(|s| {
            s.key = q;
            s.key_err = None;
        });
    }
}

/// Soloist'i arka plan iş parçacığında indirip kurar (Spotify'ın resmî
/// adresinden); ilerleme yaklaşık her MB'da pencereyi yeniden çizdirir.
fn download(app: &mut App) {
    let start = with(|s| {
        if s.downloading {
            return None;
        }
        s.downloading = true;
        s.dl_err = None;
        s.dl_cancel = Arc::new(AtomicBool::new(false));
        s.dl_prog = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
        if let Ok(mut v) = s.dl_shared.lock() {
            *v = None;
        }
        Some((s.dl_cancel.clone(), s.dl_prog.clone(), s.dl_shared.clone()))
    });
    let Some((cancel, prog, shared)) = start else { return };
    let h = app.hwnd.0 as isize;
    let redraw = move || unsafe {
        let _ = InvalidateRect(HWND(h as _), None, false);
    };
    std::thread::spawn(move || {
        let progress = |done: u64, total: u64| {
            let before = prog.0.swap(done, Ordering::Relaxed);
            prog.1.store(total, Ordering::Relaxed);
            if done / 1_048_576 != before / 1_048_576 {
                redraw();
            }
        };
        let r = carlui_spotify::soloist::download(&progress, &cancel);
        if let Ok(mut v) = shared.lock() {
            *v = Some(r);
        }
        redraw();
    });
}

fn open(url: &str) {
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Bağlanmayı arka plan iş parçacığında başlatır: tarayıcıda Spotify onay
/// sayfası açılır, dönüş tek seferlik yerel dinleyiciyle alınır.
fn connect(app: &mut App) {
    let start = with(|s| {
        let id = s.id.get_or_insert_with(carlui_spotify::client_id).trim().to_string();
        if s.connecting || !carlui_spotify::valid_client_id(&id) {
            if !s.connecting {
                s.last = Some(Err(t!("Client ID 32 harf ve rakamdan oluşmalı.", "The Client ID should be 32 letters and digits.").into()));
            }
            return None;
        }
        s.connecting = true;
        s.last = None;
        s.cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut v) = s.shared.lock() {
            *v = None;
        }
        Some((id, s.cancel.clone(), s.shared.clone()))
    });
    let Some((id, cancel, shared)) = start else { return };
    let h = app.hwnd.0 as isize;
    std::thread::spawn(move || {
        let r = carlui_spotify::connect(&id, open, &cancel).map_err(|e| e.text());
        if let Ok(mut v) = shared.lock() {
            *v = Some(r);
        }
        unsafe {
            let _ = InvalidateRect(HWND(h as _), None, false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kimlik_kisaltilir() {
        assert_eq!(short_id("0123456789abcdef0123456789abcdef"), "0123…cdef");
        assert_eq!(short_id(" abc "), "abc");
        assert_eq!(short_id(""), "");
    }

    #[test]
    fn anahtar_gizlenir() {
        assert_eq!(mask(" spak_abc "), "spak_•••");
        assert_eq!(mask("xyz"), "•••");
        assert_eq!(mask(""), "");
        assert!(!mask("spak_gizli123").contains("gizli"));
    }
}
