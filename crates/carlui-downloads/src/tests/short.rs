use crate::short::cut;

#[test]
fn keeps_short_text() {
    assert_eq!(cut("kısa.exe", 20), "kısa.exe");
}

#[test]
fn cuts_middle_by_chars() {
    let s = cut("çok-uzun-bir-dosya-adı.exe", 10);
    assert_eq!(s.chars().count(), 11);
    assert!(s.starts_with("çok-"));
    assert!(s.ends_with("ı.exe"));
}
