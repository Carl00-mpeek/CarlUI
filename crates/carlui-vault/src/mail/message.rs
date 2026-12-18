//! Gmail iletisini çözme.

use super::*;

pub(super) fn header<'a>(payload: &'a serde_json::Value, name: &str) -> &'a str {
    payload
        .get("headers")
        .and_then(|h| h.as_array())
        .and_then(|a| a.iter().find(|h| h.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(name))))
        .and_then(|h| h.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

pub(super) fn collect(part: &serde_json::Value, plain: &mut String, html: &mut String, depth: u32) {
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
    // Düz metin kısmı bazen yalnızca "HTML görüntüle" der; kod HTML'dedir.
    let code = find_code(subject, &text).or_else(|| find_code(subject, &html_text(&html)))?;
    let at_ms = v.get("internalDate").and_then(|d| d.as_str()).and_then(|d| d.parse().ok()).unwrap_or(0);
    Some(Found { code, from: from.chars().take(80).collect(), domain: sender_domain(from), at_ms })
}
