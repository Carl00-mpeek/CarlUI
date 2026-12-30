//! YouTube hesabı: kullanıcının kendi Google Cloud istemcisiyle (Desktop app)
//! PKCE bağlantısı, kendi listelerini okuma, liste açma ve video ekleme.
//! Günlük 10.000 birim: ekleme 50, okuma 1 birim (günde yaklaşık 199 şarkı).

use crate::{
    accounts,
    matching::tidy_video,
    model::{List, ListRef, Service, Track},
    net::{list_at, msg, num_at, send, str_at, Stop},
};
use carlui_spotify::oauth::{enc, pkce, seal, unseal, wait_code};
use serde_json::{json, Value};
use std::{
    net::TcpListener,
    sync::{atomic::AtomicBool, Mutex},
    time::{Duration, Instant},
};

const API: &str = "https://www.googleapis.com/youtube/v3";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded";
const MAX_PAGES: usize = 110;

static TOKEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn token_slot() -> std::sync::MutexGuard<'static, Option<(String, Instant)>> {
    TOKEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn connected() -> bool {
    !accounts::load().google.refresh.is_empty()
}

pub fn disconnect() {
    let mut a = accounts::load();
    a.google.refresh.clear();
    accounts::save(&a);
    *token_slot() = None;
}

fn reconnect() -> Stop {
    Stop::Account(
        t!(
            "Google bağlantısı geçersiz oldu, yeniden bağla. (Google projen \"Testing\" durumundaysa bağlantı 7 günde bir düşer.)",
            "The Google connection is no longer valid; reconnect. (If your Google project is in \"Testing\", it expires every 7 days.)"
        )
        .into(),
    )
}

fn token(form: &str) -> Result<Value, Stop> {
    let (status, v) = send("POST", TOKEN_URL, FORM, form.as_bytes())?;
    if (200..300).contains(&status) {
        return Ok(v);
    }
    match str_at(&v, "/error").as_str() {
        "invalid_grant" => Err(reconnect()),
        e => msg(format!("Google: {e} {}", str_at(&v, "/error_description")).chars().take(220).collect::<String>()),
    }
}

fn keep(v: &Value) -> Result<String, Stop> {
    let t = str_at(v, "/access_token");
    if t.is_empty() {
        return msg("Google: access_token yok");
    }
    *token_slot() = Some((t.clone(), Instant::now() + Duration::from_secs(num_at(v, "/expires_in").clamp(60, 3600) - 30)));
    Ok(t)
}

/// Tarayıcıda onay ister. `secret` boşsa kayıtlı sır kullanılır.
pub fn connect(client_id: &str, secret: &str, open: impl FnOnce(&str), cancel: &AtomicBool) -> Result<(), Stop> {
    let client_id = client_id.trim();
    if !client_id.ends_with(".apps.googleusercontent.com") {
        return msg(t!("İstemci kimliği \".apps.googleusercontent.com\" ile bitmeli.", "The Client ID must end with \".apps.googleusercontent.com\"."));
    }
    let mut a = accounts::load();
    let secret = match secret.trim() {
        "" => unseal(&a.google.secret).unwrap_or_default(),
        s => s.to_string(),
    };
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| Stop::Msg(e.to_string()))?;
    let port = l.local_addr().map_err(|e| Stop::Msg(e.to_string()))?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let p = pkce().ok_or_else(|| Stop::Msg("pkce".into()))?;
    open(&format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=consent",
        enc(client_id),
        enc(&redirect),
        enc("https://www.googleapis.com/auth/youtube"),
        p.challenge,
        p.state
    ));
    let code = wait_code(&l, "YouTube", &p.state, cancel).map_err(|e| Stop::Msg(e.text()))?;
    drop(l);
    let mut form = format!("grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}", enc(&code), enc(&redirect), enc(client_id), p.verifier);
    if !secret.is_empty() {
        form.push_str(&format!("&client_secret={}", enc(&secret)));
    }
    let v = token(&form)?;
    let refresh = str_at(&v, "/refresh_token");
    let (Some(refresh), Some(secret)) = ((!refresh.is_empty()).then(|| seal(&refresh)).flatten(), if secret.is_empty() { Some(String::new()) } else { seal(&secret) }) else {
        return msg(t!("Google yenileme anahtarı vermedi.", "Google didn't return a refresh token."));
    };
    a.google = accounts::Google { client_id: client_id.into(), secret, refresh };
    if !accounts::save(&a) {
        return msg(t!("Bağlantı kaydedilemedi.", "Couldn't save the connection."));
    }
    keep(&v)?;
    info!("YouTube bağlandı");
    Ok(())
}

