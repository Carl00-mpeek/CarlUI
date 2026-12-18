//! E-posta kodları (Gmail). Sorun: birçok site girişte e-postaya tek
//! kullanımlık kod yollar; kullanıcı Gmail'i açıp kodu kopyalamak zorunda
//! kalır. Çözüm: kasa kullanıcının izniyle Gmail'i yalnızca okuma yetkisiyle
//! (`gmail.readonly`) sorar, son dakikalarda gelen postalardan kodu çıkarır;
//! tarayıcı eklentisi kod kutusunun yanında "Vault: 123456" düğmesi gösterir,
//! kod ancak kullanıcı basınca yazılır.
//!
//! - Bağlantı: Google OAuth (masaüstü istemcisi, PKCE, `127.0.0.1` dönüşü).
//!   İstemci kimliğini kullanıcı kendi Google Cloud projesinde oluşturur;
//!   yenileme anahtarı kasanın içinde, ana anahtarla mühürlü durur
//!   (`Vault::set_mail_link`). Kasa kilitliyken hiçbir istek atılmaz.
//! - Ağ: Windows'un `curl.exe`'si (bkz. `leak`). Anahtarlar ve gövde komut
//!   satırına değil standart girdiye (`-K -`) yazılır; başka süreçler komut
//!   satırını okuyabilir.
//! - Yalnızca son `MAX_AGE_MS` içindeki postalar listelenir; posta içeriği
//!   diske yazılmaz, yalnızca bulunan kod bellekte kısa süre tutulur.
//!
//! Dosyalar:
//! - `find`: Posta metninden tek kullanımlık kodu bulma
//! - `domains`: Gönderen ve site alan adlarının karşılaştırılması
//! - `message`: Gmail iletisini çözme
//! - `net`: curl.exe ile istek, adres kodlama ve hata metinleri
//! - `oauth`: Google ile bağlanma (PKCE, 127.0.0.1 dönüşü)

use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

mod domains;
mod find;
mod message;
mod net;
mod oauth;
pub use domains::*;
pub use find::*;
pub use message::*;
pub use net::*;
pub use oauth::*;

pub const SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
/// En eski posta: bundan önce gelen kodlar aranmaz.
pub const MAX_AGE_MS: i64 = 15 * 60 * 1000;
/// Tarayıcıda onay için beklenen en uzun süre.
const CONNECT_WAIT: Duration = Duration::from_secs(300);
const NO_WINDOW: u32 = 0x0800_0000;
const MAX_BODY: usize = 4 * 1024 * 1024;
/// Kod ararken okunan en uzun metin (karakter).
const MAX_TEXT: usize = 60_000;

/// Kasada mühürlü duran Gmail bağlantısı.
#[derive(Serialize, Deserialize, Clone, Default, Zeroize, ZeroizeOnDrop, PartialEq)]
pub struct Link {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    /// Bağlı hesabın adresi (yalnızca göstermek için).
    pub email: String,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Link({})", self.email)
    }
}

/// Google Cloud'un indirttiği `client_secret_….json` dosyasından istemci
/// kimliği ve sırrı (`installed` ya da `web` altında).
pub fn client_from_json(text: &str) -> Option<(String, Zeroizing<String>)> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    let c = v.get("installed").or_else(|| v.get("web"))?;
    let id = c.get("client_id")?.as_str()?.trim();
    let secret = c.get("client_secret")?.as_str()?.trim();
    (id.ends_with(".apps.googleusercontent.com") && !id.contains(char::is_whitespace) && !secret.is_empty()).then(|| (id.to_string(), Zeroizing::new(secret.to_string())))
}

/// Postada bulunan kod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub code: String,
    /// "Ad <adres>" başlığı (kısaltılmış).
    pub from: String,
    /// Gönderen adresin alan adı (küçük harf).
    pub domain: String,
    /// Gmail'in alış zamanı (Unix ms).
    pub at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Google bağlantıyı geri çekti ya da süresi doldu; yeniden bağlanmalı.
    Relink(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Relink(m) | Error::Other(m) => f.write_str(m),
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

fn other(m: impl Into<String>) -> Error {
    Error::Other(m.into())
}

/// Bellekteki kısa ömürlü erişim anahtarı.
pub struct Session {
    token: Zeroizing<String>,
    until: Instant,
}

/// Geçerli erişim anahtarı; gerekirse yenileme anahtarıyla yenilenir.
pub fn access(link: &Link, s: &mut Option<Session>) -> Result<Zeroizing<String>> {
    if let Some(x) = s.as_ref().filter(|x| Instant::now() < x.until) {
        return Ok(x.token.clone());
    }
    let data = Zeroizing::new(format!(
        "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
        enc(&link.client_id),
        enc(&link.client_secret),
        enc(&link.refresh_token)
    ));
    let (status, body) = curl(TOKEN_URL, None, Some(&data))?;
    let v = json(&body);
    if status != 200 {
        return Err(api_error(status, &v));
    }
    let token = Zeroizing::new(v.get("access_token").and_then(|t| t.as_str()).unwrap_or("").to_string());
    if token.is_empty() {
        return Err(other("Google: access_token yok"));
    }
    let secs = v.get("expires_in").and_then(|e| e.as_u64()).unwrap_or(3600).clamp(60, 3600);
    *s = Some(Session { token: token.clone(), until: Instant::now() + Duration::from_secs(secs - 30) });
    Ok(token)
}

/// Google'daki izni geri alır (bağlantı kaldırılınca; hata yok sayılır).
pub fn revoke(refresh_token: &str) {
    let data = Zeroizing::new(format!("token={}", enc(refresh_token)));
    let _ = curl("https://oauth2.googleapis.com/revoke", None, Some(&data));
}

/// `since_ms`'ten sonra gelen iletilerin kimlikleri (en yeni önce).
pub fn list(token: &str, since_ms: i64) -> Result<Vec<String>> {
    let q = format!("after:{}", (since_ms / 1000).max(0));
    let url = format!("{API}/messages?maxResults=10&q={}", enc(&q));
    let (status, body) = curl(&url, Some(token), None)?;
    let v = json(&body);
    if status != 200 {
        return Err(api_error(status, &v));
    }
    Ok(v.get("messages")
        .and_then(|m| m.as_array())
        .map(|a| a.iter().filter_map(|m| m.get("id").and_then(|i| i.as_str())).filter(|i| i.len() <= 64 && i.bytes().all(|b| b.is_ascii_alphanumeric())).map(String::from).collect())
        .unwrap_or_default())
}

/// Tek iletiyi okur; kod varsa döner.
pub fn read(token: &str, id: &str) -> Result<Option<Found>> {
    let url = format!("{API}/messages/{id}?format=full&fields=internalDate,payload");
    let (status, body) = curl(&url, Some(token), None)?;
    let v = json(&body);
    if status != 200 {
        return Err(api_error(status, &v));
    }
    Ok(parse_message(&v))
}

#[cfg(test)]
mod tests;
