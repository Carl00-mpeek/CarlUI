use super::*;

const DRIVE: &str = r#"<html><body><div class="uc-warning-caption">Dosyada virüs taraması yapılamıyor</div>
<form id="download-form" action="https://drive.usercontent.google.com/download" method="get"><input type="submit" id="uc-download-link" class="goog-inline-block" value="Yine de indir"/><input type="hidden" name="id" value="1AbC-xyz"><input type="hidden" name="export" value="download"><input type="hidden" name="authuser" value="0"><input type="hidden" name="confirm" value="t"><input type="hidden" name="uuid" value="a1b2 c3&amp;d"></form></body></html>"#;

#[test]
fn drive_form_is_followed() {
    let next = next(DRIVE, "https://drive.usercontent.google.com/download?id=1AbC-xyz&export=download").unwrap();
    assert_eq!(next, "https://drive.usercontent.google.com/download?id=1AbC-xyz&export=download&authuser=0&confirm=t&uuid=a1b2%20c3%26d");
}

#[test]
fn old_drive_link_is_followed() {
    let html = r#"<a id="uc-download-link" class="x" href="/uc?export=download&amp;confirm=Q1w2&amp;id=ZZ">Yine de indir</a>"#;
    assert_eq!(next(html, "https://drive.google.com/uc?export=download&id=ZZ").unwrap(), "https://drive.google.com/uc?export=download&confirm=Q1w2&id=ZZ");
}

#[test]
fn plain_page_has_no_next() {
    assert_eq!(next("<html><form action=\"/login\" method=\"post\"><input type=\"hidden\" name=\"t\" value=\"1\"></form></html>", "https://a.com/x"), None);
    assert_eq!(next("<html>Oturum açın</html>", "https://a.com/x"), None);
}

#[test]
fn page_detection() {
    assert!(is_page(Some("text/html; charset=utf-8"), None, "https://drive.usercontent.google.com/download?id=1"));
    assert!(!is_page(Some("application/octet-stream"), None, "https://a.com/x.rar"));
    assert!(!is_page(Some("text/html"), Some("attachment; filename=\"a.html\""), "https://a.com/get"));
    assert!(!is_page(Some("text/html"), None, "https://a.com/sayfa.html?x=1"));
    assert!(!is_page(None, None, "https://a.com/x"));
}

#[test]
fn refusal_is_recognised() {
    assert!(refused(&message()));
    assert!(!refused("sunucu 404 döndü"));
}
