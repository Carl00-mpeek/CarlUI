//! Google ile bağlanma (PKCE, 127.0.0.1 dönüşü).

use super::*;

/// PKCE (RFC 7636) ve `state`.
pub struct Pkce {
    pub verifier: Zeroizing<String>,
    pub challenge: String,
    pub state: String,
}

pub fn pkce() -> Option<Pkce> {
    use sha2::{Digest, Sha256};
    let mut v = Zeroizing::new([0u8; 32]);
    let mut s = [0u8; 16];
    getrandom::getrandom(&mut v[..]).ok()?;
    getrandom::getrandom(&mut s).ok()?;
    let verifier = Zeroizing::new(crate::passkey::b64(&v[..]));
    let challenge = crate::passkey::b64(&Sha256::digest(verifier.as_bytes()));
    Some(Pkce { verifier, challenge, state: crate::passkey::b64(&s) })
}

pub fn auth_url(client_id: &str, redirect: &str, p: &Pkce) -> String {
    format!(
        "{AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=select_account%20consent",
        enc(client_id),
        enc(redirect),
        enc(SCOPE),
        p.challenge,
        p.state
    )
}

/// Sorgu dizgisinden bir değer (yüzde kodlaması çözülür).
pub fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| {
            let b = v.as_bytes();
            let mut out = Vec::with_capacity(b.len());
            let mut i = 0;
            while i < b.len() {
                match b[i] {
                    b'+' => out.push(b' '),
                    b'%' if i + 2 < b.len() => {
                        match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                            Ok(x) => {
                                out.push(x);
                                i += 2;
                            }
                            Err(_) => out.push(b'%'),
                        }
                    }
                    c => out.push(c),
                }
                i += 1;
            }
            String::from_utf8_lossy(&out).into_owned()
        })
    })
}

pub(super) const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>Carl Vault</title><body style=\"font:16px Segoe UI,sans-serif;background:#16131c;color:#eee;display:grid;place-items:center;height:90vh\"><div><h2>Carl Vault</h2><p>Gmail bağlandı. Bu sekmeyi kapatabilirsin.<br>Gmail is connected. You can close this tab.</p></div>";
pub(super) const PAGE_FAIL: &str = "<!doctype html><meta charset=utf-8><title>Carl Vault</title><body style=\"font:16px Segoe UI,sans-serif;background:#16131c;color:#eee;display:grid;place-items:center;height:90vh\"><div><h2>Carl Vault</h2><p>Gmail bağlanamadı. Carl Vault'a dön.<br>Gmail couldn't be connected. Go back to Carl Vault.</p></div>";

pub(super) fn answer(mut s: TcpStream, page: &str) {
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{page}", page.len());
    let _ = s.flush();
}

/// Tarayıcının dönüşünü bekler; onay kodunu döner.
pub(super) fn wait_code(l: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<Zeroizing<String>> {
    l.set_nonblocking(true).map_err(|e| other(e.to_string()))?;
    let end = Instant::now() + CONNECT_WAIT;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(other(carlui_core::t!("Vazgeçildi.", "Cancelled.")));
        }
        if Instant::now() > end {
            return Err(other(carlui_core::t!("Tarayıcıda onay gelmedi; süre doldu.", "No approval arrived from the browser; timed out.")));
        }
        let mut s = match l.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(e) => return Err(other(e.to_string())),
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = Zeroizing::new(vec![0u8; 8192]);
        let n = s.read(&mut buf[..]).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
        let target = req.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("").to_string();
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        if !target.starts_with("/?") && target != "/" {
            let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        if query_value(query, "state").as_deref() != Some(state) {
            answer(s, PAGE_FAIL);
            continue; // başka bir sekmeden gelen istek: asıl dönüşü beklemeye devam
        }
        if let Some(err) = query_value(query, "error") {
            answer(s, PAGE_FAIL);
            let msg = if err == "access_denied" { carlui_core::t!("Google'da izin verilmedi.", "Permission wasn't granted in Google.").to_string() } else { format!("Google: {err}") };
            return Err(other(msg));
        }
        let Some(code) = query_value(query, "code").filter(|c| !c.is_empty()) else {
            answer(s, PAGE_FAIL);
            continue;
        };
        answer(s, PAGE_OK);
        return Ok(Zeroizing::new(code));
    }
}

/// Google'da onay ister (tarayıcı `open` ile açılır), yenileme anahtarını ve
/// hesap adresini alır. Arka plan iş parçacığından çağrılmalı.
pub fn connect(client_id: &str, client_secret: &str, open: impl FnOnce(&str), cancel: &AtomicBool) -> Result<Link> {
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| other(e.to_string()))?;
    let port = l.local_addr().map_err(|e| other(e.to_string()))?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let p = pkce().ok_or_else(|| other("rastgele sayı üretilemedi"))?;
    open(&auth_url(client_id, &redirect, &p));
    let code = wait_code(&l, &p.state, cancel)?;
    drop(l);
    let data = Zeroizing::new(format!(
        "code={}&client_id={}&client_secret={}&redirect_uri={}&grant_type=authorization_code&code_verifier={}",
        enc(&code),
        enc(client_id),
        enc(client_secret),
        enc(&redirect),
        p.verifier.as_str()
    ));
    let (status, body) = curl(TOKEN_URL, None, Some(&data))?;
    let v = json(&body);
    if status != 200 {
        return Err(match api_error(status, &v) {
            Error::Relink(m) | Error::Other(m) => Error::Other(m),
        });
    }
    let access = Zeroizing::new(v.get("access_token").and_then(|t| t.as_str()).unwrap_or("").to_string());
    let refresh = v.get("refresh_token").and_then(|t| t.as_str()).unwrap_or("").to_string();
    if refresh.is_empty() || access.is_empty() {
        return Err(other(carlui_core::t!(
            "Google yenileme anahtarı vermedi. myaccount.google.com/permissions'tan bu uygulamanın erişimini kaldırıp yeniden dene.",
            "Google didn't return a refresh token. Remove this app's access at myaccount.google.com/permissions and try again."
        )));
    }
    let (status, body) = curl(&format!("{API}/profile"), Some(&access), None)?;
    let pv = json(&body);
    if status != 200 {
        return Err(api_error(status, &pv));
    }
    let email = pv.get("emailAddress").and_then(|e| e.as_str()).unwrap_or("").to_string();
    Ok(Link { client_id: client_id.to_string(), client_secret: client_secret.to_string(), refresh_token: refresh, email })
}
