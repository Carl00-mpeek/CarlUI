//! Bu modül "şu an ne çalıyor ve onu nasıl kontrol ederiz?" sorununu
//! Windows'un medya oturumları API'siyle (GlobalSystemMediaTransportControls)
//! çözüyor. Spotify, tarayıcılar (YouTube), Medya Oynatıcı gibi uygulamalar
//! çaldıklarını buraya bildirir; klavyedeki medya tuşlarının kullandığı yol budur.
//! Komutlar (oynat/duraklat, ileri, geri, sar) doğrudan o uygulamaya gider:
//! YouTube'da açılan şarkı YouTube'dan, Spotify'da açılan Spotify'dan sarılır.
//!
//! Arka plandaki bir iş parçacığı oturum olaylarına abone olur; yalnızca
//! anlamlı bir değişiklik olduğunda (şarkı, durum, sarma) arayüze haber verir.
//! Çalma ilerlemesi arayüzde compositor animasyonuyla akar, saniye saniye
//! güncelleme gerekmez.

use carlui_core::{info, warn};
pub use carlui_spotify::Repeat;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Foundation::TypedEventHandler,
    Media::MediaPlaybackAutoRepeatMode,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{DataReader, IRandomAccessStreamReference},
    Win32::{
        Foundation::*,
        System::{SystemInformation::GetSystemTimeAsFileTime, WinRT::*},
        UI::WindowsAndMessaging::PostMessageW,
    },
};

#[derive(Clone, Debug, Default)]
pub struct Snap {
    /// Kaynak uygulamanın kimliği (ör. "Spotify.exe", "Chrome", Store AUMID).
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Anlık görüntü alındığındaki konum ve toplam süre (sn). Süre 0 ise bilinmiyor.
    pub pos: f64,
    pub end: f64,
    pub at: Option<Instant>,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_seek: bool,
    /// Kapak görseli (PNG/JPEG baytları).
    pub art: Option<Arc<Vec<u8>>>,
    art_key: String,
    /// Karıştır/döngü: yalnızca Spotify (masaüstü ya da Soloist) için.
    pub extras: Option<Extras>,
    /// Spotify'da çalan şarkının adresi ("spotify:track:…"; Web API'den,
    /// bilinmiyorsa boş). Beğen (+) düğmesi bunu kullanır.
    pub uri: String,
}

/// Spotify'ın karıştırma ve döngü durumu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    pub shuffle: bool,
    /// Spotify'ın akıllı karıştırması (yalnızca gösterilir; Web API açtırmaz).
    pub smart: bool,
    pub repeat: Repeat,
    pub can_shuffle: bool,
    pub can_repeat: bool,
    /// Spotify'ın kendi ses düzeyi (0–100, Web API'den); bilinmiyorsa `None`
    /// ve çubuk Windows'taki uygulama sesine döner.
    pub volume: Option<u8>,
    /// Şarkı Beğenilen Şarkılar'da mı (Web API'den). `None`: bilinmiyor ya
    /// da beğenilemez (bölüm, yerel dosya, hesap bağlı değil, izin yok);
    /// o zaman beğen (+) düğmesi gösterilmez.
    pub liked: Option<bool>,
}

