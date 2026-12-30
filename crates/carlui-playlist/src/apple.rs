//! Apple Music. Herkese açık listeler music.apple.com sayfasından, arama
//! iTunes Search API'den anahtarsız yapılır. Hesaba yazmak Apple Music API
//! ister: kullanıcının ücretli Apple Developer üyeliğindeki MusicKit anahtarı
//! (.p8) ile imzalanan belirteç ve tarayıcıda alınan kullanıcı belirteci.

use crate::{
    accounts,
    model::{List, ListRef, Service, Track},
    net::{get, list_at, msg, num_at, page, script, send, str_at, Stop},
};
use carlui_spotify::oauth::{b64, b64_decode, enc, pkce, seal, unseal, URL};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const API: &str = "https://api.music.apple.com/v1";
/// iTunes Search dakikada yaklaşık 20 istek kabul eder.
const SEARCH_GAP: Duration = Duration::from_millis(3100);
const CONNECT_WAIT: Duration = Duration::from_secs(300);

// ---- Anahtarsız ----

/// `https://music.apple.com/tr/playlist/ad/pl.xxx`
pub fn read_page(url: &str) -> Result<List, Stop> {
    let (html, _) = page(url)?;
    let list = script(&html, "serialized-server-data").map(|v| parse_page(&v)).unwrap_or_default();
    if list.tracks.is_empty() {
        return msg(t!("Apple Music listesi okunamadı. Listenin profilinde herkese açık olması gerekir.", "Couldn't read the Apple Music playlist. It must be public on the owner's profile."));
    }
    Ok(list)
}

fn parse_page(v: &Value) -> List {
    let mut l = List::default();
    for s in list_at(v, "/data/0/data/sections") {
        match str_at(s, "/itemKind").as_str() {
            "containerDetailHeaderLockup" => l.name = str_at(s, "/items/0/title"),
            "trackLockup" => l.tracks.extend(list_at(s, "/items").iter().filter_map(|i| {
                let title = str_at(i, "/title");
                (!title.is_empty()).then(|| Track {
                    title,
                    artists: vec![str_at(i, "/artistName")],
                    album: str_at(i, "/tertiaryLinks/0/title"),
                    secs: (num_at(i, "/duration") / 1000) as u32,
                    id: str_at(i, "/contentDescriptor/identifiers/storeAdamID"),
                    link: str_at(i, "/contentDescriptor/url"),
                    ..Default::default()
                })
            })),
            _ => {}
        }
    }
    l
}

fn country() -> String {
    let s = accounts::load().apple.store;
    if s.len() == 2 {
        return s;
    }
    let mut b = [0u16; 16];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultGeoName(&mut b) };
    let g = String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]).to_lowercase();
    if g.len() == 2 && g.bytes().all(|c| c.is_ascii_lowercase()) {
        g
    } else {
        "us".into()
    }
}

/// iTunes Search; dakikalık sınırı aşmamak için aralıklı.
pub fn search(query: &str) -> Result<Vec<Track>, Stop> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rest) = last.and_then(|t| SEARCH_GAP.checked_sub(t.elapsed())) {
            std::thread::sleep(rest);
        }
        *last = Some(Instant::now());
    }
    let v = get(&format!("https://itunes.apple.com/search?entity=song&limit=15&country={}&term={}", country(), enc(query)), "")?;
    Ok(list_at(&v, "/results")
        .iter()
        .map(|r| Track {
            title: str_at(r, "/trackName"),
            artists: vec![str_at(r, "/artistName")],
            album: str_at(r, "/collectionName"),
            secs: (num_at(r, "/trackTimeMillis") / 1000) as u32,
            id: str_at(r, "/trackId"),
            link: str_at(r, "/trackViewUrl"),
            ..Default::default()
        })
        .filter(|t| !t.id.is_empty() && !t.title.is_empty())
        .collect())
}

// ---- Apple Music API ----

