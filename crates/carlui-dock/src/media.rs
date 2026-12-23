//! Önizleme kartındaki önceki / oynat / sonraki düğmeleri.
//!
//! Windows görev çubuğunun küçük resim düğmeleri uygulamanın `ITaskbarList3`
//! ile görev çubuğuna verdiği düğmelerdir, başka süreç okuyamaz. Bu yüzden
//! aynı denetim sistemin medya oturumlarından (SMTC) alınır.
//!
//! Oturum sorguları arka planda çalışır: önizleme son görülen listeyle hemen
//! açılır, liste değişirse `WM_APP_MEDIA` gelir.

use crate::apps::AppId;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use windows::{
    Media::MediaPlaybackAutoRepeatMode as RepeatMode,
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{
        Foundation::*,
        System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
        UI::WindowsAndMessaging::*,
    },
};

pub const WM_APP_MEDIA: u32 = WM_APP + 12;

/// Komuttan sonra uygulamanın durumunu güncellemesi için tanınan süre.
const SETTLE_MS: u64 = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub app: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    /// Çalan / duraklatılan parçanın ya da videonun adı (boş olabilir).
    pub title: String,
    /// Karıştır / döngü: uygulama destekliyorsa.
    pub extras: Option<Extras>,
}

/// Karıştır ve döngü durumu. Spotify'da adadan gelir (akıllı karıştırma, yani
/// mix, ve doğru durum yalnızca orada bilinir); öbür uygulamalarda SMTC'den.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Extras {
    pub shuffle: bool,
    /// Spotify'ın akıllı karıştırması (mix).
    pub smart: bool,
    /// 0 kapalı, 1 liste, 2 tek şarkı.
    pub repeat: u8,
    pub can_shuffle: bool,
    pub can_repeat: bool,
    /// Adadan geldi: komut adaya gider, karıştır üç adımlıdır (kapalı → açık → mix).
    pub island: bool,
    /// Spotify: şarkı Beğenilen Şarkılar'da mı (adadan). `None`: beğen
    /// (kalp) düğmesi gösterilmez.
    pub liked: Option<bool>,
}

impl Extras {
    /// Tıklayınca beklenen yeni durum; ada da aynı sırayla ilerler. Düğme
    /// komutun sonucunu beklemeden bunu gösterir.
    pub fn next(mut self, shuffle: bool) -> Self {
        if !shuffle {
            self.repeat = (self.repeat + 1) % 3;
        } else if !self.island {
            self.shuffle = !self.shuffle;
        } else {
            (self.shuffle, self.smart) = match (self.shuffle, self.smart) {
                (false, _) => (true, false),
                (true, false) => (true, true),
                (true, true) => (false, false),
            };
        }
        self
    }
}

/// Adanın son bildirdiği Spotify durumu (uygulama kimliği, durum).
static ISLAND: Mutex<Option<(String, Extras)>> = Mutex::new(None);

fn is_spotify(app: &str) -> bool {
    let a = app.to_ascii_lowercase();
    a == "spotify.exe" || a.starts_with("spotifyab.spotifymusic") || a == "soloist.exe"
}

/// Adadan gelen `media-extras` olayı. Durum değiştiyse `true`.
pub fn set_island(data: &serde_json::Value) -> bool {
    let b = |k: &str| data.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let new = data.get("app").and_then(|v| v.as_str()).filter(|a| is_spotify(a)).map(|app| {
        let x = Extras {
            shuffle: b("shuffle"),
            smart: b("smart"),
            repeat: data.get("repeat").and_then(|v| v.as_u64()).unwrap_or(0).min(2) as u8,
            can_shuffle: b("can_shuffle"),
            can_repeat: b("can_repeat"),
            island: true,
            liked: data.get("liked").and_then(|v| v.as_bool()),
        };
        (app.to_string(), x)
    });
    let Ok(mut cur) = ISLAND.lock() else { return false };
    let changed = *cur != new;
    *cur = new;
    changed
}

