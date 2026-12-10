use crate::fmt::{day, left, status};
use carlui_dl::store::{Item, State};

fn item(state: State) -> Item {
    Item { state, ..Default::default() }
}

#[test]
fn left_short_forms() {
    carlui_core::lang::apply("tr");
    assert_eq!(left(45), "45 sn");
    assert_eq!(left(180), "3 dk");
    assert_eq!(left(3900), "1 sa 5 dk");
}

#[test]
fn day_today_yesterday_older() {
    carlui_core::lang::apply("tr");
    let today = (2026, 12, 10, 9, 0);
    let yesterday = (2026, 12, 9, 9, 0);
    assert_eq!(day((2026, 12, 10, 14, 5), today, yesterday), "14:05");
    assert_eq!(day((2026, 12, 9, 8, 3), today, yesterday), "Dün 08:03");
    assert_eq!(day((2026, 1, 2, 8, 3), today, yesterday), "02.01.2026");
}

#[test]
fn status_lines() {
    carlui_core::lang::apply("tr");
    let mut it = item(State::Running);
    it.total = 1000;
    it.got = 500;
    it.speed = 100.0;
    it.conns = 8;
    let s = status(&it);
    assert!(s.contains("50"), "{s}");
    assert!(s.contains("5 sn"), "{s}");
    assert!(s.contains("8 bağlantı"), "{s}");
    assert!(status(&item(State::Paused)).starts_with("Duraklatıldı"));
    let mut f = item(State::Failed);
    assert_eq!(status(&f), "İndirilemedi");
    f.error = "HTTP 404".into();
    assert_eq!(status(&f), "İndirilemedi: HTTP 404");
    assert_eq!(status(&item(State::Cancelled)), "İptal edildi");
}