impl Extras {
    fn of(n: &carlui_spotify::NowPlaying) -> Self {
        // Spotify'daki her ses değişikliği kaydedilsin (telefondan, uygulamadan).
        if let Some(p) = n.volume {
            crate::volstore::save(SOLOIST_APP, p as f32 / 100.0);
        }
        Extras {
            shuffle: n.shuffle || n.smart_shuffle,
            smart: n.smart_shuffle,
            repeat: n.repeat,
            can_shuffle: n.can_shuffle,
            can_repeat: n.can_repeat,
            volume: n.volume,
            liked: liked_of(&n.uri),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Son okunan beğeni durumu: (şarkı adresi, beğenildi mi, ne zaman).
/// Şarkı başına bir kez, sonra en çok `LIKED_FOR`'da bir sorulur (Spotify'da
/// elle beğenilirse de görünsün diye).
static LIKED: Mutex<Option<(String, bool, Instant)>> = Mutex::new(None);
const LIKED_FOR: Duration = Duration::from_secs(30);
/// Bağlantı kitaplık iznini içermiyorsa (eski bağlantı) ne zaman anlaşıldı;
/// o zamandan `SCOPE_RETRY` geçene kadar sorulmaz, düğme gizli kalır.
static NO_SCOPE: Mutex<Option<Instant>> = Mutex::new(None);
const SCOPE_RETRY: Duration = Duration::from_secs(120);

/// Şarkının beğeni durumu (gerekirse Web API'den; engelleyici). Beğenilemez
/// ya da bilinemezse `None`.
fn liked_of(uri: &str) -> Option<bool> {
    if !carlui_spotify::likeable(uri) || lock(&NO_SCOPE).is_some_and(|at| at.elapsed() < SCOPE_RETRY) {
        return None;
    }
    let cached = lock(&LIKED).as_ref().filter(|(u, ..)| u == uri).map(|(_, l, at)| (*l, *at));
    if let Some((l, at)) = cached {
        if at.elapsed() < LIKED_FOR {
            return Some(l);
        }
    }
    match carlui_spotify::liked(uri) {
        Ok(l) => {
            *lock(&LIKED) = Some((uri.to_string(), l, Instant::now()));
            *lock(&NO_SCOPE) = None;
            Some(l)
        }
        Err(carlui_spotify::Error::Scope) => {
            warn!("Spotify beğeni durumu okunamadı: bağlantıda kitaplık izni yok; Ayarlar'dan yeniden bağlanmalı");
            *lock(&NO_SCOPE) = Some(Instant::now());
            None
        }
        Err(e) => {
            warn!("Spotify beğeni durumu okunamadı: {}", e.text());
            // Hata sürekli yinelenmesin: eski değeri bir süre daha kullan.
            let l = cached.map(|(l, _)| l)?;
            *lock(&LIKED) = Some((uri.to_string(), l, Instant::now()));
            Some(l)
        }
    }
}

/// Beğen (+) düğmesi: kart tıklama anında yeni durumu gösterir (iyimser),
/// istek arkada gider. Kartta düğme yoksa `false`.
pub fn toggle_like(m: &mut Snap) -> bool {
    let Some(x) = m.extras.as_mut() else { return false };
    let Some(on) = x.liked else { return false };
    if !carlui_spotify::likeable(&m.uri) {
        return false;
    }
    let want = !on;
    x.liked = Some(want);
    hold(*x);
    let uri = m.uri.clone();
    std::thread::spawn(move || {
        match carlui_spotify::set_liked(&uri, want) {
            Ok(()) => *lock(&LIKED) = Some((uri, want, Instant::now())),
            Err(e) => {
                warn!("Spotify beğenisi değiştirilemedi: {}", e.text());
                if e == carlui_spotify::Error::Scope {
                    *lock(&NO_SCOPE) = Some(Instant::now());
                }
                // Gerçek durum yeniden okunsun; iyimser gösterim süresi dolunca geri döner.
                *lock(&LIKED) = None;
            }
        }
        settle();
    });
    true
}

/// Spotify'ın ses düzeyini (0–100) ayarlar; bitince kart yeniden okunur.
pub fn set_spotify_volume(pct: u8) {
    std::thread::spawn(move || {
        if let Err(e) = carlui_spotify::set_volume(pct) {
            warn!("Spotify sesi ayarlanamadı: {}", e.text());
        }
        settle();
    });
}

/// Basılan karıştır/döngü/ses durumu: Spotify yansıtana kadar (en çok
/// `HOLD`) kartta bu gösterilir. Yoksa arada gelen eski durum (ör. konum
/// güncellemesiyle) düğmeyi bir an geri atar.
static PENDING: Mutex<Option<(Extras, Instant)>> = Mutex::new(None);
const HOLD: Duration = Duration::from_millis(3500);

/// Masaüstü Spotify'ın karıştır düğmesi en son ne zaman bulunamadı. Bulunamazsa
/// Web API kullanılır; o akıllı karıştırmayı açamaz, bu yüzden bir süre
/// düğme yalnızca aç/kapa olur (kart, olmayan bir "akıllı" durumu göstermesin).
static NO_BUTTON: Mutex<Option<Instant>> = Mutex::new(None);
const NO_BUTTON_FOR: Duration = Duration::from_secs(60);

fn shuffle_button_missing() -> bool {
    NO_BUTTON.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < NO_BUTTON_FOR)
}

/// Kartta gösterilen iyimser durumu tutar.
pub fn hold(x: Extras) {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((x, Instant::now()));
}

/// Oynat/durdur'a basılınca gösterilen iyimser durum (çalıyor mu?).
static PLAY_PENDING: Mutex<Option<(bool, Instant)>> = Mutex::new(None);
const PLAY_HOLD: Duration = Duration::from_millis(2500);

/// Oynat/durdur'a basıldı: düğme hemen yeni durumu gösterir; kaynaktan gelen
/// eski olaylar onu geri çevirmez.
pub fn hold_playing(playing: bool) {
    *PLAY_PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((playing, Instant::now()));
}

/// Bekleyen iyimser durum varsa onu gösterir; Spotify aynısını bildirince ya
/// da süre dolunca bırakır (o zaman gerçek durum görünür).
fn apply_pending(s: &mut Snap) {
    {
        let mut g = PLAY_PENDING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((want, at)) = *g {
            if s.playing != want && at.elapsed() < PLAY_HOLD {
                s.pos = s.position();
                s.at = Some(Instant::now());
                s.playing = want;
            } else {
                *g = None;
            }
        }
    }
    let mut g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let Some((want, at)) = *g else { return };
    match s.extras {
        Some(cur) if cur != want && at.elapsed() < HOLD => s.extras = Some(want),
        _ => *g = None,
    }
}

/// Komuttan sonra durumu birkaç kez yeniden okutur: Spotify Web API'ye
/// değişikliği bazen yarım saniyede, bazen birkaç saniyede yansıtır.
fn settle() {
    for ms in [600, 900, 1500, 2500] {
        std::thread::sleep(Duration::from_millis(ms));
        EXTRAS_STALE.store(true, Ordering::SeqCst);
        DIRTY.store(true, Ordering::SeqCst);
        wake();
    }
}

/// Masaüstü Spotify'ın kimliği ("Spotify.exe" ya da Store AUMID'i).
pub fn is_spotify(app: &str) -> bool {
    app.eq_ignore_ascii_case("Spotify.exe") || app.to_ascii_lowercase().starts_with("spotifyab.spotifymusic")
}

/// Windows için Apple Music ("AppleInc.AppleMusicWin_…!App" ya da exe adı).
pub fn is_apple_music(app: &str) -> bool {
    app.to_ascii_lowercase().contains("applemusic")
}

/// Apple Music sanatçı alanına "Sanatçı — Albüm" yazar; yalnızca sanatçı.
fn apple_artist(s: &str) -> &str {
    s.split_once(" \u{2014} ").map_or(s, |(a, _)| a).trim()
}

/// Masaüstü Spotify için Web API'den okunan son durum (başlıkla birlikte).
/// API'ye her bakışta değil, en çok `EXTRAS_FOR`'da bir (ya da komuttan
/// sonra, şarkı değişince) gidilir.
static EXTRAS: Mutex<Option<(String, Extras, Instant, String)>> = Mutex::new(None);
static EXTRAS_STALE: AtomicBool = AtomicBool::new(false);
/// Komuttan sonra durum değişmese de kart yeniden çizilsin (iyimser
/// gösterim geri alınsın diye).
static DIRTY: AtomicBool = AtomicBool::new(false);
const EXTRAS_FOR: Duration = Duration::from_secs(5);

/// Masaüstü Spotify oturumunun karıştır/döngü durumu: hesap bağlıysa Web
/// API'den, değilse Windows medya oturumunun bildirdiğinden. Yanında çalan
/// şarkının adresi (yalnızca Web API'den; yoksa boş).
fn spotify_extras(title: &str, info: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackInfo) -> Option<(Extras, String)> {
    if carlui_spotify::connected() {
        let mut g = EXTRAS.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = g.as_ref().is_some_and(|(t, _, at, _)| t == title && at.elapsed() < EXTRAS_FOR) && !EXTRAS_STALE.swap(false, Ordering::SeqCst);
        if !fresh {
            match carlui_spotify::now_playing() {
                Ok(Some(n)) => *g = Some((title.to_string(), Extras::of(&n), Instant::now(), n.uri)),
                Ok(None) => {}
                Err(e) => {
                    warn!("Spotify karıştır/döngü durumu okunamadı: {}", e.text());
                    // Hata sürekli yinelenmesin: eski değeri bir süre daha kullan.
                    if let Some(x) = g.as_mut() {
                        x.2 = Instant::now();
                    }
                }
            }
        }
        if let Some((_, x, _, uri)) = g.as_ref() {
            return Some((*x, uri.clone()));
        }
    }
    smtc_extras(info).map(|x| (x, String::new()))
}

/// Karıştır/döngü durumu, uygulamanın Windows medya oturumuna bildirdiğinden
/// (Apple Music vb.). Uygulama ikisini de desteklemiyorsa `None`: düğme çıkmaz.
fn smtc_extras(info: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackInfo) -> Option<Extras> {
    let c = info.Controls().ok()?;
    let (can_shuffle, can_repeat) = (c.IsShuffleEnabled().unwrap_or(false), c.IsRepeatEnabled().unwrap_or(false));
    if !can_shuffle && !can_repeat {
        return None;
    }
    let shuffle = info.IsShuffleActive().and_then(|r| r.Value()).unwrap_or(false);
    let repeat = match info.AutoRepeatMode().and_then(|r| r.Value()) {
        Ok(MediaPlaybackAutoRepeatMode::Track) => Repeat::Track,
        Ok(MediaPlaybackAutoRepeatMode::List) => Repeat::Context,
        _ => Repeat::Off,
    };
    Some(Extras { shuffle, smart: false, repeat, can_shuffle, can_repeat, volume: None, liked: None })
}

impl Snap {
    /// Şu anki tahmini konum (sn).
    pub fn position(&self) -> f64 {
        let mut p = self.pos;
        if self.playing {
            if let Some(at) = self.at {
                p += at.elapsed().as_secs_f64();
            }
        }
        if self.end > 0.0 { p.clamp(0.0, self.end) } else { p.max(0.0) }
    }

    /// Arayüzün yeniden çizilmesini gerektiren bir fark var mı?
    fn differs(&self, o: &Snap) -> bool {
        self.differs_besides_extras(o) || self.extras != o.extras
    }

    /// Karıştır/döngü dışında (şarkı, durum, konum, kapak…) bir fark var mı?
    /// Yalnızca karıştır/döngü değiştiyse panel yeniden kurulmaz, iki düğme
    /// yerinde çizilir.
    pub fn differs_besides_extras(&self, o: &Snap) -> bool {
        self.app != o.app
            || self.title != o.title
            || self.artist != o.artist
            || self.playing != o.playing
            || (self.end - o.end).abs() > 0.5
            || self.art_key != o.art_key
            || self.art.is_some() != o.art.is_some()
            || self.can_next != o.can_next
            || self.can_prev != o.can_prev
            || (self.position() - o.position()).abs() > 2.0
    }
}

fn filetime_now() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

/// WinRT işlemini en fazla `ms` bekler. `.get()` süresiz bekler: cevap vermeyen
/// bir kaynak (ör. başka uygulamanın logosu) iş parçacığını kalıcı kilitlerdi.
pub fn await_op<T: RuntimeType + 'static>(op: Result<windows::Foundation::IAsyncOperation<T>>, ms: u64, what: &str) -> Option<T> {
    let op = match op {
        Ok(op) => op,
        Err(e) => {
            warn!("{what} başlatılamadı: {e}");
            return None;
        }
    };
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        match op.Status() {
            Ok(windows::Foundation::AsyncStatus::Started) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            Ok(windows::Foundation::AsyncStatus::Completed) => return op.GetResults().ok(),
            Ok(windows::Foundation::AsyncStatus::Started) => {
                warn!("{what} {ms} ms içinde bitmedi, vazgeçildi");
                let _ = op.Cancel();
                return None;
            }
            _ => {
                warn!("{what} başarısız");
                return None;
            }
        }
    }
}

