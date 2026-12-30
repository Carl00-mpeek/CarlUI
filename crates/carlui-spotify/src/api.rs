//! Web API çağrıları: arama, çalma listeleri, cihazlar ve çalma.
//! Hepsi engelleyicidir. 429'da bir kez `Retry-After` kadar beklenir,
//! 401'de erişim anahtarı yenilenip bir kez yeniden denenir.

use crate::{auth, device, soloist, Error};
use carlui_dl::http;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

pub(crate) const API: &str = "https://api.spotify.com/v1";
/// Çalma listesi önbelleğinin ömrü.
const CACHE_FOR: Duration = Duration::from_secs(60 * 60);
/// Başarısız ön yüklemeden sonra yeniden denemeden önce beklenen süre:
/// geçici hatada (5xx, ağ) kısa, diğerlerinde uzun.
const RETRY_TRANSIENT: Duration = Duration::from_secs(15);
const RETRY_OTHER: Duration = Duration::from_secs(60);
/// Okuma isteği 5xx alırsa denemeler arasındaki beklemeler.
const SERVER_RETRY: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];
/// En çok bu kadar sayfa (×50) çalma listesi okunur.
const MAX_PAGES: usize = 20;
/// 429'da en çok bu kadar beklenir; daha uzunsa hata döner.
const MAX_WAIT: u64 = 5;
/// Yeni açılan Soloist'in cihaz listesinde görünmesi için en uzun bekleme.
const SOLOIST_WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub name: String,
    pub artist: String,
    pub uri: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playlist {
    pub name: String,
    pub uri: String,
}

static CACHE: Mutex<Option<(Vec<Playlist>, Instant)>> = Mutex::new(None);
static LOADING: AtomicBool = AtomicBool::new(false);
/// Çalma listelerini almadaki son başarısızlık; başarıda silinir.
static LAST_FAIL: Mutex<Option<(Error, Instant)>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Spotify'ın hata gövdesinden `Error`.
fn api_error(status: u32, body: &[u8]) -> Error {
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let e = v.get("error");
    let reason = e.and_then(|e| e.get("reason")).and_then(|r| r.as_str()).unwrap_or("");
    let msg: String = e.and_then(|e| e.get("message")).and_then(|m| m.as_str()).unwrap_or("").chars().take(200).collect();
    match (status, reason) {
        (403, "PREMIUM_REQUIRED") => Error::Premium,
        (404, "NO_ACTIVE_DEVICE") => Error::NoDevice,
        (404, _) if msg.to_ascii_lowercase().contains("device") => Error::NoDevice,
        // Eski bağlantı yeni izni (ör. kitaplık) içermiyor: yeniden bağlanmalı.
        (403, _) if msg.to_ascii_lowercase().contains("scope") => Error::Scope,
        (401, _) => Error::Auth(t!(
            "Spotify bağlantısı reddedildi. Ayarlar → Arama ve pano'dan yeniden bağla.",
            "Spotify rejected the connection. Reconnect it in Settings → Search and clipboard."
        )
        .into()),
        (429, _) => Error::Api(429, t!("Çok fazla istek; biraz sonra dene.", "Too many requests; try again shortly.").into()),
        _ => Error::Api(status, msg),
    }
}

/// Kimlikli tek istek; başarılı yanıtın gövdesini döner.
pub(crate) fn call(method: &str, url: &str, body: Option<&serde_json::Value>) -> Result<Vec<u8>, Error> {
    let data = body.map(|b| b.to_string()).unwrap_or_default();
    let mut retried_auth = false;
    let mut retried_rate = false;
    loop {
        let token = auth::access()?;
        let mut headers = format!("Authorization: Bearer {token}");
        if body.is_some() {
            headers.push_str("\r\nContent-Type: application/json");
        }
        let r = http::request(method, url, &headers, data.as_bytes()).map_err(|f| Error::Net(f.text()))?;
        if r.ok() {
            return Ok(r.body);
        }
        match r.status {
            401 if !retried_auth => {
                retried_auth = true;
                auth::forget();
            }
            429 if !retried_rate && r.retry_after.unwrap_or(1) <= MAX_WAIT => {
                retried_rate = true;
                std::thread::sleep(Duration::from_secs(r.retry_after.unwrap_or(1).max(1)));
            }
            s => {
                warn!("Spotify {method} {}: {s}", url.split('?').next().unwrap_or(""));
                return Err(api_error(s, &r.body));
            }
        }
    }
}

