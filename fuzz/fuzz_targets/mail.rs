#![no_main]
//! Kasa'nın e-posta kodu okuyucusu: Gmail yanıtı, HTML gövde, gönderen adresi.
use carlui_vault::mail;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|d: &[u8]| {
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(d) {
        let _ = mail::parse_message(&v);
    }
    let s = String::from_utf8_lossy(d);
    let (a, b) = s.split_once('\0').unwrap_or((&s, ""));
    let _ = mail::client_from_json(&s);
    let _ = mail::find_code(a, b);
    let _ = mail::html_text(&s);
    let _ = mail::same_site(a, b);
    let _ = mail::app_site(a, b);
    let _ = mail::query_value(b, "code");
});