pub fn read_stream(r: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = await_op(r.OpenReadAsync(), 2000, "görsel okuma")?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let n: u32 = await_op(reader.LoadAsync(size).and_then(|op| op.cast()), 2000, "görsel yükleme")?;
    let mut buf = vec![0u8; n as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

fn status(s: &Session) -> Status {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).unwrap_or(Status::Closed)
}

/// Kartta gösterilebilecek bir kaynak: Windows oturumu ya da Soloist.
struct Cand {
    /// Aynı uygulamanın birden çok oturumu olabilir (iki tarayıcı sekmesi): sırayla ayrılır.
    key: String,
    playing: bool,
    session: Option<Session>,
}

/// Elle seçilen kaynak. Seçimden sonra başka bir kaynak yeniden çalmaya
/// başlarsa seçim bırakılır ve kendiliğinden seçime dönülür.
struct Pin {
    key: String,
    /// Bir önceki bakışta çalan diğer kaynaklar.
    playing: Vec<String>,
}

static PIN: Mutex<Option<Pin>> = Mutex::new(None);
static CYCLE: AtomicI32 = AtomicI32::new(0);
/// Etkin kaynak sayısı (üst 16 bit) ve gösterilenin sırası (alt 16 bit).
static SOURCES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// (kaynak sayısı, gösterilenin sırası): kartın altındaki noktalar için.
pub fn sources() -> (usize, usize) {
    let v = SOURCES.load(Ordering::Relaxed);
    ((v >> 16) as usize, (v & 0xFFFF) as usize)
}

/// Karttaki kaynağı bir sonrakine (1) ya da öncekine (-1) geçirir.
pub fn cycle(dir: i32) {
    CYCLE.fetch_add(dir.signum(), Ordering::SeqCst);
    wake();
}

/// Elle seçimi uygular ve gösterilecek kaynağın anahtarını verir (None: kendiliğinden).
fn pinned(cands: &[Cand], shown: Option<&str>) -> Option<String> {
    let mut pin = PIN.lock().unwrap_or_else(|e| e.into_inner());
    let playing_now = |except: &str| cands.iter().filter(|c| c.playing && c.key != except).map(|c| c.key.clone()).collect::<Vec<_>>();
    let step = CYCLE.swap(0, Ordering::SeqCst);
    if step != 0 && cands.len() > 1 {
        let n = cands.len() as i32;
        let cur = shown.and_then(|k| cands.iter().position(|c| c.key == k)).unwrap_or(0) as i32;
        let key = cands[(cur + step).rem_euclid(n) as usize].key.clone();
        *pin = Some(Pin { playing: playing_now(&key), key });
    }
    let p = pin.as_mut()?;
    let gone = !cands.iter().any(|c| c.key == p.key);
    let now = playing_now(&p.key);
    let fresh = now.iter().any(|k| !p.playing.contains(k));
    if gone || fresh {
        *pin = None;
        return None;
    }
    p.playing = now;
    Some(p.key.clone())
}

fn snapshot(s: &Session, prev: &Option<Snap>) -> Option<Snap> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let mut artist = props.Artist().map(|t| t.to_string()).unwrap_or_default();
    if s.SourceAppUserModelId().is_ok_and(|a| is_apple_music(&a.to_string())) {
        artist = apple_artist(&artist).to_string();
    }
    let info = s.GetPlaybackInfo().ok()?;
    let playing = info.PlaybackStatus().ok() == Some(Status::Playing);
    let controls = info.Controls().ok();
    let flag = |f: &dyn Fn(&windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls) -> Result<bool>| {
        controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(false)
    };
    let (mut pos, mut end) = (0.0, 0.0);
    if let Ok(tl) = s.GetTimelineProperties() {
        let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
        end = (tl.EndTime().map(|t| t.Duration).unwrap_or(0) - start) as f64 / 1e7;
        pos = (tl.Position().map(|t| t.Duration).unwrap_or(0) - start) as f64 / 1e7;
        // Konum son güncelleme anına göredir; çalıyorsa aradan geçen süreyi ekle.
        if playing {
            if let Ok(t) = tl.LastUpdatedTime() {
                let ago = (filetime_now() - t.UniversalTime) as f64 / 1e7;
                if (0.0..3600.0).contains(&ago) {
                    pos += ago;
                }
            }
        }
    }
    let thumb = props.Thumbnail().ok();
    let app = s.SourceAppUserModelId().map(|t| t.to_string()).unwrap_or_default();
    let art_key = format!("{app}|{title}|{artist}|{}", thumb.is_some());
    // Kapak bazen başlıktan sonra hazır olur: yoksa bir sonraki kontrolde yeniden dene.
    let art = match prev {
        Some(p) if p.art_key == art_key && p.art.is_some() => p.art.clone(),
        _ => thumb.as_ref().and_then(read_stream).map(Arc::new),
    };
    let (extras, uri) = if is_spotify(&app) {
        match spotify_extras(&title, &info) {
            Some((x, uri)) => (Some(x), uri),
            None => (None, String::new()),
        }
    } else {
        // Diğer oynatıcılar (Apple Music…): destekliyorlarsa Windows'tan.
        (smtc_extras(&info), String::new())
    };
    Some(Snap {
        app,
        title,
        artist,
        playing,
        pos: pos.max(0.0),
        end: end.max(0.0),
        at: Some(Instant::now()),
        can_prev: flag(&|c| c.IsPreviousEnabled()),
        can_next: flag(&|c| c.IsNextEnabled()),
        can_seek: flag(&|c| c.IsPlaybackPositionEnabled()) && end > 0.0,
        art,
        art_key,
        extras,
        uri,
    })
}

