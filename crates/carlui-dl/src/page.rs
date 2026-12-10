//! Dosya yerine web sayfası gelirse ne yapılacağı. Google Drive büyük
//! dosyada (taranamayan) önce "Yine de indir" onay sayfası gönderir; tarayıcı
//! bunu kullanıcıya gösterir, biz ise dosya sanıp `.rar` adıyla kaydediyorduk.
//! Sayfadaki indirme formu (ya da eski bağlantı) izlenir; izlenemiyorsa
//! indirme sayfayı kaydetmek yerine başarısız olur.

/// Yanıt dosya değil, tarayıcıda gösterilecek bir sayfa mı?
/// `attachment` ya da `.htm(l)` adresi gerçek bir HTML dosyası demektir.
pub fn is_page(content_type: Option<&str>, disposition: Option<&str>, url: &str) -> bool {
    let ct = content_type.unwrap_or("").trim().to_ascii_lowercase();
    if !(ct.starts_with("text/html") || ct.starts_with("application/xhtml")) {
        return false;
    }
    if disposition.is_some_and(|d| d.to_ascii_lowercase().contains("attachment")) {
        return false;
    }
    let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    !(path.ends_with(".htm") || path.ends_with(".html") || path.ends_with(".xhtml"))
}

/// Kullanıcıya gösterilen hata; `refused` bununla tanır.
pub fn message() -> String {
    t!("sunucu dosya yerine bir web sayfası gönderdi (giriş ya da onay sayfası)", "the server sent a web page instead of the file (sign-in or confirmation page)").into()
}

/// Hata, dosya yerine sayfa gelmesinden mi?
pub fn refused(err: &str) -> bool {
    err == message()
}

/// Onay sayfasındaki asıl indirme adresi: `id="download-form"` formu (GET,
/// gizli alanlarıyla) ya da `id="uc-download-link"` bağlantısı.
pub fn next(html: &str, base: &str) -> Option<String> {
    form(html, base).or_else(|| link(html, base))
}

fn form(html: &str, base: &str) -> Option<String> {
    let start = html.find("id=\"download-form\"").and_then(|i| html[..i].rfind("<form"))?;
    let end = html[start..].find("</form>").map(|e| start + e).unwrap_or(html.len());
    let tag_end = html[start..end].find('>')? + start;
    let tag = &html[start..tag_end];
    if attr(tag, "method").is_some_and(|m| !m.eq_ignore_ascii_case("get")) {
        return None;
    }
    let action = crate::http::resolve(base, &attr(tag, "action").unwrap_or_else(|| base.split('?').next().unwrap_or(base).to_string()));
    let mut query = Vec::new();
    let mut rest = &html[tag_end..end];
    while let Some(i) = rest.find("<input") {
        let close = rest[i..].find('>').map(|e| i + e).unwrap_or(rest.len());
        let input = &rest[i..close];
        if attr(input, "type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")) {
            if let Some(name) = attr(input, "name") {
                query.push(format!("{}={}", encode(&name), encode(&attr(input, "value").unwrap_or_default())));
            }
        }
        rest = &rest[close..];
    }
    if query.is_empty() {
        return None;
    }
    let sep = if action.contains('?') { '&' } else { '?' };
    Some(format!("{action}{sep}{}", query.join("&")))
}

fn link(html: &str, base: &str) -> Option<String> {
    let i = html.find("id=\"uc-download-link\"")?;
    let open = html[..i].rfind('<')?;
    let close = html[i..].find('>')? + i;
    let href = attr(&html[open..close], "href")?;
    Some(crate::http::resolve(base, &href))
}

/// Etiketteki `ad="değer"` (ya da tek tırnaklı); HTML kaçışları çözülür.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name).map(|i| from + i) {
        from = i + name.len();
        let before_ok = i == 0 || lower.as_bytes()[i - 1].is_ascii_whitespace();
        let after = lower[from..].trim_start();
        if !before_ok || !after.starts_with('=') {
            continue;
        }
        let v = tag[tag.len() - after.len() + 1..].trim_start();
        let q = v.chars().next()?;
        let value = if q == '"' || q == '\'' { v[1..].split(q).next()? } else { v.split(|c: char| c.is_whitespace() || c == '>').next()? };
        return Some(unescape(value));
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests;