fn access() -> Result<String, Stop> {
    if let Some((t, until)) = token_slot().as_ref() {
        if Instant::now() < *until {
            return Ok(t.clone());
        }
    }
    let g = accounts::load().google;
    let Some(refresh) = unseal(&g.refresh) else {
        return Err(Stop::Account(t!("YouTube hesabı bağlı değil.", "No YouTube account is connected.").into()));
    };
    let mut form = format!("grant_type=refresh_token&refresh_token={}&client_id={}", enc(&refresh), enc(&g.client_id));
    if let Some(s) = unseal(&g.secret) {
        form.push_str(&format!("&client_secret={}", enc(&s)));
    }
    keep(&token(&form)?)
}

fn call(method: &str, path: &str, body: Option<Value>) -> Result<Value, Stop> {
    let mut again = false;
    loop {
        let headers = format!("Authorization: Bearer {}\r\nContent-Type: application/json", access()?);
        let data = body.as_ref().map(Value::to_string).unwrap_or_default();
        let (status, v) = send(method, &format!("{API}/{path}"), &headers, data.as_bytes())?;
        match (status, str_at(&v, "/error/errors/0/reason").as_str()) {
            (200..=299, _) => return Ok(v),
            (401, _) if !again => {
                again = true;
                *token_slot() = None;
            }
            (401, _) => return Err(reconnect()),
            (403, "quotaExceeded" | "dailyLimitExceeded") => return Err(Stop::Quota),
            (403, "accessNotConfigured") => {
                return msg(t!("Google projende \"YouTube Data API v3\" açık değil; etkinleştirip yeniden dene.", "\"YouTube Data API v3\" is not enabled in your Google project; enable it and retry."))
            }
            (s, why) => return msg(format!("YouTube {s} ({why}): {}", str_at(&v, "/error/message")).chars().take(220).collect::<String>()),
        }
    }
}

pub fn lists() -> Result<Vec<ListRef>, Stop> {
    let mut out = Vec::new();
    let mut page = String::new();
    for _ in 0..MAX_PAGES {
        let v = call("GET", &format!("playlists?part=snippet,contentDetails&mine=true&maxResults=50{page}"), None)?;
        out.extend(list_at(&v, "/items").iter().map(|p| ListRef {
            service: Service::YouTube,
            id: str_at(p, "/id"),
            name: str_at(p, "/snippet/title"),
            count: Some(num_at(p, "/contentDetails/itemCount") as u32),
            own: true,
        }));
        match str_at(&v, "/nextPageToken") {
            t if t.is_empty() => break,
            t => page = format!("&pageToken={}", enc(&t)),
        }
    }
    Ok(out)
}

fn parse_item(i: &Value) -> Option<Track> {
    let id = str_at(i, "/snippet/resourceId/videoId");
    let by = str_at(i, "/snippet/videoOwnerChannelTitle");
    if id.is_empty() || by.is_empty() {
        return None; // silinmiş ya da gizli video
    }
    Some(tidy_video(Track { title: str_at(i, "/snippet/title"), artists: vec![by], link: format!("https://music.youtube.com/watch?v={id}"), id, ..Default::default() }))
}

/// Hesaptaki liste (gizli olabilir).
pub fn read(id: &str, name: &str, on: &mut dyn FnMut(usize) -> bool) -> Result<List, Stop> {
    let mut l = List { name: name.into(), ..Default::default() };
    let mut page = String::new();
    for _ in 0..MAX_PAGES {
        let v = get_items(id, &page)?;
        l.tracks.extend(list_at(&v, "/items").iter().filter_map(parse_item));
        if !on(l.tracks.len()) {
            return Err(Stop::Cancelled);
        }
        match str_at(&v, "/nextPageToken") {
            t if t.is_empty() => break,
            t => page = format!("&pageToken={}", enc(&t)),
        }
    }
    Ok(l)
}