/// Soloist'in kartlardaki kimliği. Penceresi olmadığından Windows medya
/// oturumu açmaz; çaldığı Spotify Web API'den okunur. Exe adı olduğu için
/// ses ölçeri ve ses düzeyi süreçle eşleşir.
pub const SOLOIST_APP: &str = "soloist.exe";

/// İzleyiciyi hemen yeniden bakmaya zorlar (Soloist komutlarından sonra).
static WAKE: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);

fn wake() {
    if let Some(tx) = WAKE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(());
    }
}

/// Soloist açıksa ve hesapta o çalıyorsa anlık görüntüsü. Ağ hatasında
/// kart titremesin diye önceki Soloist görüntüsü korunur.
fn soloist_snap(prev: &Option<Snap>) -> Option<Snap> {
    use carlui_spotify::soloist;
    if !soloist::running() || !carlui_spotify::connected() {
        return None;
    }
    let n = match carlui_spotify::now_playing() {
        Ok(Some(n)) if n.device.eq_ignore_ascii_case(soloist::NAME) => n,
        Ok(_) => return None,
        Err(e) => {
            warn!("Soloist çalanı okunamadı: {}", e.text());
            return prev.clone().filter(|p| p.app == SOLOIST_APP);
        }
    };
    let art_key = format!("{SOLOIST_APP}|{}|{}", n.id, n.art);
    let art = match prev {
        Some(p) if p.art_key == art_key && p.art.is_some() => p.art.clone(),
        _ if n.art.starts_with("https://") => carlui_dl::http::request("GET", &n.art, "", &[]).ok().filter(|r| r.ok() && !r.body.is_empty()).map(|r| Arc::new(r.body)),
        _ => None,
    };
    let end = n.dur_ms as f64 / 1000.0;
    let extras = Some(Extras::of(&n));
    let uri = n.uri.clone();
    Some(Snap {
        app: SOLOIST_APP.into(),
        title: n.title,
        artist: n.artist,
        playing: n.playing,
        pos: n.pos_ms as f64 / 1000.0,
        end,
        at: Some(Instant::now()),
        can_prev: n.can_prev,
        can_next: n.can_next,
        can_seek: n.can_seek,
        art,
        art_key,
        extras,
        uri,
    })
}

