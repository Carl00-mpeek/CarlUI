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

// --- Kodu bulma --------------------------------------------------------------

/// Kodun yakınında geçen sözcükler (küçük harf).
const KEYWORDS: &[&str] = &[
    "code", "kod", "otp", "doğrulama", "dogrulama", "verification", "verify", "one-time", "one time", "tek kullanımlık", "şifre", "sifre", "passcode", "password", "pin", "güvenlik", "security",
    "onay", "confirm", "giriş", "login", "log in", "sign-in", "sign in", "authentication", "2fa", "parola",
];
/// Bu sözcüklerden hemen sonra gelen sayı kod değildir (sipariş, telefon…).
const NOT_BEFORE: &[&str] = &["order", "sipariş", "siparis", "invoice", "fatura", "ref", "tel", "phone", "telefon", "no:", "no.", "#", "tutar", "amount", "total", "toplam"];
/// Anahtar sözcükten en çok bu kadar uzaktaki aday sayılır.
const NEAR: usize = 90;

struct Cand {
    start: usize,
    end: usize,
    value: String,
    alnum: bool,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

fn candidates(ch: &[char]) -> Vec<Cand> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < ch.len() {
        if !is_word(ch[i]) || (i > 0 && is_word(ch[i - 1])) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < ch.len() && is_word(ch[j]) {
            j += 1;
        }
        let word: String = ch[i..j].iter().collect();
        if word.chars().all(|c| c.is_ascii_digit()) {
            // "123 456" ya da "123-456": 3–4 haneli gruplar birleşir.
            let mut value = word.clone();
            let mut end = j;
            if (3..=4).contains(&word.len()) {
                loop {
                    let sep = end < ch.len() && (ch[end] == ' ' || ch[end] == '-');
                    if !sep {
                        break;
                    }
                    let mut k = end + 1;
                    while k < ch.len() && ch[k].is_ascii_digit() {
                        k += 1;
                    }
                    let group = k - end - 1;
                    let boundary = k >= ch.len() || !is_word(ch[k]);
                    if !(3..=4).contains(&group) || !boundary || value.len() + group > 8 {
                        break;
                    }
                    value.extend(&ch[end + 1..k]);
                    end = k;
                }
            }
            if (4..=8).contains(&value.len()) {
                out.push(Cand { start: i, end, value, alnum: false });
            }
        } else if (5..=8).contains(&word.chars().count())
            && word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && word.chars().any(|c| c.is_ascii_digit())
            && word.chars().any(|c| c.is_ascii_uppercase())
        {
            out.push(Cand { start: i, end: j, value: word, alnum: true });
        }
        i = j;
    }
    out
}

/// Adayı içeren boşluksuz parça (adres, e-posta, sorgu…) mu.
fn in_link(ch: &[char], s: usize, e: usize) -> bool {
    let mut a = s;
    while a > 0 && !ch[a - 1].is_whitespace() {
        a -= 1;
    }
    let mut b = e;
    while b < ch.len() && !ch[b].is_whitespace() {
        b += 1;
    }
    let seg: String = ch[a..b].iter().collect::<String>().to_lowercase();
    seg.contains("http") || seg.contains("www.") || seg.contains('@') || seg.contains('/') || seg.contains('=') || seg.contains(".com")
}