fn get_items(id: &str, page: &str) -> Result<Value, Stop> {
    call("GET", &format!("playlistItems?part=snippet&maxResults=50&playlistId={}{page}", enc(id)), None)
}

/// Resmî arama. Kotası eklemeden ayrıdır: günde 100 arama, bitince `Blocked`.
pub fn search(query: &str) -> Result<Vec<Track>, Stop> {
    match call("GET", &format!("search?part=snippet&type=video&videoCategoryId=10&maxResults=10&q={}", enc(query)), None) {
        Ok(v) => Ok(list_at(&v, "/items").iter().filter_map(parse_found).collect()),
        Err(Stop::Quota) => Err(Stop::Blocked),
        Err(Stop::Msg(m)) if m.starts_with("YouTube 403") || m.starts_with("YouTube 429") => {
            warn!("resmî arama: {m}");
            Err(Stop::Blocked)
        }
        Err(e) => Err(e),
    }
}

fn parse_found(i: &Value) -> Option<Track> {
    let id = str_at(i, "/id/videoId");
    // Arama sonucundaki yazılar HTML kaçışlıdır.
    let text = |p: &str| str_at(i, p).replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    let title = text("/snippet/title");
    (!id.is_empty() && !title.is_empty()).then(|| tidy_video(Track { title, artists: vec![text("/snippet/channelTitle")], link: format!("https://music.youtube.com/watch?v={id}"), id, ..Default::default() }))
}

/// Gizli liste açar.
pub fn create(name: &str) -> Result<String, Stop> {
    let name: String = name.chars().filter(|c| !matches!(c, '<' | '>')).take(150).collect();
    let v = call("POST", "playlists?part=snippet,status", Some(json!({"snippet": {"title": name}, "status": {"privacyStatus": "private"}})))?;
    match str_at(&v, "/id") {
        id if id.is_empty() => msg("YouTube: id yok"),
        id => Ok(id),
    }
}

/// Geçici hata mı? Google art arda eklemede ara sıra 409 ve 5xx verir; yeni
/// açılan liste de ilk anda bulunamayabilir.
fn passing(m: &str) -> bool {
    ["YouTube 409", "YouTube 5", "(playlistNotFound)"].iter().any(|k| m.contains(k))
}

/// Tek video ekler. Silinmiş video hata değildir: `false`.
pub fn add(list: &str, video: &str) -> Result<bool, Stop> {
    let body = json!({"snippet": {"playlistId": list, "resourceId": {"kind": "youtube#video", "videoId": video}}});
    let mut tries = 0;
    loop {
        match call("POST", "playlistItems?part=snippet", Some(body.clone())) {
            Ok(_) => return Ok(true),
            Err(Stop::Msg(m)) if m.contains("(videoNotFound)") => {
                warn!("video eklenemedi: {m}");
                return Ok(false);
            }
            Err(Stop::Msg(m)) if tries < 3 && passing(&m) => {
                tries += 1;
                warn!("YouTube yeniden deneniyor: {m}");
                std::thread::sleep(std::time::Duration::from_secs(tries));
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ağ ve bağlı hesap ister; günlük 100 aramadan birini harcar.
    #[test]
    #[ignore]
    fn canli_resmi_arama() {
        let r = search("tarkan dudu").unwrap();
        assert!(r.iter().any(|t| t.title.to_lowercase().contains("dudu")), "{r:?}");
    }

    #[test]
    fn oge_cozulur() {
        let v = json!({"snippet": {"title": "Dudu", "videoOwnerChannelTitle": "Tarkan - Topic", "resourceId": {"videoId": "abc"}}});
        let t = parse_item(&v).unwrap();
        assert_eq!((t.title.as_str(), t.artist().as_str(), t.id.as_str()), ("Dudu", "Tarkan", "abc"));
        let f = parse_found(&json!({"id": {"videoId": "v"}, "snippet": {"title": "Rock &amp; Roll It&#39;s", "channelTitle": "A - Topic"}})).unwrap();
        assert_eq!((f.title.as_str(), f.artist().as_str()), ("Rock & Roll It's", "A"));
        assert!(parse_item(&json!({"snippet": {"title": "Deleted video", "resourceId": {"videoId": "x"}}})).is_none());
    }
}