pub fn connected() -> bool {
    !accounts::load().apple.user.is_empty()
}

pub fn disconnect() {
    let mut a = accounts::load();
    a.apple.user.clear();
    accounts::save(&a);
}

/// .p8 (PKCS#8 PEM) içindeki P-256 anahtarı: X, Y, d (32'şer bayt).
fn p8_key(pem: &str) -> Option<[u8; 96]> {
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).flat_map(|l| l.chars()).filter(|c| !c.is_whitespace()).collect();
    let der = b64_decode(&body)?;
    let find = |pat: &[u8]| der.windows(pat.len()).position(|w| w == pat).map(|i| i + pat.len());
    // ECPrivateKey: SEQUENCE { INTEGER 1, OCTET STRING(32) d, [1] BIT STRING 04||X||Y }
    let d = find(&[0x02, 0x01, 0x01, 0x04, 0x20])?;
    let q = find(&[0x03, 0x42, 0x00, 0x04])?;
    let mut out = [0u8; 96];
    out[..64].copy_from_slice(der.get(q..q + 64)?);
    out[64..].copy_from_slice(der.get(d..d + 32)?);
    Some(out)
}

fn sign(key: &[u8; 96], data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::*;
    let mut blob = Vec::with_capacity(104);
    blob.extend_from_slice(&BCRYPT_ECDSA_PRIVATE_P256_MAGIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(key);
    let mut hash = [0u8; 32];
    let mut sig = vec![0u8; 64];
    let mut n = 0u32;
    unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash).ok().ok()?;
        let mut h = BCRYPT_KEY_HANDLE::default();
        BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPRIVATE_BLOB, &mut h, &blob, 0).ok().ok()?;
        let r = BCryptSignHash(h, None, &hash, Some(&mut sig), &mut n, BCRYPT_FLAGS(0)).ok();
        let _ = BCryptDestroyKey(h);
        r.ok()?;
    }
    (n == 64).then_some(sig)
}

/// Bir saatlik geliştirici belirteci (ES256 JWT).
fn developer_token(team: &str, key_id: &str, p8: &str) -> Option<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let part = |v: Value| b64(v.to_string().as_bytes(), URL);
    let head = format!("{}.{}", part(json!({"alg": "ES256", "kid": key_id})), part(json!({"iss": team, "iat": now, "exp": now + 3600})));
    let sig = sign(&p8_key(p8)?, head.as_bytes())?;
    Some(format!("{head}.{}", b64(&sig, URL)))
}

fn headers() -> Result<String, Stop> {
    let a = accounts::load().apple;
    let (Some(key), Some(user)) = (unseal(&a.key), unseal(&a.user)) else {
        return Err(Stop::Account(t!("Apple Music hesabı bağlı değil.", "No Apple Music account is connected.").into()));
    };
    match developer_token(&a.team, &a.key_id, &key) {
        Some(t) => Ok(format!("Authorization: Bearer {t}\r\nMusic-User-Token: {user}\r\nContent-Type: application/json")),
        None => msg(t!("Apple anahtarı okunamadı.", "Couldn't read the Apple key.")),
    }
}