/// `f`'yi çalıştırır; sunucu hatasında (5xx) `waits` kadar bekleyip yeniden dener.
fn retry_server<T>(waits: &[Duration], mut f: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for w in waits {
        match f() {
            Err(Error::Api(500..=599, _)) => std::thread::sleep(*w),
            r => return r,
        }
    }
    f()
}

pub(crate) fn get(url: &str) -> Result<serde_json::Value, Error> {
    let body = retry_server(&SERVER_RETRY, || call("GET", url, None))?;
    Ok(serde_json::from_slice(&body).unwrap_or_default())
}

pub(crate) fn str_of(v: &serde_json::Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

/// Arama yanıtındaki ilk şarkı.
fn first_track(v: &serde_json::Value) -> Option<Track> {
    let t = v.get("tracks")?.get("items")?.as_array()?.iter().find(|t| !t.is_null())?;
    let artist = t.get("artists").and_then(|a| a.as_array()).and_then(|a| a.first()).map(|a| str_of(a, "name")).unwrap_or_default();
    let tr = Track { name: str_of(t, "name"), artist, uri: str_of(t, "uri") };
    tr.uri.starts_with("spotify:track:").then_some(tr)
}

fn parse_playlists(v: &serde_json::Value, out: &mut Vec<Playlist>) {
    if let Some(a) = v.get("items").and_then(|i| i.as_array()) {
        out.extend(a.iter().filter(|p| !p.is_null()).map(|p| Playlist { name: str_of(p, "name"), uri: str_of(p, "uri") }).filter(|p| !p.name.is_empty() && p.uri.starts_with("spotify:")));
    }
}

fn devices() -> Result<Vec<device::Device>, Error> {
    Ok(device::parse(&get(&format!("{API}/me/player/devices"))?))
}

/// Çalacak cihazı bulup `body`'yi çaldırır. Soloist kuruluysa gerekirse
/// açılır ve önce o denenir; açılamazsa masaüstü uygulamasına düşülür.
fn play(body: serde_json::Value) -> Result<(), Error> {
    let solo = soloist::enabled();
    let (fresh, solo_err) = match solo.then(soloist::start) {
        Some(Ok(f)) => (f, None),
        Some(Err(e)) => (false, Some(e)),
        None => (false, None),
    };
    let order = if solo { device::SOLOIST_ORDER } else { device::ORDER };
    let mut list = devices()?;
    if fresh {
        // Yeni açılan Soloist'in hesapta görünmesi birkaç saniye sürer.
        let t0 = Instant::now();
        while !list.iter().any(|d| device::Target::Soloist.accepts(d)) && t0.elapsed() < SOLOIST_WAIT {
            std::thread::sleep(Duration::from_millis(700));
            list = devices()?;
        }
    }
    let Some(d) = device::pick(&list, order, &device::host()) else {
        return Err(match (solo, solo_err) {
            (_, Some(e)) => e,
            (true, None) => Error::NotPaired,
            (false, None) => Error::NoDevice,
        });
    };
    call("PUT", &format!("{API}/me/player/play?device_id={}", auth::enc(&d.id)), Some(&body))?;
    Ok(())
}

/// İlk arama sonucunu çalar.
pub fn play_track(query: &str) -> Result<Track, Error> {
    let q = query.trim();
    if q.is_empty() {
        return Err(Error::NotFound);
    }
    let v = get(&format!("{API}/search?q={}&type=track&limit=1", auth::enc(q)))?;
    let t = first_track(&v).ok_or(Error::NotFound)?;
    play(serde_json::json!({ "uris": [t.uri] }))?;
    info!("Spotify çalıyor: {} — {}", t.name, t.artist);
    Ok(t)
}

/// Ses düzeyini (0–100) ayarlar: önce şu an çalan cihaz, yoksa çalma
/// sırasındaki ilk cihaz (Soloist kuruluysa o). Soloist burada açılmaz;
/// onun sesi sonraki açılışı için saklanır.
pub fn set_volume(pct: u8) -> Result<(), Error> {
    let list = devices()?;
    let order = if soloist::enabled() { device::SOLOIST_ORDER } else { device::ORDER };
    let d = list.iter().find(|d| d.active && !d.restricted).or_else(|| device::pick(&list, order, &device::host())).ok_or(Error::NoDevice)?;
    call("PUT", &format!("{API}/me/player/volume?volume_percent={}&device_id={}", pct.min(100), auth::enc(&d.id)), None)?;
    *lock(&VOLUME) = Some((Some(pct.min(100)), Instant::now()));
    if device::Target::Soloist.accepts(d) {
        soloist::remember_volume(pct);
    }
    Ok(())
}

/// Şu an çalan cihazı duraklatır (konum Spotify'da kalır). Çalan yoksa
/// `Ok(false)`.
pub fn pause() -> Result<bool, Error> {
    let list = devices()?;
    let Some(d) = list.iter().find(|d| d.active && !d.restricted) else { return Ok(false) };
    match call("PUT", &format!("{API}/me/player/pause?device_id={}", auth::enc(&d.id)), None) {
        Ok(_) => Ok(true),
        // Zaten duraklatılmışsa Spotify 403 döner.
        Err(Error::Api(403, _)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Duraklatılan şarkıyı kaldığı yerden sürdürür. Etkin cihaz kalmadıysa
/// (ör. Soloist kapatılıp açıldıysa) çalma oraya aktarılıp sürdürülür.
pub fn resume() -> Result<(), Error> {
    let list = devices()?;
    if let Some(d) = list.iter().find(|d| d.active && !d.restricted) {
        call("PUT", &format!("{API}/me/player/play?device_id={}", auth::enc(&d.id)), None)?;
        return Ok(());
    }
    let solo = soloist::enabled();
    let fresh = if solo { soloist::start()? } else { false };
    let order = if solo { device::SOLOIST_ORDER } else { device::ORDER };
    let mut list = list;
    if fresh {
        list = devices()?;
        let t0 = Instant::now();
        while !list.iter().any(|d| device::Target::Soloist.accepts(d)) && t0.elapsed() < SOLOIST_WAIT {
            std::thread::sleep(Duration::from_millis(700));
            list = devices()?;
        }
    }
    let d = device::pick(&list, order, &device::host()).ok_or(if solo { Error::NotPaired } else { Error::NoDevice })?;
    call("PUT", &format!("{API}/me/player"), Some(&serde_json::json!({ "device_ids": [d.id], "play": true })))?;
    Ok(())
}

/// Spotify'da şu an çalan (`/me/player`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NowPlaying {
    /// Çalan cihazın adı (Soloist: "CarlUI").
    pub device: String,
    /// Şarkı/bölüm kimliği (kapak önbelleği için).
    pub id: String,
    /// Spotify adresi ("spotify:track:…"; bölümde "spotify:episode:…").
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub pos_ms: u64,
    pub dur_ms: u64,
    /// Kapak görselinin adresi (~300 px), yoksa boş.
    pub art: String,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_seek: bool,
    /// Karıştırma açık mı; `smart_shuffle` Spotify'ın akıllı karıştırması
    /// (öneri ekleyen). Akıllı karıştırma Web API'den yalnızca okunabilir.
    pub shuffle: bool,
    pub smart_shuffle: bool,
    pub repeat: Repeat,
    pub can_shuffle: bool,
    pub can_repeat: bool,
    /// Çalan cihazın Spotify içindeki ses düzeyi (0–100); cihaz ses
    /// ayarlatmıyorsa `None`.
    pub volume: Option<u8>,
}

/// Döngü kipi: kapalı, liste/albüm, tek şarkı.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    Context,
    Track,
}

impl Repeat {
    /// Spotify'daki sıra: kapalı → liste → şarkı → kapalı.
    pub fn next(self) -> Self {
        match self {
            Repeat::Off => Repeat::Context,
            Repeat::Context => Repeat::Track,
            Repeat::Track => Repeat::Off,
        }
    }

    fn api(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::Context => "context",
            Repeat::Track => "track",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "context" => Repeat::Context,
            "track" => Repeat::Track,
            _ => Repeat::Off,
        }
    }
}

fn parse_player(v: &serde_json::Value) -> Option<NowPlaying> {
    let item = v.get("item").filter(|i| !i.is_null())?;
    let title = str_of(item, "name");
    if title.is_empty() {
        return None;
    }
    let names = |a: Option<&serde_json::Value>| -> String { a.and_then(|a| a.as_array()).map(|a| a.iter().map(|x| str_of(x, "name")).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ")).unwrap_or_default() };
    let mut artist = names(item.get("artists"));
    if artist.is_empty() {
        artist = item.get("show").map(|s| str_of(s, "name")).unwrap_or_default();
    }
    let images = item.get("album").or_else(|| item.get("show")).and_then(|a| a.get("images")).or_else(|| item.get("images")).and_then(|i| i.as_array());
    let art = images
        .and_then(|imgs| imgs.iter().min_by_key(|i| (i.get("width").and_then(|w| w.as_i64()).unwrap_or(640) - 300).abs()))
        .map(|i| str_of(i, "url"))
        .unwrap_or_default();
    let dis = |k: &str| v.get("actions").and_then(|a| a.get("disallows")).and_then(|d| d.get(k)).and_then(|x| x.as_bool()).unwrap_or(false);
    let num = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let dur_ms = num(item, "duration_ms");
    Some(NowPlaying {
        device: v.get("device").map(|d| str_of(d, "name")).unwrap_or_default(),
        id: str_of(item, "id"),
        uri: str_of(item, "uri"),
        title,
        artist,
        playing: v.get("is_playing").and_then(|x| x.as_bool()).unwrap_or(false),
        pos_ms: num(v, "progress_ms"),
        dur_ms,
        art,
        can_prev: !dis("skipping_prev"),
        can_next: !dis("skipping_next"),
        can_seek: !dis("seeking") && dur_ms > 0,
        shuffle: v.get("shuffle_state").and_then(|x| x.as_bool()).unwrap_or(false),
        smart_shuffle: v.get("smart_shuffle").and_then(|x| x.as_bool()).unwrap_or(false),
        repeat: Repeat::parse(v.get("repeat_state").and_then(|x| x.as_str()).unwrap_or("off")),
        can_shuffle: !dis("toggling_shuffle"),
        can_repeat: !(dis("toggling_repeat_context") && dis("toggling_repeat_track")),
        volume: v
            .get("device")
            .filter(|d| d.get("supports_volume").and_then(|x| x.as_bool()) != Some(false))
            .and_then(|d| d.get("volume_percent")?.as_u64())
            .and_then(|p| u8::try_from(p).ok())
            .filter(|p| *p <= 100),
    })
}

/// Hesapta şu an çalan (ya da duraklatılmış) şarkı; yoksa `None`.
pub fn now_playing() -> Result<Option<NowPlaying>, Error> {
    let body = call("GET", &format!("{API}/me/player?additional_types=episode"), None)?;
    if body.is_empty() {
        return Ok(None);
    }
    let v = serde_json::from_slice(&body).unwrap_or_default();
    // Ses telefondan ya da başka bir Spotify'dan değiştirilmiş olabilir.
    if let Some(pct) = soloist_volume(&v) {
        soloist::remember_volume(pct);
    }
    let np = parse_player(&v);
    *lock(&VOLUME) = Some((np.as_ref().and_then(|n| n.volume), Instant::now()));
    Ok(np)
}

/// Son bilinen ses düzeyi ve ne zaman öğrenildiği (`None` içi: cihaz yok ya da
/// ses ayarlatmıyor).
static VOLUME: Mutex<Option<(Option<u8>, Instant)>> = Mutex::new(None);
static VOLUME_LOADING: AtomicBool = AtomicBool::new(false);
/// Ses düzeyi bu kadar süre taze sayılır; telefondan değişmiş olabilir.
const VOLUME_FRESH: Duration = Duration::from_secs(3);

/// Son bilinen ses düzeyi (ağa çıkmaz). Hiç öğrenilmediyse `None`;
/// öğrenildi ama cihaz ses ayarlatmıyorsa `Some(None)`.
pub fn volume_cached() -> Option<Option<u8>> {
    lock(&VOLUME).map(|(v, _)| v)
}

/// Ses düzeyi eskiyse arka planda yeniler; bitince `done` çağrılır.
pub fn prefetch_volume(done: impl FnOnce() + Send + 'static) {
    if lock(&VOLUME).is_some_and(|(_, at)| at.elapsed() < VOLUME_FRESH) || VOLUME_LOADING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        if now_playing().is_err() {
            // Hata da bir yanıt: kısa süre yeniden sorma.
            let mut v = lock(&VOLUME);
            *v = Some((v.and_then(|(p, _)| p), Instant::now()));
        }
        VOLUME_LOADING.store(false, Ordering::Release);
        done();
    });
}

/// `/me/player` yanıtının ham hali (tanılama için; boşsa çalan yok).
pub fn player_json() -> Result<String, Error> {
    Ok(String::from_utf8_lossy(&call("GET", &format!("{API}/me/player?additional_types=episode"), None)?).into_owned())
}

/// Çalan cihaz Soloist ise ses düzeyi.
fn soloist_volume(v: &serde_json::Value) -> Option<u8> {
    let d = v.get("device").filter(|d| str_of(d, "name").eq_ignore_ascii_case(soloist::NAME))?;
    d.get("volume_percent")?.as_u64().and_then(|p| u8::try_from(p).ok()).filter(|p| *p <= 100)
}

/// Çalan cihaza gönderilen komut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Next,
    Prev,
    /// Bu konuma (ms) sar.
    Seek(u64),
    /// Karıştırmayı aç/kapat (kapatmak akıllı karıştırmayı da kapatır).
    Shuffle(bool),
    Repeat(Repeat),
}

