//! Spotify hesabını bağlama: Authorization Code + PKCE (RFC 7636), istemci
//! sırrı yok. Tarayıcı `REDIRECT`'e döner; o adreste tek seferlik bir dinleyici
//! kodu alır. Yenileme anahtarı `store`'da DPAPI ile şifreli durur, erişim
//! anahtarı yalnızca bellekte.

use crate::{store, Error};
use carlui_dl::http;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Spotify panosunda kayıtlı olması gereken dönüş adresi ("localhost" değil).
pub const REDIRECT: &str = "http://127.0.0.1:43821/callback";
const BIND: &str = "127.0.0.1:43821";
const AUTH_URL: &str = "https://accounts.spotify.com/authorize";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const SCOPE: &str = "user-read-playback-state user-modify-playback-state playlist-read-private playlist-read-collaborative user-library-read user-library-modify playlist-modify-public playlist-modify-private";
/// Tarayıcıda onay için beklenen en uzun süre.
const CONNECT_WAIT: Duration = Duration::from_secs(180);
const FORM: &str = "Content-Type: application/x-www-form-urlencoded";

/// Bellekteki erişim anahtarı, geçerlilik sonu ve onu veren kayıtlı (şifreli)
/// yenileme anahtarı. Kayıt değişirse (başka süreçte bağlantı kesildi ya da
/// başka hesap bağlandı) bellekteki anahtar kullanılmaz.
static TOKEN: Mutex<Option<(String, Instant, String)>> = Mutex::new(None);
/// Aynı anda tek yenileme: Spotify yenileme anahtarını döndürüp eskisini geçersiz kılabilir.
static REFRESHING: Mutex<()> = Mutex::new(());

/// Form / sorgu kodlaması.
pub fn enc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Spotify istemci kimliği: 32 onaltılık karakter (biraz esnek tutulur).
pub fn valid_client_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then_some(out)
}

/// Tek bağlanma denemesinin rastgele değerleri (RFC 7636).
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

pub fn pkce() -> Option<Pkce> {
    let mut v = [0u8; 32];
    let mut s = [0u8; 16];
    getrandom::getrandom(&mut v).ok()?;
    getrandom::getrandom(&mut s).ok()?;
    let verifier = store::b64(&v, store::URL);
    let challenge = store::b64(&sha256(verifier.as_bytes())?, store::URL);
    Some(Pkce { verifier, challenge, state: store::b64(&s, store::URL) })
}

fn auth_url(client_id: &str, p: &Pkce) -> String {
    format!(
        "{AUTH_URL}?client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge_method=S256&code_challenge={}&state={}",
        enc(client_id),
        enc(REDIRECT),
        enc(SCOPE),
        p.challenge,
        p.state
    )
}

/// Sorgu dizgisinden bir değer (yüzde kodlaması çözülür).
fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| {
            let b = v.as_bytes();
            let mut out = Vec::with_capacity(b.len());
            let mut i = 0;
            while i < b.len() {
                match b[i] {
                    b'+' => out.push(b' '),
                    b'%' if i + 2 < b.len() => match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                        Some(x) => {
                            out.push(x);
                            i += 2;
                        }
                        None => out.push(b'%'),
                    },
                    c => out.push(c),
                }
                i += 1;
            }
            String::from_utf8_lossy(&out).into_owned()
        })
    })
}

fn page(service: &str, ok: bool) -> String {
    let msg = if ok {
        format!("{service} bağlandı. Bu sekmeyi kapatabilirsin.<br>{service} is connected. You can close this tab.")
    } else {
        format!("{service} bağlanamadı. CarlUI'ye dön.<br>{service} couldn't be connected. Go back to CarlUI.")
    };
    format!("<!doctype html><meta charset=utf-8><title>CarlUI</title><body style=\"font:16px Segoe UI,sans-serif;background:#16131c;color:#eee;display:grid;place-items:center;height:90vh\"><div><h2>CarlUI · {service}</h2><p>{msg}</p></div>")
}

fn answer(mut s: TcpStream, service: &str, ok: bool) {
    let p = page(service, ok);
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{p}", p.len());
    let _ = s.flush();
}

fn auth_err(m: impl Into<String>) -> Error {
    Error::Auth(m.into())
}

