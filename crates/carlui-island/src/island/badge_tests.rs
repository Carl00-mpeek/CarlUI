use super::badge::{count_text, distinct, MAX_LOGOS};
use crate::notify::Note;

fn note(app: &str) -> Note {
    Note { app: app.into(), ..Default::default() }
}

/// Her uygulamadan bir logo, en yeni önce; en çok MAX_LOGOS tane.
#[test]
fn one_logo_per_app_newest_first() {
    let notes = vec![note("WhatsApp"), note("Claude"), note("WhatsApp")];
    let apps: Vec<&str> = distinct(&notes).iter().map(|n| n.app.as_str()).collect();
    assert_eq!(apps, ["WhatsApp", "Claude"]);
    let many: Vec<Note> = (0..9).map(|i| note(&format!("app{i}"))).collect();
    assert_eq!(distinct(&many).len(), MAX_LOGOS);
}

#[test]
fn count_caps_at_nine() {
    assert_eq!(count_text(3), "3");
    assert_eq!(count_text(9), "9");
    assert_eq!(count_text(12), "9+");
}