pub fn control(c: Control) -> Result<(), Error> {
    match c {
        Control::Next => call("POST", &format!("{API}/me/player/next"), None),
        Control::Prev => call("POST", &format!("{API}/me/player/previous"), None),
        Control::Seek(ms) => call("PUT", &format!("{API}/me/player/seek?position_ms={ms}"), None),
        Control::Shuffle(on) => call("PUT", &format!("{API}/me/player/shuffle?state={on}"), None),
        Control::Repeat(r) => call("PUT", &format!("{API}/me/player/repeat?state={}", r.api()), None),
    }?;
    Ok(())
}

/// Beğenilen Şarkılar'a eklenebilir bir şarkı adresi mi? (Bölümler,
/// yerel dosyalar ve reklamlar değil.)
pub fn likeable(uri: &str) -> bool {
    uri.strip_prefix("spotify:track:").is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Şarkı Beğenilen Şarkılar'da mı? (`GET /me/library/contains`, Şubat 2026
/// sonrası kitaplık ucu; `user-library-read` izni ister.)
pub fn liked(uri: &str) -> Result<bool, Error> {
    if !likeable(uri) {
        return Err(Error::NotFound);
    }
    let v = get(&format!("{API}/me/library/contains?uris={}", auth::enc(uri)))?;
    Ok(v.as_array().and_then(|a| a.first()).and_then(|b| b.as_bool()).unwrap_or(false))
}

/// Şarkıyı Beğenilen Şarkılar'a ekler (`on`) ya da oradan çıkarır
/// (`PUT`/`DELETE /me/library`; `user-library-modify` izni ister).
pub fn set_liked(uri: &str, on: bool) -> Result<(), Error> {
    if !likeable(uri) {
        return Err(Error::NotFound);
    }
    call(if on { "PUT" } else { "DELETE" }, &format!("{API}/me/library?uris={}", auth::enc(uri)), None)?;
    info!("Spotify: {uri} {}", if on { "beğenilenlere eklendi" } else { "beğenilenlerden çıkarıldı" });
    Ok(())
}

/// Çalma listesini (ya da başka bir bağlamı) çalar.
pub fn play_list(uri: &str) -> Result<(), Error> {
    play(serde_json::json!({ "context_uri": uri }))
}

/// Kullanıcının çalma listeleri; `force` değilse bir saatlik önbellekten.
pub fn playlists(force: bool) -> Result<Vec<Playlist>, Error> {
    if !force {
        if let Some(l) = playlists_cached() {
            return Ok(l);
        }
    }
    let r = fetch_playlists();
    match &r {
        Ok(l) => {
            *lock(&CACHE) = Some((l.clone(), Instant::now()));
            *lock(&LAST_FAIL) = None;
        }
        Err(e) => *lock(&LAST_FAIL) = Some((e.clone(), Instant::now())),
    }
    r
}

fn fetch_playlists() -> Result<Vec<Playlist>, Error> {
    let mut out = Vec::new();
    let mut url = format!("{API}/me/playlists?limit=50");
    for _ in 0..MAX_PAGES {
        let v = get(&url)?;
        parse_playlists(&v, &mut out);
        match v.get("next").and_then(|n| n.as_str()) {
            Some(n) if n.starts_with(API) => url = n.to_string(),
            _ => break,
        }
    }
    Ok(out)
}

/// Önbellekteki (süresi geçmemiş) çalma listeleri; istek atmaz.
pub fn playlists_cached() -> Option<Vec<Playlist>> {
    lock(&CACHE).as_ref().filter(|(_, at)| at.elapsed() < CACHE_FOR).map(|(l, _)| l.clone())
}

/// Çalma listeleri en son neden alınamadı; son deneme başarılıysa `None`.
pub fn playlists_error() -> Option<Error> {
    lock(&LAST_FAIL).as_ref().map(|(e, _)| e.clone())
}

/// Bu hatadan sonra ön yükleme ne kadar bekletilir?
fn cooldown(e: &Error) -> Duration {
    match e {
        Error::Net(_) | Error::Api(500..=599, _) => RETRY_TRANSIENT,
        _ => RETRY_OTHER,
    }
}

/// Önbellek boşsa arka planda bir kez doldurur, bitince `done` çağrılır.
/// Yükleme sürerken ya da az önce başarısız olduysa bir şey yapmaz.
pub fn prefetch(done: impl FnOnce() + Send + 'static) {
    if playlists_cached().is_some() || lock(&LAST_FAIL).as_ref().is_some_and(|(e, at)| at.elapsed() < cooldown(e)) {
        return;
    }
    if LOADING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = playlists(false) {
            warn!("Spotify çalma listeleri alınamadı: {}", e.text());
        }
        LOADING.store(false, Ordering::Release);
        done();
    });
}