/// Başlık ve gövdeden en olası tek kullanımlık kod.
pub fn find_code(subject: &str, body: &str) -> Option<String> {
    let text: String = format!("{subject}\n\n{body}").chars().take(MAX_TEXT).collect();
    let ch: Vec<char> = text.chars().collect();
    // Konumlar korunsun diye karakter karakter küçültülür.
    let low: Vec<char> = ch.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let subject_len = subject.chars().count();
    let low_s: String = low.iter().collect();
    // Anahtar sözcüklerin karakter konumları.
    let mut keys: Vec<(usize, usize)> = Vec::new();
    for k in KEYWORDS {
        for (byte, _) in low_s.match_indices(k) {
            let s = low_s[..byte].chars().count();
            keys.push((s, s + k.chars().count()));
        }
    }
    if keys.is_empty() {
        return None;
    }
    let subject_has_key = keys.iter().any(|(s, _)| *s < subject_len);
    let mut best: Option<(i64, usize, String)> = None;
    for c in candidates(&ch) {
        let (s, e) = (c.start, c.end);
        let before = |n: usize| (s >= n).then(|| ch[s - n]);
        let after = |n: usize| ch.get(e + n - 1).copied();
        // Tarih, saat, fiyat parçası: "28.11.2026", "10:30", "1.250,00".
        let joined = |a: Option<char>, b: Option<char>| a.is_some_and(|c| ".,/:".contains(c)) && b.is_some_and(|c| c.is_ascii_digit());
        if joined(before(1), before(2)) || joined(after(1), after(2)) {
            continue;
        }
        if before(1).is_some_and(|c| "#+$€₺£%".contains(c)) || after(1).is_some_and(|c| "%€₺$£".contains(c)) {
            continue;
        }
        if in_link(&ch, s, e) {
            continue;
        }
        let dist = keys
            .iter()
            .map(|&(ks, ke)| {
                if ke <= s {
                    s - ke
                } else if ks >= e {
                    ks - e
                } else {
                    usize::MAX // aday sözcüğün içinde
                }
            })
            .min()
            .unwrap_or(usize::MAX);
        let in_subject = s < subject_len;
        if dist > NEAR && !(in_subject && subject_has_key) {
            continue;
        }
        let mut score = 100 - dist.min(NEAR) as i64;
        if in_subject && subject_has_key {
            score += 25;
        }
        if c.value.len() == 6 {
            score += 10;
        }
        if c.alnum {
            score -= 10;
            if dist > 40 {
                continue;
            }
        }
        if !c.alnum && c.value.len() == 4 && c.value.parse::<u32>().is_ok_and(|y| (1900..=2099).contains(&y)) {
            score -= 45;
        }
        let lead: String = low[s.saturating_sub(14)..s].iter().collect();
        if NOT_BEFORE.iter().any(|w| lead.contains(w)) {
            continue;
        }
        if best.as_ref().is_none_or(|(b, at, _)| score > *b || (score == *b && s < *at)) {
            best = Some((score, s, c.value));
        }
    }
    best.filter(|(score, _, _)| *score > 0).map(|(_, _, v)| v)
}