fn call(method: &str, path: &str, body: Option<Value>) -> Result<Value, Stop> {
    let data = body.map(|b| b.to_string()).unwrap_or_default();
    let (status, v) = send(method, &format!("{API}{path}"), &headers()?, data.as_bytes())?;
    match status {
        200..=299 => Ok(v),
        401 | 403 => Err(Stop::Account(t!("Apple Music bağlantısı reddedildi. Anahtarı ve aboneliği denetleyip yeniden bağla.", "Apple Music rejected the connection. Check the key and subscription, then reconnect.").into())),
        s => msg(format!("Apple Music {s}: {}", str_at(&v, "/errors/0/title"))),
    }
}

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>CarlUI</title><body style="font:16px Segoe UI,sans-serif;background:#16131c;color:#eee;display:grid;place-items:center;height:90vh"><div style="text-align:center"><h2>CarlUI · Apple Music</h2><p id=m>Apple hesabınla izin ver.<br>Allow access with your Apple account.</p><button id=b style="font:inherit;padding:10px 22px;border:0;border-radius:8px;background:#fa2d48;color:#fff" disabled>Apple Music</button></div>
<script src="https://js-cdn.music.apple.com/musickit/v3/musickit.js"></script>
<script>
const m=document.getElementById('m'),b=document.getElementById('b');
(async()=>{try{const k=await MusicKit.configure({developerToken:'%TOKEN%',app:{name:'CarlUI',build:'1'}});b.disabled=false;
b.onclick=async()=>{try{const t=await k.authorize();const r=await fetch('/token?state=%STATE%',{method:'POST',body:t});m.textContent=r.ok?'Bağlandı, sekmeyi kapatabilirsin. / Connected, you can close this tab.':'Hata / Error'}catch(e){m.textContent=String(e)}}}catch(e){m.textContent=String(e)}})();
</script>"#;

/// Tarayıcıda Apple izin sayfasını açar, kullanıcı belirtecini bekler.
pub fn connect(team: &str, key_id: &str, p8: Option<&str>, open: impl FnOnce(&str), cancel: &AtomicBool) -> Result<(), Stop> {
    let mut a = accounts::load();
    let key = match p8 {
        Some(k) => k.to_string(),
        None => unseal(&a.apple.key).unwrap_or_default(),
    };
    let ok = |s: &str| s.len() == 10 && s.bytes().all(|b| b.is_ascii_alphanumeric());
    let (team, key_id) = (team.trim(), key_id.trim());
    if !ok(team) || !ok(key_id) {
        return msg(t!("Team ID ve Key ID 10 karakter olmalı.", "The Team ID and Key ID must be 10 characters."));
    }
    let Some(dev) = developer_token(team, key_id, &key) else {
        return msg(t!("Bu .p8 anahtarı okunamadı.", "Couldn't read this .p8 key."));
    };
    let state = pkce().ok_or_else(|| Stop::Msg("state".into()))?.state;
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| Stop::Msg(e.to_string()))?;
    let port = l.local_addr().map_err(|e| Stop::Msg(e.to_string()))?.port();
    let html = PAGE.replace("%TOKEN%", &dev).replace("%STATE%", &state);
    open(&format!("http://127.0.0.1:{port}/?state={state}"));
    let user = wait_token(&l, &state, &html, cancel)?;
    a.apple = accounts::Apple { team: team.into(), key_id: key_id.into(), key: seal(&key).unwrap_or_default(), user: seal(&user).unwrap_or_default(), store: String::new() };
    if a.apple.key.is_empty() || a.apple.user.is_empty() || !accounts::save(&a) {
        return msg(t!("Bağlantı kaydedilemedi.", "Couldn't save the connection."));
    }
    let store = str_at(&call("GET", "/me/storefront", None).inspect_err(|_| disconnect())?, "/data/0/id");
    a.apple.store = store;
    accounts::save(&a);
    info!("Apple Music bağlandı");
    Ok(())
}