/// Çalma listeleri yükleniyor mu?
pub fn loading() -> bool {
    LOADING.load(Ordering::Acquire)
}

pub fn forget() {
    *lock(&CACHE) = None;
    *lock(&LAST_FAIL) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arama_sonucu() {
        let v = serde_json::json!({"tracks":{"items":[{"name":"Bir Derdim Var","uri":"spotify:track:123","artists":[{"name":"mor ve ötesi"}]}]}});
        assert_eq!(first_track(&v), Some(Track { name: "Bir Derdim Var".into(), artist: "mor ve ötesi".into(), uri: "spotify:track:123".into() }));
        assert_eq!(first_track(&serde_json::json!({"tracks":{"items":[]}})), None);
    }

    #[test]
    fn listeler_bos_girdileri_atlar() {
        let v = serde_json::json!({"items":[null,{"name":"Yol","uri":"spotify:playlist:1"},{"name":"","uri":"spotify:playlist:2"}]});
        let mut out = Vec::new();
        parse_playlists(&v, &mut out);
        assert_eq!(out, vec![Playlist { name: "Yol".into(), uri: "spotify:playlist:1".into() }]);
    }

    #[test]
    fn calan_cozulur() {
        let v = serde_json::json!({"device":{"name":"CarlUI"},"is_playing":true,"progress_ms":61000,
            "actions":{"disallows":{"skipping_prev":true}},
            "item":{"id":"t1","name":"Şarkı","duration_ms":200000,"artists":[{"name":"A"},{"name":"B"}],
                "album":{"images":[{"url":"big","width":640},{"url":"mid","width":300},{"url":"small","width":64}]}}});
        let n = parse_player(&v).unwrap();
        assert_eq!((n.device.as_str(), n.title.as_str(), n.artist.as_str(), n.art.as_str()), ("CarlUI", "Şarkı", "A, B", "mid"));
        assert!(n.playing && !n.can_prev && n.can_next && n.can_seek);
        assert_eq!((n.pos_ms, n.dur_ms), (61000, 200000));
        assert_eq!(parse_player(&serde_json::json!({"is_playing":false,"item":null})), None);
        assert!(!n.shuffle && !n.smart_shuffle && n.repeat == Repeat::Off && n.can_shuffle && n.can_repeat);
        assert_eq!(n.volume, None);
        let vol = |d: serde_json::Value| parse_player(&serde_json::json!({"device":d,"item":{"name":"x"}})).unwrap().volume;
        assert_eq!(vol(serde_json::json!({"volume_percent":40})), Some(40));
        assert_eq!(vol(serde_json::json!({"volume_percent":40,"supports_volume":false})), None);
    }

    #[test]
    fn karistirma_ve_dongu() {
        let v = serde_json::json!({"shuffle_state":true,"smart_shuffle":true,"repeat_state":"track",
            "actions":{"disallows":{"toggling_shuffle":true,"toggling_repeat_context":true}},
            "item":{"id":"t","name":"x","duration_ms":1}});
        let n = parse_player(&v).unwrap();
        assert!(n.shuffle && n.smart_shuffle && n.repeat == Repeat::Track && !n.can_shuffle && n.can_repeat);
        assert_eq!((Repeat::Off.next(), Repeat::Context.next(), Repeat::Track.next()), (Repeat::Context, Repeat::Track, Repeat::Off));
    }

    #[test]
    fn yalniz_soloist_sesi_okunur() {
        let on = |name: &str, vol: serde_json::Value| soloist_volume(&serde_json::json!({"device":{"name":name,"volume_percent":vol}}));
        assert_eq!(on("CarlUI", 30.into()), Some(30));
        assert_eq!(on("CarlUI", 0.into()), Some(0));
        assert_eq!(on("Telefon", 30.into()), None);
        assert_eq!(on("CarlUI", serde_json::Value::Null), None);
        assert_eq!(soloist_volume(&serde_json::json!({})), None);
    }

    #[test]
    fn sunucu_hatasi_yeniden_denenir() {
        let waits = [Duration::ZERO; 2];
        let run = |fails: u32, code: u32| {
            let mut n = 0;
            let r = retry_server(&waits, || {
                n += 1;
                if n <= fails { Err(Error::Api(code, String::new())) } else { Ok(()) }
            });
            (r.is_ok(), n)
        };
        assert_eq!(run(0, 503), (true, 1));
        assert_eq!(run(2, 503), (true, 3));
        assert_eq!(run(9, 503), (false, 3));
        // 5xx dışındakiler yinelenmez.
        assert_eq!(run(1, 404), (false, 1));
        assert_eq!(run(1, 429), (false, 1));
        assert_eq!(cooldown(&Error::Api(503, String::new())), RETRY_TRANSIENT);
        assert_eq!(cooldown(&Error::Api(429, String::new())), RETRY_OTHER);
    }

    #[test]
    fn hata_kodlari() {
        assert_eq!(api_error(403, br#"{"error":{"status":403,"message":"Player command failed: Premium required","reason":"PREMIUM_REQUIRED"}}"#), Error::Premium);
        assert_eq!(api_error(404, br#"{"error":{"status":404,"message":"Player command failed: No active device found","reason":"NO_ACTIVE_DEVICE"}}"#), Error::NoDevice);
        assert_eq!(api_error(404, br#"{"error":{"status":404,"message":"Device not found"}}"#), Error::NoDevice);
        assert_eq!(api_error(500, b"x"), Error::Api(500, String::new()));
        assert_eq!(api_error(403, br#"{"error":{"status":403,"message":"Insufficient client scope"}}"#), Error::Scope);
    }

    #[test]
    fn begenilebilir() {
        assert!(likeable("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));
        assert!(!likeable("spotify:episode:4uLU6hMCjMI75M1A2tKUQC"));
        assert!(!likeable("spotify:local:Sanatci:Album:Sarki:200"));
        assert!(!likeable("spotify:track:"));
        assert!(!likeable("spotify:track:a,spotify:track:b"));
        assert!(!likeable(""));
        let v = serde_json::json!({"item":{"name":"x","uri":"spotify:track:abc"}});
        assert_eq!(parse_player(&v).unwrap().uri, "spotify:track:abc");
    }
}