/// İzleyiciyi başlatır. Her anlamlı değişiklikte `shared` güncellenir ve
/// `notify` penceresine `msg` gönderilir.
pub fn start(notify: isize, msg: u32, shared: Arc<Mutex<Option<Snap>>>) {
    std::thread::Builder::new()
        .name("media".into())
        .spawn(move || {
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let mgr = loop {
                match Manager::RequestAsync().and_then(|op| op.get()) {
                    Ok(m) => break m,
                    Err(e) => {
                        warn!("medya oturumları alınamadı: {e}; 5 sn sonra yeniden denenecek");
                        std::thread::sleep(Duration::from_secs(5));
                    }
                }
            };
            let (tx, rx) = mpsc::channel::<()>();
            *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
            let t1 = tx.clone();
            let _ = mgr.SessionsChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t1.send(());
                Ok(())
            }));
            let t2 = tx.clone();
            let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t2.send(());
                Ok(())
            }));
            let mut subscribed: Vec<Session> = Vec::new();
            let mut last: Option<Snap> = None;
            let mut last_key: Option<String> = None;
            info!("medya izleyicisi başladı");
            loop {
                // Yeni oturumların olaylarına abone ol (tekrar abone olma).
                let current: Vec<Session> = mgr.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                for s in &current {
                    if subscribed.contains(s) {
                        continue;
                    }
                    let (a, b, c) = (tx.clone(), tx.clone(), tx.clone());
                    let _ = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                        let _ = a.send(());
                        Ok(())
                    }));
                    let _ = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                        let _ = b.send(());
                        Ok(())
                    }));
                    let _ = s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                        let _ = c.send(());
                        Ok(())
                    }));
                    subscribed.push(s.clone());
                }
                subscribed.retain(|s| current.contains(s));

                let solo = soloist_snap(&last);
                let solo_on = solo.is_some() || carlui_spotify::soloist::running();
                let mut cands: Vec<Cand> = Vec::new();
                for s in &current {
                    let st = status(s);
                    if !matches!(st, Status::Playing | Status::Paused | Status::Changing) {
                        continue;
                    }
                    let app = s.SourceAppUserModelId().map(|t| t.to_string()).unwrap_or_default();
                    // Adanın Soloist adına açtığı oturum: Soloist zaten ayrıca okunuyor.
                    if crate::mediakeys::is_ours(&app) {
                        continue;
                    }
                    let n = cands.iter().filter(|c| c.session.is_some() && c.key.rsplit_once('#').map(|k| k.0) == Some(app.as_str())).count();
                    cands.push(Cand { key: format!("{app}#{n}"), playing: st == Status::Playing, session: Some(s.clone()) });
                }
                if let Some(o) = &solo {
                    cands.push(Cand { key: SOLOIST_APP.into(), playing: o.playing, session: None });
                }
                let snap_of = |c: &Cand| match &c.session {
                    Some(s) => snapshot(s, &last),
                    None => solo.clone(),
                };
                let pin = pinned(&cands, last_key.as_deref());
                let chosen = pin.and_then(|k| cands.iter().find(|c| c.key == k)).and_then(|c| snap_of(c).map(|s| (c.key.clone(), s)));
                let snap = chosen.or_else(|| {
                    // Kendiliğinden: çalan Windows oturumu, sonra çalan Soloist,
                    // sonra sistemin "geçerli" saydığı oturum, en son duran Soloist.
                    let cur = mgr.GetCurrentSession().ok();
                    let sys = cands
                        .iter()
                        .find(|c| c.playing && c.session.is_some())
                        .or_else(|| cands.iter().find(|c| c.session.is_some() && c.session == cur))
                        .and_then(|c| snap_of(c).map(|s| (c.key.clone(), s)));
                    let solo = solo.clone().map(|s| (SOLOIST_APP.to_string(), s));
                    match (sys, solo) {
                        (Some(s), _) if s.1.playing => Some(s),
                        (_, Some(o)) if o.1.playing => Some(o),
                        (s, o) => s.or(o),
                    }
                });
                let (key, snap) = match snap {
                    Some((k, mut s)) => {
                        apply_pending(&mut s);
                        (Some(k), Some(s))
                    }
                    None => (None, None),
                };
                let idx = key.as_deref().and_then(|k| cands.iter().position(|c| c.key == k)).unwrap_or(0);
                // Kaynak sayısı ya da sırası değişince de kart yenilenir (noktalar,
                // kaydırınca aynı şarkıyı çalan diğer kaynağa geçiş).
                let src = ((cands.len().min(0xFFFF) as u32) << 16) | idx.min(0xFFFF) as u32;
                let src_moved = SOURCES.swap(src, Ordering::Relaxed) != src;
                last_key = key;
                let dirty = DIRTY.swap(false, Ordering::SeqCst) || src_moved;
                let changed = match (&snap, &last) {
                    (Some(a), Some(b)) => dirty || a.differs(b),
                    (None, None) => false,
                    _ => true,
                };
                if changed {
                    if let Ok(mut g) = shared.lock() {
                        *g = snap.clone();
                    }
                    unsafe {
                        let _ = PostMessageW(HWND(notify as _), msg, WPARAM(0), LPARAM(0));
                    }
                }
                last = snap;

                // Olay bekle; art arda gelenleri birleştir. Kapak bazen başlıktan
                // biraz sonra gelir, bu yüzden 2 sn'de bir de kontrol et (yalnızca bir şey çalarken).
                // Soloist olay göndermez: açıkken API'ye düzenli bakılır (çalarken
                // 3 sn, dururken 8 sn), kapalıyken açılıp açılmadığına 10 sn'de bir.
                // Kurulu değilken de bakılır: ada açıkken Ayarlar'dan (başka süreç)
                // kurulabilir ve bunu haber veren bir olay yoktur.
                let wait = match &last {
                    Some(s) if s.app == SOLOIST_APP && s.playing => Duration::from_secs(3),
                    Some(_) => Duration::from_secs(2),
                    None if solo_on => Duration::from_secs(8),
                    None => Duration::from_secs(10),
                };
                match rx.recv_timeout(wait) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                std::thread::sleep(Duration::from_millis(60));
                while rx.try_recv().is_ok() {}
            }
        })
        .ok();
}

