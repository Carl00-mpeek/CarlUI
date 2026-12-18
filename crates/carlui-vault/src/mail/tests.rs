//! Bu modülün testleri.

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

#[test]
fn kod_yalnizca_htmldeyse_bulunur() {
    let plain = crate::passkey::b64("View this message in a browser.".as_bytes());
    let html = crate::passkey::b64("<p>Enter this code to log in to Spotify</p><h1>481 902</h1>".as_bytes());
    let v = serde_json::json!({
        "internalDate": "1764331200000",
        "payload": { "mimeType": "multipart/alternative", "headers": [{"name": "Subject", "value": "Your Spotify login code"}, {"name": "From", "value": "Spotify <no-reply@alerts.spotify.com>"}],
            "parts": [{ "mimeType": "text/plain", "body": { "data": plain } }, { "mimeType": "text/html", "body": { "data": html } }] }
    });
    let f = parse_message(&v).unwrap();
    assert_eq!(f.code, "481902");
    assert!(same_site(&f.domain, "https://accounts.spotify.com/tr/login"));
    assert!(same_site(&f.domain, "https://challenge.spotify.com/c/x"));
}