/// Tarayıcının dönüşünü bekler; onay kodunu döner. `service` sayfada ve
/// hatada görünen addır (Playlist Aktarıcı Google için de kullanır).
pub fn wait_code(l: &TcpListener, service: &str, state: &str, cancel: &AtomicBool) -> Result<String, Error> {
    l.set_nonblocking(true).map_err(|e| auth_err(e.to_string()))?;
    let end = Instant::now() + CONNECT_WAIT;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(auth_err(t!("Vazgeçildi.", "Cancelled.")));
        }
        if Instant::now() > end {
            return Err(auth_err(t!("Tarayıcıda onay gelmedi; süre doldu.", "No approval arrived from the browser; timed out.")));
        }
        let mut s = match l.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(e) => return Err(auth_err(e.to_string())),
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = vec![0u8; 8192];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
        let target = req.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("").to_string();
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        if path != "/callback" {
            let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        if query_value(query, "state").as_deref() != Some(state) {
            answer(s, service, false);
            continue; // başka sekmeden gelen istek: asıl dönüşü beklemeye devam
        }
        if let Some(err) = query_value(query, "error") {
            answer(s, service, false);
            return Err(auth_err(if err == "access_denied" { t!(format!("{service}'da izin verilmedi."), format!("Permission wasn't granted on {service}.")) } else { format!("{service}: {err}") }));
        }
        let Some(code) = query_value(query, "code").filter(|c| !c.is_empty()) else {
            answer(s, service, false);
            continue;
        };
        answer(s, service, true);
        return Ok(code);
    }
}

fn token_error(status: u32, v: &serde_json::Value) -> Error {
    let code = v.get("error").and_then(|e| e.as_str()).unwrap_or("");
    let desc: String = v.get("error_description").and_then(|d| d.as_str()).unwrap_or("").chars().take(200).collect();
    if code == "invalid_grant" || code == "invalid_client" || status == 401 {
        return auth_err(t!(
            "Spotify bağlantısının süresi doldu ya da geri alındı. Ayarlar → Arama ve pano'dan yeniden bağla.",
            "The Spotify connection expired or was revoked. Reconnect it in Settings → Search and clipboard."
        ));
    }
    Error::Api(status, format!("{code} {desc}").trim().to_string())
}

/// Belirteç ucuna form gönderir; başarılıysa JSON gövdeyi döner.
fn token_post(form: &str) -> Result<serde_json::Value, Error> {
    let r = http::request("POST", TOKEN_URL, FORM, form.as_bytes()).map_err(|f| Error::Net(f.text()))?;
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
    if !r.ok() {
        return Err(token_error(r.status, &v));
    }
    Ok(v)
}

/// Yanıttaki erişim anahtarını belleğe, (varsa) yeni yenileme anahtarını diske yazar.
fn take(v: &serde_json::Value, s: &mut store::Saved) -> Result<String, Error> {
    let access = v.get("access_token").and_then(|t| t.as_str()).unwrap_or("").to_string();
    if access.is_empty() {
        return Err(Error::Api(200, "access_token yok".into()));
    }
    if let Some(r) = v.get("refresh_token").and_then(|t| t.as_str()).filter(|r| !r.is_empty()) {
        if !store::set_refresh(s, r) || !store::save(s) {
            return Err(auth_err(t!("Spotify anahtarı kaydedilemedi.", "Couldn't save the Spotify token.")));
        }
    }
    let secs = v.get("expires_in").and_then(|e| e.as_u64()).unwrap_or(3600).clamp(60, 3600);
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((access.clone(), Instant::now() + Duration::from_secs(secs - 30), s.refresh.clone()));
    Ok(access)
}