#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    Seek(f64),
    /// Karıştırmayı bu duruma getir.
    Shuffle(bool),
    /// Masaüstü Spotify: kendi karıştır düğmesine bas (kapalı → karıştır →
    /// akıllı karıştır). Düğme bulunamazsa karıştırma bu duruma getirilir.
    ShuffleNext(bool),
    /// Döngüyü bu kipe getir.
    Repeat(Repeat),
}

/// Kartta gösterilen karıştır/döngü değerini hemen değiştirip (iyimser)
/// Spotify'a gönderir. Kartta düğme yoksa `false`.
pub fn toggle_extra(m: &mut Snap, shuffle: bool) -> bool {
    let Some(x) = m.extras.as_mut() else { return false };
    let cmd = if shuffle {
        if !x.can_shuffle {
            return false;
        }
        if (is_spotify(&m.app) || m.app == SOLOIST_APP) && !shuffle_button_missing() {
            // Spotify'ın kendi sırası: kapalı → karıştır → akıllı karıştır → kapalı.
            // Soloist çalarken de masaüstü Spotify açıksa aynı çalmayı uzaktan
            // yönetir; onun düğmesine basılır (Web API akıllı karıştırmayı
            // açtıramaz). O liste için akıllı karıştırma yoksa Spotify
            // karıştırmayı kapatır; gerçek durum birazdan izleyiciden gelir.
            let fallback = !x.shuffle;
            (x.shuffle, x.smart) = match (x.shuffle, x.smart) {
                (false, _) => (true, false),
                (true, false) => (true, true),
                (true, true) => (false, false),
            };
            Cmd::ShuffleNext(fallback)
        } else {
            // Akıllı karıştırmadayken basmak karıştırmayı kapatır.
            x.shuffle = !x.shuffle;
            x.smart = false;
            Cmd::Shuffle(x.shuffle)
        }
    } else {
        if !x.can_repeat {
            return false;
        }
        x.repeat = x.repeat.next();
        Cmd::Repeat(x.repeat)
    };
    hold(*x);
    command(m, cmd);
    true
}