fn wait_token(l: &TcpListener, state: &str, html: &str, cancel: &AtomicBool) -> Result<String, Stop> {
    l.set_nonblocking(true).map_err(|e| Stop::Msg(e.to_string()))?;
    let end = Instant::now() + CONNECT_WAIT;
    while Instant::now() < end {
        if cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        let Ok((mut s, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(120));
            continue;
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut req = Vec::new();
        let mut buf = [0u8; 4096];
        while req.len() < 32 * 1024 {
            let n = s.read(&mut buf).unwrap_or(0);
            req.extend_from_slice(&buf[..n]);
            if n == 0 || complete(&req) {
                break;
            }
        }
        let text = String::from_utf8_lossy(&req).into_owned();
        let line = text.lines().next().unwrap_or("").to_string();
        let mine = line.contains(&format!("?state={state} "));
        let mut answer = |code: &str, body: &str| {
            let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}", body.len());
        };
        if mine && line.starts_with("GET / ") || mine && line.starts_with("GET /?") {
            answer("200 OK", html);
        } else if mine && line.starts_with("POST /token?") {
            let t = text.split_once("\r\n\r\n").map(|x| x.1.trim().to_string()).unwrap_or_default();
            if t.len() > 20 && t.bytes().all(|b| b.is_ascii_graphic()) {
                answer("200 OK", "ok");
                return Ok(t);
            }
            answer("400 Bad Request", "");
        } else {
            answer("404 Not Found", "");
        }
    }
    msg(t!("Tarayıcıda onay gelmedi; süre doldu.", "No approval arrived from the browser; timed out."))
}

/// Başlıklar ve `Content-Length` kadar gövde geldi mi?
fn complete(req: &[u8]) -> bool {
    let t = String::from_utf8_lossy(req);
    let Some((head, body)) = t.split_once("\r\n\r\n") else { return false };
    let len = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0);
    body.len() >= len
}

fn parse_song(d: &Value) -> Option<Track> {
    let title = str_at(d, "/attributes/name");
    // Kitaplık şarkısında katalog numarası çalma bilgisindedir.
    let id = [str_at(d, "/attributes/playParams/catalogId"), str_at(d, "/id")].into_iter().find(|s| !s.is_empty())?;
    (!title.is_empty()).then(|| Track {
        title,
        artists: vec![str_at(d, "/attributes/artistName")],
        album: str_at(d, "/attributes/albumName"),
        secs: (num_at(d, "/attributes/durationInMillis") / 1000) as u32,
        isrc: str_at(d, "/attributes/isrc"),
        link: str_at(d, "/attributes/url"),
        id,
    })
}

pub fn lists() -> Result<Vec<ListRef>, Stop> {
    let mut out = Vec::new();
    let mut path = "/me/library/playlists?limit=100".to_string();
    for _ in 0..50 {
        let v = call("GET", &path, None)?;
        out.extend(list_at(&v, "/data").iter().map(|p| ListRef {
            service: Service::Apple,
            id: str_at(p, "/id"),
            name: str_at(p, "/attributes/name"),
            count: None,
            own: p.pointer("/attributes/canEdit").and_then(Value::as_bool).unwrap_or(false),
        }));
        match str_at(&v, "/next").strip_prefix("/v1") {
            Some(n) => path = format!("{n}&limit=100"),
            None => break,
        }
    }
    Ok(out)
}

pub fn read(id: &str, name: &str, on: &mut dyn FnMut(usize) -> bool) -> Result<List, Stop> {
    let mut l = List { name: name.into(), ..Default::default() };
    let mut path = format!("/me/library/playlists/{}/tracks?limit=100", enc(id));
    for _ in 0..110 {
        let v = match call("GET", &path, None) {
            // Boş kitaplık listesinin şarkıları 404 döner.
            Err(Stop::Msg(m)) if m.starts_with("Apple Music 404") => break,
            r => r?,
        };
        l.tracks.extend(list_at(&v, "/data").iter().filter_map(parse_song));
        if !on(l.tracks.len()) {
            return Err(Stop::Cancelled);
        }
        match str_at(&v, "/next").strip_prefix("/v1") {
            Some(n) => path = format!("{n}&limit=100"),
            None => break,
        }
    }
    Ok(l)
}

/// Katalogda arama: önce ISRC, yoksa metin.
pub fn find(t: &Track, query: &str) -> Result<Vec<Track>, Stop> {
    let c = country();
    if !t.isrc.is_empty() {
        let v = call("GET", &format!("/catalog/{c}/songs?filter[isrc]={}", enc(&t.isrc)), None)?;
        let hit: Vec<Track> = list_at(&v, "/data").iter().filter_map(parse_song).collect();
        if !hit.is_empty() {
            return Ok(hit);
        }
    }
    let v = call("GET", &format!("/catalog/{c}/search?types=songs&limit=15&term={}", enc(query)), None)?;
    Ok(list_at(&v, "/results/songs/data").iter().filter_map(parse_song).collect())
}

