//! Testler için yerel HTTP sunucusu. Yol, davranışı seçer:
//! - `/r/<boyut>`    parça verir (ETag "v1")
//! - `/n/<boyut>`    Range'i yok sayar, hep 200
//! - `/lie/<boyut>`  0-0 için 206, diğer parçalar için 200 (yalancı sunucu)
//! - `/busy/<boyut>` aynı anda 2'den çok parça isteğine 503
//! - `/cap8/<boyut>` aynı anda 8.den çok parça isteğine 503
//! - `/chg/<boyut>`  ilk istekte ETag "v1", sonrakilerde "v2"
//! - `/slow/<boyut>` parça verir, yavaş yazar
//! - `/gate/<boyut>` dosya yerine onay sayfası (formu `/r/<boyut>`'a gider)
//! - `/page/…`       dosya yerine formsuz sayfa
//! - `/cgate/<boyut>` onay sayfası çerez verir; `/cr/<boyut>` çerezsiz yine sayfa
//! - `/nc/<boyut>`   çerez gelirse sayfa, gelmezse dosya (Drive oturum çerezi gibi)
//! - diğerleri 404

#![allow(dead_code)]

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

/// Konumdaki bayt: tekrar etmeyen desen (kayan parça hemen fark edilir).
pub fn byte(i: u64) -> u8 {
    ((i * 31 + i / 7 + i / 65_537) % 251) as u8
}

pub fn body(size: u64) -> Vec<u8> {
    (0..size).map(byte).collect()
}

/// `/gate/<boyut>`: Drive gibi onay sayfası, formu `/r/<boyut>`'a gider.
/// `/cgate/<boyut>`: onay sayfası `dl_ok=1` çerezini verir, formu `/cr/<boyut>`'a
/// gider; `/cr/` o çerez yoksa dosya yerine yine (çerezsiz) sayfayı döndürür.
/// `/page/…`: formsuz sayfa (giriş sayfası gibi). Dönüş: (sayfa, çerez verilsin mi).
fn gate_page(path: &str, cookie: bool, jar: bool) -> Option<(String, bool)> {
    let form = |to: &str| format!(r#"<html><form id="download-form" action="{to}" method="get"><input type="hidden" name="confirm" value="t"></form></html>"#);
    if let Some(size) = path.strip_prefix("/gate/") {
        return Some((form(&format!("/r/{size}")), false));
    }
    if let Some(size) = path.strip_prefix("/cgate/") {
        return Some((form(&format!("/cr/{size}")), true));
    }
    if let Some(size) = path.strip_prefix("/cr/").filter(|_| !cookie) {
        return Some((form(&format!("/cr/{size}")), false));
    }
    if path.starts_with("/nc/") && jar {
        return Some(("<html>Virüs taraması yapılamıyor</html>".to_string(), false));
    }
    path.starts_with("/page/").then(|| ("<html>Oturum açın</html>".to_string(), false))
}

#[derive(Default)]
struct Shared {
    active: AtomicUsize,
    counts: Mutex<HashMap<String, usize>>,
}

/// Sunucuyu başlatır; dönüş "http://127.0.0.1:PORT".
pub fn start() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let shared = Arc::new(Shared::default());
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let _ = serve(s, &shared);
            });
        }
    });
    addr
}

fn serve(mut s: TcpStream, sh: &Shared) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut range = None;
    let mut cookie = false;
    let mut jar = false;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("range:") {
            range = Some(v.trim().to_string());
        }
        jar |= h.to_ascii_lowercase().starts_with("cookie:");
        if h.to_ascii_lowercase().starts_with("cookie:") && h.contains("dl_ok=1") {
            cookie = true;
        }
    }
    let path = path.split('?').next().unwrap_or("/").to_string();
    if let Some((page, set)) = gate_page(&path, cookie, jar) {
        let set = if set { "Set-Cookie: dl_ok=1; Path=/\r\n" } else { "" };
        return s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n{set}Content-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
    }
    let mut parts = path.trim_start_matches('/').split('/');
    let (mode, size) = (parts.next().unwrap_or(""), parts.next().and_then(|v| v.parse::<u64>().ok()));
    let Some(size) = size.filter(|_| ["r", "n", "lie", "busy", "cap8", "chg", "slow", "cr", "nc"].contains(&mode)) else {
        return s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    let n = {
        let mut c = sh.counts.lock().unwrap();
        let e = c.entry(path.clone()).or_default();
        *e += 1;
        *e
    };
    let etag = if mode == "chg" && n > 1 { "\"v2\"" } else { "\"v1\"" };
    let parsed = range.as_deref().and_then(|v| {
        let (a, b) = v.strip_prefix("bytes=")?.split_once('-')?;
        let a: u64 = a.parse().ok()?;
        let b: u64 = if b.is_empty() { size - 1 } else { b.parse::<u64>().ok()?.min(size - 1) };
        Some((a, b))
    });
    let honour = match (mode, parsed) {
        ("n", _) | (_, None) => None,
        ("lie", Some((a, b))) if !(a == 0 && b == 0) => None,
        (_, p) => p,
    };
    let cap = match mode { "busy" => 2, "cap8" => 8, _ => usize::MAX };
    if cap < usize::MAX && honour.is_some() && honour != Some((0, 0)) && sh.active.load(Ordering::SeqCst) >= cap {
        return s.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    sh.active.fetch_add(1, Ordering::SeqCst);
    if mode == "cap8" {
        // Bağlantılar üst üste binsin diye yanıt biraz bekletilir.
        std::thread::sleep(Duration::from_millis(150));
    }
    let res = (|| {
        let (from, to, head) = match honour {
            Some((a, b)) => (a, b + 1, format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{size}\r\nContent-Length: {}\r\n", b + 1 - a)),
            None => (0, size, format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n")),
        };
        s.write_all(format!("{head}ETag: {etag}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n").as_bytes())?;
        let mut at = from;
        while at < to {
            let end = (at + 64 * 1024).min(to);
            let chunk: Vec<u8> = (at..end).map(byte).collect();
            s.write_all(&chunk)?;
            at = end;
            if mode == "slow" || mode == "cap8" {
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        s.flush()
    })();
    sh.active.fetch_sub(1, Ordering::SeqCst);
    res
}