/// Komutu, `app` kimlikli oturuma (yoksa geçerli oturuma) gönderir.
pub fn command(m: &Snap, cmd: Cmd) {
    let (app, title) = (m.app.clone(), m.title.clone());
    let extra = matches!(cmd, Cmd::Shuffle(_) | Cmd::ShuffleNext(_) | Cmd::Repeat(_));
    // Masaüstü Spotify: önce kendi karıştır düğmesi (akıllı karıştırmaya da
    // geçebilen tek yol); bulunamazsa aşağıdaki yollardan aç/kapat.
    if let Cmd::ShuffleNext(fallback) = cmd {
        let m = m.clone();
        std::thread::spawn(move || {
            if crate::spotify_ui::press_shuffle() {
                info!("Spotify karıştır düğmesine basıldı ({})", m.app);
                settle();
            } else {
                info!("Spotify karıştır düğmesi yok; Web API ile karıştırma {}", if fallback { "açılıyor" } else { "kapatılıyor" });
                *NO_BUTTON.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                // Kart "akıllı karıştır" göstermiş olabilir; Web API yalnızca
                // aç/kapa yapar: gösterilen durum gerçekte olacakla düzeltilir.
                if let Some(x) = m.extras {
                    hold(Extras { shuffle: fallback, smart: false, ..x });
                    DIRTY.store(true, Ordering::SeqCst);
                    wake();
                }
                command(&m, Cmd::Shuffle(fallback));
            }
        });
        return;
    }
    // Masaüstü Spotify: hesap bağlıysa karıştır/döngü Web API'den (durum da oradan okunuyor).
    if app == SOLOIST_APP || (extra && is_spotify(&app) && carlui_spotify::connected()) {
        std::thread::spawn(move || {
            use carlui_spotify::Control;
            let r = match cmd {
                Cmd::PlayPause => carlui_spotify::pause().and_then(|paused| if paused { Ok(()) } else { carlui_spotify::resume() }),
                Cmd::Next => carlui_spotify::control(Control::Next),
                Cmd::Prev => carlui_spotify::control(Control::Prev),
                Cmd::Seek(sec) => carlui_spotify::control(Control::Seek((sec.max(0.0) * 1000.0) as u64)),
                Cmd::Shuffle(on) | Cmd::ShuffleNext(on) => carlui_spotify::control(Control::Shuffle(on)),
                Cmd::Repeat(r) => carlui_spotify::control(Control::Repeat(r)),
            };
            if let Err(e) = r {
                warn!("Spotify komutu başarısız: {cmd:?}: {}", e.text());
            }
            if extra {
                settle();
            } else {
                // Spotify durumu hemen yansıtmayabilir.
                std::thread::sleep(Duration::from_millis(400));
                wake();
            }
        });
        return;
    }
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let Ok(mgr) = Manager::RequestAsync().and_then(|op| op.get()) else { return };
        // Aynı uygulamanın birden çok oturumu olabilir: kartta görünen başlıklı olan.
        let same: Vec<Session> = mgr.GetSessions().map(|v| v.into_iter().filter(|s| s.SourceAppUserModelId().map(|i| i == app).unwrap_or(false)).collect()).unwrap_or_default();
        let titled = || {
            same.iter().find(|s| await_op(s.TryGetMediaPropertiesAsync(), 1000, "medya bilgisi").and_then(|p| p.Title().ok()).is_some_and(|t| t == title.as_str())).cloned()
        };
        let session = if same.len() > 1 { titled() } else { None }.or_else(|| same.first().cloned()).or_else(|| mgr.GetCurrentSession().ok());
        let Some(s) = session else { return };
        let r = match cmd {
            Cmd::PlayPause => s.TryTogglePlayPauseAsync().and_then(|op| op.get()),
            Cmd::Next => s.TrySkipNextAsync().and_then(|op| op.get()),
            Cmd::Prev => s.TrySkipPreviousAsync().and_then(|op| op.get()),
            Cmd::Seek(sec) => {
                let start = s.GetTimelineProperties().and_then(|t| t.StartTime()).map(|t| t.Duration).unwrap_or(0);
                s.TryChangePlaybackPositionAsync(start + (sec * 1e7) as i64).and_then(|op| op.get())
            }
            Cmd::Shuffle(on) | Cmd::ShuffleNext(on) => s.TryChangeShuffleActiveAsync(on).and_then(|op| op.get()),
            Cmd::Repeat(r) => {
                let mode = match r {
                    Repeat::Off => MediaPlaybackAutoRepeatMode::None,
                    Repeat::Context => MediaPlaybackAutoRepeatMode::List,
                    Repeat::Track => MediaPlaybackAutoRepeatMode::Track,
                };
                s.TryChangeAutoRepeatModeAsync(mode).and_then(|op| op.get())
            }
        };
        match r {
            Ok(true) => {}
            Ok(false) => warn!("medya komutu reddedildi: {cmd:?} ({app})"),
            Err(e) => warn!("medya komutu başarısız: {cmd:?}: {e}"),
        }
        if extra {
            settle();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_music_taninir_ve_album_ayrilir() {
        assert!(is_apple_music("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"));
        assert!(is_apple_music("AppleMusic.exe"));
        assert!(!is_apple_music("Spotify.exe"));
        assert_eq!(apple_artist("Tarkan \u{2014} Karma"), "Tarkan");
        assert_eq!(apple_artist("Duman"), "Duman");
        // Tire içeren sanatçı adı bozulmaz (yalnızca uzun tire ayırır).
        assert_eq!(apple_artist("Jay-Z \u{2014} The Blueprint"), "Jay-Z");
    }

    #[test]
    fn basilan_durum_spotify_yansitana_kadar_tutulur() {
        let old = Extras { can_shuffle: true, can_repeat: true, ..Default::default() };
        let want = Extras { shuffle: true, smart: true, ..old };
        let snap = |x: Extras| Snap { extras: Some(x), ..Default::default() };
        hold(want);
        // Spotify henüz eskisini bildiriyor: basılan gösterilir.
        let mut s = snap(old);
        apply_pending(&mut s);
        assert_eq!(s.extras, Some(want));
        // Spotify yansıttı: tutma biter, sonra gelen gerçek durum gösterilir.
        let mut s = snap(want);
        apply_pending(&mut s);
        assert_eq!(s.extras, Some(want));
        let mut s = snap(old);
        apply_pending(&mut s);
        assert_eq!(s.extras, Some(old));
        // Süre dolunca da gerçek durum gösterilir.
        *PENDING.lock().unwrap() = Some((want, Instant::now() - HOLD));
        let mut s = snap(old);
        apply_pending(&mut s);
        assert_eq!(s.extras, Some(old));
    }
}