fn data(ids: &[String]) -> Value {
    json!({ "data": ids.iter().map(|i| json!({"id": i, "type": "songs"})).collect::<Vec<_>>() })
}

pub fn create(name: &str) -> Result<String, Stop> {
    match str_at(&call("POST", "/me/library/playlists", Some(json!({"attributes": {"name": name}})))?, "/data/0/id") {
        id if id.is_empty() => msg("Apple Music: id yok"),
        id => Ok(id),
    }
}

pub fn add(list: &str, ids: &[String]) -> Result<(), Stop> {
    call("POST", &format!("/me/library/playlists/{}/tracks", enc(list)), Some(data(ids))).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use carlui_spotify::oauth::STD;
    use windows::Win32::Security::Cryptography::*;

    #[test]
    fn sayfa_cozulur() {
        let v = json!({"data": [{"data": {"sections": [
            {"itemKind": "containerDetailHeaderLockup", "items": [{"title": "Liste"}]},
            {"itemKind": "trackLockup", "items": [{"title": "A", "artistName": "B", "duration": 200500, "tertiaryLinks": [{"title": "C"}], "contentDescriptor": {"url": "u", "identifiers": {"storeAdamID": "9"}}}]}
        ]}}]});
        let l = parse_page(&v);
        assert_eq!((l.name.as_str(), l.tracks[0].secs, l.tracks[0].id.as_str(), l.tracks[0].album.as_str()), ("Liste", 200, "9", "C"));
        assert!(parse_page(&Value::Null).tracks.is_empty());
    }

    /// Üretilen anahtar .p8 biçimine konur, imza açık anahtarla doğrulanır.
    #[test]
    fn belirtec_imzasi_dogrulanir() {
        unsafe {
            let mut h = BCRYPT_KEY_HANDLE::default();
            BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut h, 256, 0).ok().unwrap();
            BCryptFinalizeKeyPair(h, 0).ok().unwrap();
            let mut blob = [0u8; 104];
            let mut n = 0u32;
            BCryptExportKey(h, None, BCRYPT_ECCPRIVATE_BLOB, Some(&mut blob), &mut n, 0).ok().unwrap();
            let (xy, d) = (&blob[8..72], &blob[72..104]);
            let mut der = vec![0x30, 0x6b, 0x02, 0x01, 0x01, 0x04, 0x20];
            der.extend_from_slice(d);
            der.extend_from_slice(&[0xa1, 0x44, 0x03, 0x42, 0x00, 0x04]);
            der.extend_from_slice(xy);
            let pem = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", b64(&der, STD));
            let t = developer_token("TEAM123456", "KEY1234567", &pem).unwrap();
            let (head, sig) = t.rsplit_once('.').unwrap();
            assert_eq!(sig.len(), 86);
            let sig = b64_decode(&sig.replace('-', "+").replace('_', "/")).unwrap();
            let mut hash = [0u8; 32];
            BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, head.as_bytes(), &mut hash).ok().unwrap();
            assert!(BCryptVerifySignature(h, None, &hash, &sig, BCRYPT_FLAGS(0)).is_ok());
            let _ = BCryptDestroyKey(h);
        }
        assert!(developer_token("T", "K", "çöp").is_none());
    }

    #[test]
    fn istek_tamamlandi_mi() {
        assert!(!complete(b"POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nabc"));
        assert!(complete(b"POST / HTTP/1.1\r\ncontent-length: 3\r\n\r\nabc"));
        assert!(complete(b"GET / HTTP/1.1\r\n\r\n"));
    }
}
