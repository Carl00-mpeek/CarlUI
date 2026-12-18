//! Gönderen ve site alan adlarının karşılaştırılması.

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