/// Spotify'da onay ister (tarayıcı `open` ile açılır), anahtarları kaydeder.
/// Engelleyici: arka plan iş parçacığından çağrılmalı.
pub fn connect(client_id: &str, open: impl FnOnce(&str), cancel: &AtomicBool) -> Result<(), Error> {
    let client_id = client_id.trim();
    if !valid_client_id(client_id) {
        return Err(auth_err(t!("İstemci kimliği geçersiz görünüyor (32 harf/rakam olmalı).", "The Client ID looks invalid (it should be 32 letters/digits).")));
    }
    let l = TcpListener::bind(BIND).map_err(|e| {
        auth_err(t!(format!("43821 numaralı kapı kullanımda; başka bir bağlantı denemesi açık olabilir ({e})."), format!("Port 43821 is in use; another connection attempt may be open ({e}).")))
    })?;
    let p = pkce().ok_or_else(|| auth_err("rastgele sayı üretilemedi"))?;
    open(&auth_url(client_id, &p));
    let code = wait_code(&l, "Spotify", &p.state, cancel)?;
    drop(l);
    let form = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
        enc(&code),
        enc(REDIRECT),
        enc(client_id),
        p.verifier
    );
    let v = token_post(&form).map_err(|e| match e {
        // İlk bağlanmada "yeniden bağla" demek anlamsız: asıl nedeni göster.
        Error::Auth(_) => auth_err(t!("Spotify kodu kabul etmedi; İstemci kimliğini ve dönüş adresini denetle.", "Spotify rejected the code; check the Client ID and the redirect URI.")),
        e => e,
    })?;
    if v.get("refresh_token").and_then(|t| t.as_str()).is_none_or(|r| r.is_empty()) {
        return Err(auth_err(t!("Spotify yenileme anahtarı vermedi.", "Spotify didn't return a refresh token.")));
    }
    let mut s = store::load();
    s.client_id = client_id.to_string();
    take(&v, &mut s)?;
    crate::api::forget();
    info!("Spotify bağlandı");
    Ok(())
}

/// Geçerli erişim anahtarı; süresi dolduysa yenileme anahtarıyla yenilenir.
pub fn access() -> Result<String, Error> {
    let fresh = |saved: &str| {
        TOKEN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(_, until, tag)| Instant::now() < *until && !tag.is_empty() && tag == saved)
            .map(|(t, ..)| t.clone())
    };
    // Dosya her seferinde okunur (küçük): ayarlardan bağlantı kesilince
    // başlatıcıdaki eski anahtar hemen geçersiz sayılır.
    if let Some(t) = fresh(&store::load().refresh) {
        return Ok(t);
    }
    let _g = REFRESHING.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = store::load();
    if let Some(t) = fresh(&s.refresh) {
        return Ok(t); // başka iş parçacığı az önce yeniledi
    }
    let Some(refresh) = store::refresh_token(&s) else {
        return Err(Error::NotConnected);
    };
    if !valid_client_id(&s.client_id) {
        return Err(Error::NotConnected);
    }
    let form = format!("grant_type=refresh_token&refresh_token={}&client_id={}", enc(&refresh), enc(&s.client_id));
    let v = token_post(&form)?;
    take(&v, &mut s)
}

/// Bellekteki erişim anahtarını atar (401 sonrası ya da bağlantı kesilince).
pub fn forget() {
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_ve_adres() {
        let p = pkce().unwrap();
        assert_eq!(p.verifier.len(), 43);
        assert_eq!(p.challenge.len(), 43);
        assert!(!p.challenge.contains(['+', '/', '=']));
        let u = auth_url("0123456789abcdef0123456789abcdef", &p);
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A43821%2Fcallback"));
        assert!(u.contains("scope=user-read-playback-state%20user-modify-playback-state%20playlist-read-private%20playlist-read-collaborative%20user-library-read%20user-library-modify"));
        assert!(u.contains("code_challenge_method=S256"));
    }

    #[test]
    fn sha256_bilinen_deger() {
        // RFC 7636 Ek B
        let c = store::b64(&sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(), store::URL);
        assert_eq!(c, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    /// Ağ ister: `cargo test -p carlui-spotify -- --ignored`.
    #[test]
    #[ignore]
    fn canli_belirtec_ucu_hata_doner() {
        let r = http::request("POST", TOKEN_URL, FORM, b"grant_type=refresh_token&refresh_token=x&client_id=0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(r.status, 400, "{}", r.text());
        let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert!(matches!(token_error(r.status, &v), Error::Auth(_)), "{v}");
    }

    #[test]
    fn sorgu_ve_kimlik() {
        assert_eq!(query_value("code=AQ%2Bx_y&state=s", "code").as_deref(), Some("AQ+x_y"));
        assert_eq!(query_value("a=1", "code"), None);
        assert!(valid_client_id("0123456789abcdef0123456789abcdef"));
        assert!(!valid_client_id("abc"));
        assert!(!valid_client_id("0123456789abcdef 0123456789abcdef"));
    }
}
