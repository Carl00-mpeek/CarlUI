//! curl.exe ile istek, adres kodlama ve hata metinleri.

use super::*;

pub(super) fn system32(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

/// curl yapılandırma dosyası için tırnaklı değer.
pub(super) fn quoted(s: &str) -> String {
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
pub(super) fn curl(url: &str, bearer: Option<&str>, data: Option<&str>) -> Result<(u16, Vec<u8>)> {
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

pub(super) fn json(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap_or_default()
}

pub(super) fn api_error(status: u16, v: &serde_json::Value) -> Error {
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