/// Spotify oturumuna adanın bildirdiği durumu işler.
fn with_island(mut s: Session) -> Session {
    if is_spotify(&s.app) {
        if let Some((_, x)) = ISLAND.lock().ok().and_then(|g| g.clone()) {
            s.extras = Some(x);
        }
    }
    s
}

/// Düğmeler hangi pencerenin kartında dursun? Medyanın adı pencere başlığında
/// geçiyorsa o pencere (tarayıcıda video sekmesi, Spotify'da şarkı); uygulamanın
/// tek penceresi varsa o. Birden çok pencereden hangisinin çaldığı belli
/// değilse hiçbiri: düğmeler medyası olmayan pencerelerde görünmesin.
pub fn pick(titles: &[&str], m: &Session) -> Option<usize> {
    let name = m.title.trim().to_lowercase();
    if !name.is_empty() {
        if let Some(i) = titles.iter().position(|t| t.to_lowercase().contains(&name)) {
            return Some(i);
        }
    }
    (titles.len() == 1).then_some(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    /// Spotify beğen (kalp): yalnızca adaya gider (Web API orada).
    Like,
    /// Discord'un düğmeleri: medya oturumuna gitmez (bkz. `discord`).
    Call(crate::discord::Cmd),
}

static SESSIONS: Mutex<Vec<Session>> = Mutex::new(Vec::new());
static SCANNING: AtomicBool = AtomicBool::new(false);

/// Oturum kimliği bu uygulamanın mı? Masaüstü uygulamaları kimlik olarak çoğu
/// zaman exe adını verir ("Spotify.exe"), paketli olanlar AUMID'i.
pub fn belongs(id: &AppId, session: &str) -> bool {
    let s = session.to_lowercase();
    if s.is_empty() {
        return false;
    }
    if s == id.aumid {
        return true;
    }
    if id.stem.is_empty() {
        return false;
    }
    s.strip_suffix(".exe").unwrap_or(&s) == id.stem || (s.contains('!') && s.contains(&id.stem))
}

/// Uygulamanın son görülen oturumu; beklemez.
pub fn find(id: &AppId) -> Option<Session> {
    SESSIONS.lock().ok()?.iter().find(|s| belongs(id, &s.app)).cloned().map(with_island)
}

/// Listede çalan bir oturum var mı (duraklatılmışlar sayılmaz).
pub fn any_playing(list: &[Session]) -> bool {
    list.iter().any(|s| s.playing)
}

/// Son taramada bir şey çalıyor muydu; beklemez (canlı dock'taki hayvan için).
pub fn playing() -> bool {
    SESSIONS.lock().map(|l| any_playing(&l)).unwrap_or(false)
}

fn scan() -> Vec<Session> {
    let Ok(mgr) = Manager::RequestAsync().and_then(|op| op.get()) else { return Vec::new() };
    let Ok(list) = mgr.GetSessions() else { return Vec::new() };
    list.into_iter()
        .filter_map(|s| {
            let info = s.GetPlaybackInfo().ok()?;
            let status = info.PlaybackStatus().ok()?;
            if status != Status::Playing && status != Status::Paused {
                return None;
            }
            let props = s.TryGetMediaPropertiesAsync().and_then(|op| op.get()).ok();
            let title = props.as_ref().and_then(|p| p.Title().ok()).map(|t| t.to_string()).unwrap_or_default();
            // Duraklatılmış ama adı olmayan oturum: açık bir video/şarkı yok,
            // uygulama yalnızca eski oturumunu bırakmamış.
            if status == Status::Paused && title.trim().is_empty() {
                return None;
            }
            let c = info.Controls().ok()?;
            let (can_shuffle, can_repeat) = (c.IsShuffleEnabled().unwrap_or(false), c.IsRepeatEnabled().unwrap_or(false));
            let extras = (can_shuffle || can_repeat).then(|| Extras {
                shuffle: info.IsShuffleActive().and_then(|r| r.Value()).unwrap_or(false),
                smart: false,
                repeat: match info.AutoRepeatMode().and_then(|r| r.Value()) {
                    Ok(RepeatMode::List) => 1,
                    Ok(RepeatMode::Track) => 2,
                    _ => 0,
                },
                can_shuffle,
                can_repeat,
                island: false,
                liked: None,
            });
            Some(Session {
                app: s.SourceAppUserModelId().ok()?.to_string(),
                playing: status == Status::Playing,
                can_prev: c.IsPreviousEnabled().unwrap_or(false),
                can_next: c.IsNextEnabled().unwrap_or(false),
                title,
                extras,
            })
        })
        .collect()
}

fn store(list: Vec<Session>, notify: isize, always: bool) {
    let Ok(mut cur) = SESSIONS.lock() else { return };
    let changed = *cur != list;
    *cur = list;
    drop(cur);
    if changed || always {
        unsafe {
            let _ = PostMessageW(HWND(notify as _), WM_APP_MEDIA, WPARAM(0), LPARAM(0));
        }
    }
}

/// Oturum listesini arka planda yeniler. Sürmekte olan bir tarama varsa onu bekler.
pub fn refresh(notify: HWND) {
    if SCANNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let notify = notify.0 as isize;
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        store(scan(), notify, false);
        SCANNING.store(false, Ordering::SeqCst);
    });
}