/// HTML'den düz metin: stil/betik atılır, etiketler boşluk olur, varlıklar çözülür.
pub fn html_text(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let b = html.as_bytes();
    while i < b.len() {
        if b[i] == b'<' {
            for tag in ["style", "script", "head"] {
                if low[i + 1..].starts_with(tag) {
                    let close = format!("</{tag}");
                    if let Some(p) = low[i..].find(&close) {
                        i += p;
                    }
                    break;
                }
            }
            match low[i..].find('>') {
                Some(p) => i += p + 1,
                None => break,
            }
            out.push(' ');
            continue;
        }
        if b[i] == b'&' {
            if let Some(p) = html[i..].find(';').filter(|p| *p <= 10) {
                let ent = &html[i + 1..i + p];
                let c = match ent {
                    "nbsp" => Some(' '),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                    _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(c) = c {
                    out.push(c);
                    i += p + 1;
                    continue;
                }
            }
        }
        let c = html[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

// --- Alan adları ---------------------------------------------------------------

/// "Ad <kisi@posta.site.com>" → "posta.site.com".
pub fn sender_domain(from: &str) -> String {
    let addr = match (from.rfind('<'), from.rfind('>')) {
        (Some(a), Some(b)) if a < b => &from[a + 1..b],
        _ => from,
    };
    addr.rsplit('@').next().unwrap_or("").trim().trim_end_matches('.').to_ascii_lowercase()
}

/// Kayıt edilebilir alan adına yakın kök: "accounts.site.com.tr" → "site.com.tr".
pub fn base_domain(host: &str) -> String {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() <= 2 {
        return parts.join(".");
    }
    let n = parts.len();
    let second = parts[n - 2];
    let take = if parts[n - 1].len() == 2 && ["co", "com", "org", "net", "gov", "edu", "ac", "gen", "web", "bel", "k12"].contains(&second) { 3 } else { 2 };
    parts[n - take..].join(".")
}

/// Sayfa adresinin sunucusu ("https://a.b.com/x" → "a.b.com").
pub fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let hostport = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = hostport.rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("").to_ascii_lowercase()
}

/// Gönderen bu masaüstü uygulamasının sitesinden mi (`steam` ↔
/// "steampowered.com", `epicgameslauncher` ↔ "epicgames.com"). Uzantı hariç
/// bir parça anahtarla başlamalı ya da anahtar onunla başlamalı; kısa
/// parçalar (4 harften az) yalnızca birebir eşleşir.
pub fn app_site(sender: &str, key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    let host = sender.trim().trim_end_matches('.').to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    if key.is_empty() || labels.len() < 2 {
        return false;
    }
    labels[..labels.len() - 1].iter().any(|l| *l == key || (l.len() >= 4 && key.len() >= 4 && (l.starts_with(key.as_str()) || key.starts_with(l))))
}

/// Gönderen sayfanın sitesinden mi.
pub fn same_site(sender: &str, page_url: &str) -> bool {
    let (a, b) = (base_domain(sender), base_domain(&url_host(page_url)));
    !a.is_empty() && a == b
}

// --- Gmail iletisi -------------------------------------------------------------

fn header<'a>(payload: &'a serde_json::Value, name: &str) -> &'a str {
    payload
        .get("headers")
        .and_then(|h| h.as_array())
        .and_then(|a| a.iter().find(|h| h.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(name))))
        .and_then(|h| h.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn collect(part: &serde_json::Value, plain: &mut String, html: &mut String, depth: u32) {
    if depth > 8 || plain.len() + html.len() > MAX_BODY {
        return;
    }
    let mime = part.get("mimeType").and_then(|m| m.as_str()).unwrap_or("").to_ascii_lowercase();
    if let Some(data) = part.get("body").and_then(|b| b.get("data")).and_then(|d| d.as_str()) {
        if let Some(bytes) = crate::passkey::unb64(data) {
            let s = String::from_utf8_lossy(&bytes);
            if mime == "text/plain" {
                plain.push_str(&s);
                plain.push('\n');
            } else if mime == "text/html" {
                html.push_str(&s);
                html.push('\n');
            }
        }
    }
    if let Some(parts) = part.get("parts").and_then(|p| p.as_array()) {
        for p in parts {
            collect(p, plain, html, depth + 1);
        }
    }
}

/// Gmail `messages.get` (format=full) yanıtından kod.
pub fn parse_message(v: &serde_json::Value) -> Option<Found> {
    let payload = v.get("payload")?;
    let subject = header(payload, "Subject");
    let from = header(payload, "From");
    let (mut plain, mut html) = (String::new(), String::new());
    collect(payload, &mut plain, &mut html, 0);
    // Bazı siteler (ör. Roblox) "düz metin" kısmına da etiket koyar: "<b>074316</b>".
    let text = if plain.trim().is_empty() { html_text(&html) } else if plain.contains("</") || plain.contains("<br") { html_text(&plain) } else { plain };
    let code = find_code(subject, &text)?;
    let at_ms = v.get("internalDate").and_then(|d| d.as_str()).and_then(|d| d.parse().ok()).unwrap_or(0);
    Some(Found { code, from: from.chars().take(80).collect(), domain: sender_domain(from), at_ms })
}

// --- Ağ ------------------------------------------------------------------------

fn system32(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

/// curl yapılandırma dosyası için tırnaklı değer.
fn quoted(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\r' | '\n' => {}
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Form kodlaması (application/x-www-form-urlencoded, adres sorgusu).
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

/// Tek HTTPS isteği; `data` verilirse POST. (durum kodu, gövde).
fn curl(url: &str, bearer: Option<&str>, data: Option<&str>) -> Result<(u16, Vec<u8>)> {
    let mut cfg = Zeroizing::new(format!("url = {}\n", quoted(url)));
    if let Some(t) = bearer {
        cfg.push_str(&format!("header = {}\n", quoted(&format!("Authorization: Bearer {t}"))));
    }
    if let Some(d) = data {
        cfg.push_str(&format!("data = {}\n", quoted(d)));
    }
    let mut child = Command::new(system32("curl.exe"))
        // -q en başta: kullanıcının .curlrc'si okunmaz.
        .args(["-q", "--silent", "--show-error", "--proto", "=https", "--max-redirs", "0", "--max-time", "20", "--user-agent", "CarlUI-Vault", "--write-out", "\\n%{http_code}", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| other(format!("curl.exe: {e}")))?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(cfg.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| other(format!("curl.exe: {e}")))?;
    let mut body = out.stdout;
    if body.len() > MAX_BODY {
        return Err(other(carlui_core::t!("Yanıt çok büyük.", "The response is too large.")));
    }
    let nl = body.iter().rposition(|&b| b == b'\n');
    let status: u16 = nl.and_then(|p| std::str::from_utf8(&body[p + 1..]).ok()).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    if status == 0 {
        let why = String::from_utf8_lossy(&out.stderr).trim().chars().take(160).collect::<String>();
        return Err(other(carlui_core::t!(format!("Google'a ulaşılamadı ({why})."), format!("Couldn't reach Google ({why})."))));
    }
    body.truncate(nl.unwrap_or(0));
    Ok((status, body))
}

fn json(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap_or_default()
}

fn api_error(status: u16, v: &serde_json::Value) -> Error {
    let code = v.get("error").and_then(|e| e.as_str()).unwrap_or("");
    let desc = v
        .get("error_description")
        .and_then(|d| d.as_str())
        .or_else(|| v.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()))
        .unwrap_or("")
        .chars()
        .take(200)
        .collect::<String>();
    if code == "invalid_grant" || status == 401 {
        return Error::Relink(carlui_core::t!("Gmail bağlantısının süresi doldu ya da geri alındı. Güvenlik sayfasından yeniden bağla.", "The Gmail connection expired or was revoked. Reconnect it on the Security page.").into());
    }
    other(carlui_core::t!(format!("Google {status} döndü: {code} {desc}"), format!("Google returned {status}: {code} {desc}")).trim().to_string())
}

// --- OAuth ---------------------------------------------------------------------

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

const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>Carl Vault</title><body style=\"font:16px Segoe UI,sans-serif;background:#16131c;color:#eee;display:grid;place-items:center;height:90vh\"><div><h2>Carl Vault</h2><p>Gmail bağlandı. Bu sekmeyi kapatabilirsin.<br>Gmail is connected. You can close this tab.</p></div>";
const PAGE_FAIL: &str = "<!doctype html><meta charset=utf-8><title>Carl Vault</title><body style=\"font:16px Segoe UI,sans-serif;background:#16131c;color:#eee;display:grid;place-items:center;height:90vh\"><div><h2>Carl Vault</h2><p>Gmail bağlanamadı. Carl Vault'a dön.<br>Gmail couldn't be connected. Go back to Carl Vault.</p></div>";

fn answer(mut s: TcpStream, page: &str) {
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{page}", page.len());
    let _ = s.flush();
}

/// Tarayıcının dönüşünü bekler; onay kodunu döner.
fn wait_code(l: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<Zeroizing<String>> {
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
mod tests {
    use super::*;

    #[test]
    fn turkce_ve_ingilizce() {
        assert_eq!(find_code("Doğrulama kodunuz", "Merhaba,\n\nDoğrulama kodunuz: 4821. Kodu kimseyle paylaşmayın.").as_deref(), Some("4821"));
        assert_eq!(find_code("Your verification code", "Your verification code is 482913").as_deref(), Some("482913"));
        assert_eq!(find_code("", "Giriş kodun:739204").as_deref(), Some("739204"));
    }

    #[test]
    fn roblox() {
        let body = "Merhaba,

Tek Kullanımlık Roblox Kodun: 074316. Giriş yapmak için bu kodu giriş ekranına gir. Bu kodun süresi 15 dakika sonra dolacak.

Bu kodu kimseyle paylaşma.

Giriş talebinin geldiği yer: Konya, Konya, Türkiye.";
        assert_eq!(find_code("Roblox Tek Kullanımlık Kodun", body).as_deref(), Some("074316"));
        // Roblox'un "düz metin" kısmı etiketli gelir; "</b>" bağlantı sanılmamalı.
        let tagged = "Merhaba,<br><br>Tek Kullanımlık Roblox Kodun: <b>047133</b>. Giriş yapmak için bu kodu giriş ekranına gir.<br><br>Giriş talebinin geldiği yer: Konya.";
        assert_eq!(find_code("", tagged), None);
        assert_eq!(find_code("", &html_text(tagged)).as_deref(), Some("047133"));
    }

    #[test]
    fn google_ve_steam() {
        assert_eq!(find_code("G-123456 is your Google verification code", "").as_deref(), Some("123456"));
        assert_eq!(find_code("Your Steam account: Access from new computer", "Here is the Steam Guard code you need to login to account carl:\n\nF4K2Q\n\nThis email was generated").as_deref(), Some("F4K2Q"));
    }

    #[test]
    fn tarih_siparis_yil_elenir() {
        let body = "Sipariş No: 20261128\nTarih: 28.11.2026 10:30\nTutar 1.250,00 ₺\n\nGüvenlik kodunuz 639105\n\n© 2026 Örnek A.Ş.";
        assert_eq!(find_code("Hesabına giriş", body).as_deref(), Some("639105"));
        assert_eq!(find_code("Copyright 2026", "Your code: 5531").as_deref(), Some("5531"));
        assert_eq!(find_code("Order 123456 confirmation", "Thanks for your order. Track it at https://shop.example.com/o?id=998877").as_deref(), None);
    }

    #[test]
    fn kod_yoksa_bos() {
        assert_eq!(find_code("Haftanın fırsatları", "2026 yılının en iyi 50 ürünü burada!"), None);
        assert_eq!(find_code("", ""), None);
        assert_eq!(find_code("Reset your password", "Click https://x.com/reset?t=123456 to reset."), None);
    }

    #[test]
    fn gruplu_kod_birlesir() {
        assert_eq!(find_code("", "Your one-time code is 123 456").as_deref(), Some("123456"));
        assert_eq!(find_code("", "OTP: 4821-7730").as_deref(), Some("48217730"));
    }

    #[test]
    fn html_govde() {
        let h = "<html><head><style>.a{color:#123456}</style></head><body><p>Doğrulama&nbsp;kodu:</p><div><b>&#56;12345</b></div></body></html>";
        let t = html_text(h);
        assert!(!t.contains("color"), "{t}");
        assert_eq!(find_code("Kod", &t).as_deref(), Some("812345"));
    }

    #[test]
    fn ileti_ayristirilir() {
        let body = crate::passkey::b64("Your login code is 902114".as_bytes());
        let v = serde_json::json!({
            "internalDate": "1764331200000",
            "payload": { "mimeType": "multipart/alternative", "headers": [{"name": "Subject", "value": "Sign in"}, {"name": "From", "value": "Örnek <no-reply@accounts.example.com>"}],
                "parts": [{ "mimeType": "text/plain", "body": { "data": body } }] }
        });
        let f = parse_message(&v).unwrap();
        assert_eq!(f.code, "902114");
        assert_eq!(f.domain, "accounts.example.com");
        assert_eq!(f.at_ms, 1764331200000);
    }

    #[test]
    fn alan_adlari() {
        assert_eq!(base_domain("accounts.example.com"), "example.com");
        assert_eq!(base_domain("giris.ornek.com.tr"), "ornek.com.tr");
        assert_eq!(url_host("https://user@login.example.com:8443/a?b"), "login.example.com");
        assert!(same_site("mail.example.com", "https://www.example.com/login"));
        assert!(!same_site("example.org", "https://example.com/"));
        assert!(app_site("steampowered.com", "steam"));
        assert!(app_site("noreply.epicgames.com", "epicgameslauncher"));
        assert!(app_site("discord.com", "discord"));
        assert!(!app_site("steam.evil", "discord"));
        assert!(!app_site("com", "com"), "tek parça");
        assert!(!app_site("ea.com", "eadesktop"), "kısa parça birebir olmalı");
        assert!(!app_site("example.com", ""));
    }

    #[test]
    fn oauth_adresi_ve_sorgu() {
        let p = pkce().unwrap();
        assert_eq!(p.challenge.len(), 43);
        let u = auth_url("abc.apps.googleusercontent.com", "http://127.0.0.1:5000", &p);
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A5000"));
        assert!(u.contains("gmail.readonly"));
        assert_eq!(query_value("state=x&code=4%2F0Ab_c%20d", "code").as_deref(), Some("4/0Ab_c d"));
        assert_eq!(query_value("code=1%", "code").as_deref(), Some("1%"));
        assert_eq!(quoted("a\"b\\c\n"), "\"a\\\"b\\\\c\"");
        assert!(u.contains("prompt=select_account%20consent"));
    }

    #[test]
    fn istemci_json_dosyasi() {
        let j = r#"{"installed":{"client_id":"12-ab.apps.googleusercontent.com","project_id":"p","client_secret":"GOCSPX-x","redirect_uris":["http://localhost"]}}"#;
        let (id, s) = client_from_json(j).unwrap();
        assert_eq!((id.as_str(), s.as_str()), ("12-ab.apps.googleusercontent.com", "GOCSPX-x"));
        assert!(client_from_json(r#"{"web":{"client_id":"1.apps.googleusercontent.com","client_secret":"y"}}"#).is_some());
        assert!(client_from_json(r#"{"installed":{"client_id":"başka","client_secret":"y"}}"#).is_none());
        assert!(client_from_json(r#"{"installed":{"client_id":"1.apps.googleusercontent.com"}}"#).is_none());
        assert!(client_from_json("12-ab.apps.googleusercontent.com").is_none());
    }
}