/// Komutu yalnızca o uygulamanın oturumuna gönderir, sonra gerçek durumu bildirir:
/// düğme simgesi tıklayınca hemen değiştiği için komut tutmadıysa geri dönsün.
pub fn send(app: String, cmd: Cmd, notify: HWND) {
    // Beğenmenin SMTC karşılığı yok: ada yapar.
    if matches!(cmd, Cmd::Like | Cmd::Call(_)) {
        return;
    }
    let notify = notify.0 as isize;
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let Ok(mgr) = Manager::RequestAsync().and_then(|op| op.get()) else { return };
        let session = mgr
            .GetSessions()
            .ok()
            .and_then(|v| v.into_iter().find(|s| s.SourceAppUserModelId().map(|i| i == app).unwrap_or(false)));
        if let Some(s) = session {
            let info = s.GetPlaybackInfo();
            let r = match cmd {
                Cmd::PlayPause => s.TryTogglePlayPauseAsync().and_then(|op| op.get()),
                Cmd::Next => s.TrySkipNextAsync().and_then(|op| op.get()),
                Cmd::Prev => s.TrySkipPreviousAsync().and_then(|op| op.get()),
                Cmd::Shuffle => {
                    let on = info.and_then(|i| i.IsShuffleActive()).and_then(|r| r.Value()).unwrap_or(false);
                    s.TryChangeShuffleActiveAsync(!on).and_then(|op| op.get())
                }
                Cmd::Repeat => {
                    let next = match info.and_then(|i| i.AutoRepeatMode()).and_then(|r| r.Value()) {
                        Ok(RepeatMode::None) => RepeatMode::List,
                        Ok(RepeatMode::List) => RepeatMode::Track,
                        _ => RepeatMode::None,
                    };
                    s.TryChangeAutoRepeatModeAsync(next).and_then(|op| op.get())
                }
                Cmd::Like | Cmd::Call(_) => Ok(false),
            };
            match r {
                Ok(true) => {}
                Ok(false) => carlui_core::warn!("medya komutu reddedildi: {cmd:?} ({app})"),
                Err(e) => carlui_core::warn!("medya komutu başarısız: {cmd:?}: {e}"),
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(SETTLE_MS));
        store(scan(), notify, true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(aumid: &str, exe: &str) -> AppId {
        AppId::of_window(aumid, exe)
    }

    #[test]
    fn eslesme() {
        let spotify = app("", r"C:\Users\x\AppData\Roaming\Spotify\Spotify.exe");
        assert!(belongs(&spotify, "Spotify.exe"));
        assert!(belongs(&spotify, "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!belongs(&spotify, "chrome.exe"));
        assert!(!belongs(&spotify, ""));

        let chrome = app("", r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        assert!(belongs(&chrome, "Chrome"));

        let firefox = app("308046B0AF4A39CB", r"C:\Program Files\Mozilla Firefox\firefox.exe");
        assert!(belongs(&firefox, "308046B0AF4A39CB"));

        // Oturum kimliği boş uygulamayla eşleşmez, ad parçası yetmez.
        assert!(!belongs(&app("", ""), "Spotify.exe"));
        assert!(!belongs(&app("", r"C:\x\spot.exe"), "Spotify.exe"));
    }

    #[test]
    fn dugmeler_dogru_kartta() {
        let m = |title: &str| Session { app: "Chrome".into(), playing: true, can_prev: false, can_next: false, title: title.into(), extras: None };
        let wins = ["Gmail - Google Chrome", "Lo-fi Beats - YouTube - Google Chrome", "Yeni Sekme - Google Chrome"];
        assert_eq!(pick(&wins, &m("Lo-fi Beats")), Some(1));
        assert_eq!(pick(&wins, &m("lo-fi beats")), Some(1), "büyük/küçük harf fark etmez");
        // Hangi pencerede çaldığı belli değil: hiçbir kartta düğme yok.
        assert_eq!(pick(&wins, &m("Başka Şarkı")), None);
        assert_eq!(pick(&wins, &m("")), None);
        // Tek pencere (Spotify duraklatınca başlığı "Spotify" olur): o pencere.
        assert_eq!(pick(&["Spotify Premium"], &m("Song")), Some(0));
        assert_eq!(pick(&[], &m("Song")), None);
    }

    #[test]
    fn karistir_ve_dongu_sirasi() {
        let x = Extras { can_shuffle: true, can_repeat: true, ..Default::default() };
        // SMTC: karıştır aç/kapa; döngü kapalı → liste → şarkı → kapalı.
        assert!(x.next(true).shuffle && !x.next(true).next(true).shuffle);
        assert_eq!([x.next(false).repeat, x.next(false).next(false).repeat, x.next(false).next(false).next(false).repeat], [1, 2, 0]);
        // Spotify (ada): kapalı → karıştır → mix → kapalı.
        let i = Extras { island: true, ..x };
        let (a, b, c) = (i.next(true), i.next(true).next(true), i.next(true).next(true).next(true));
        assert!(a.shuffle && !a.smart && b.shuffle && b.smart && !c.shuffle && !c.smart);
        // Yalnızca Spotify oturumları adanın durumunu alır.
        assert!(is_spotify("Spotify.exe") && is_spotify("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify") && !is_spotify("chrome.exe"));
    }

    #[test]
    fn begeni_adadan_gelir() {
        let liked = |v: serde_json::Value| {
            set_island(&v);
            ISLAND.lock().unwrap().as_ref().and_then(|(_, x)| x.liked)
        };
        assert_eq!(liked(serde_json::json!({"app": "Spotify.exe", "liked": true})), Some(true));
        assert_eq!(liked(serde_json::json!({"app": "Spotify.exe", "liked": false})), Some(false));
        // Bilinmiyor (bölüm, izin yok): kalp gösterilmez.
        assert_eq!(liked(serde_json::json!({"app": "Spotify.exe", "liked": null})), None);
        assert_eq!(liked(serde_json::json!({"app": "chrome.exe", "liked": true})), None);
    }

    #[test]
    fn calan_var_mi() {
        let s = |playing: bool| Session { app: "x".into(), playing, can_prev: false, can_next: false, title: "t".into(), extras: None };
        assert!(!any_playing(&[]));
        assert!(!any_playing(&[s(false)]), "duraklatılmış müzik dans ettirmez");
        assert!(any_playing(&[s(false), s(true)]));
    }
}

