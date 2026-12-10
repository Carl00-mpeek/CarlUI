//! Saf işlevler: adlar, adresler, parça tablosu, türler, komutlar, geçmiş.

use carlui_dl::{
    category::{folder, Category},
    cmd::{valid_url, Cmd},
    http::{resolve, target, with_header, without_cookie},
    names::{decode, from_disposition, from_url},
    probe::{content_range_start, content_range_total},
    segments::{Table, MIN_SPLIT},
    store::{trim, Item, State, KEEP},
};
use std::path::Path;

#[test]
fn names() {
    carlui_core::lang::apply("tr");
    assert_eq!(from_url("https://x.com/a/setup.exe?v=2"), "setup.exe");
    assert_eq!(from_url("https://x.com/dosya%20adi.pdf"), "dosya adi.pdf");
    assert_eq!(from_url("https://example.com/"), "example.com.html");
    assert_eq!(from_disposition("attachment; filename=\"rapor.zip\""), Some("rapor.zip".into()));
    assert_eq!(from_disposition("attachment; filename*=UTF-8''%C3%B6dev.pdf"), Some("ödev.pdf".into()));
    assert_eq!(decode("a%2"), "a%2");
    // "İ" küçülünce uzar; konum kaymamalı, panik olmamalı.
    assert_eq!(from_disposition(r#"attachment; title="İİİİİİ"; filename="a.zip""#).as_deref(), Some("a.zip"));
    assert_eq!(from_disposition(r#"attachment; title="İİ"; FILENAME*=UTF-8''b%20c.zip"#).as_deref(), Some("b c.zip"));
}

#[test]
fn targets() {
    let t = target("https://user:pw@evil.com@good.com:8443/a/b?x=1#f").unwrap();
    assert_eq!((t.secure, t.host.as_str(), t.port, t.path.as_str()), (true, "good.com", 8443, "/a/b?x=1"));
    let t = target("http://[::1]:8080?q").unwrap();
    assert_eq!((t.host.as_str(), t.port, t.path.as_str()), ("::1", 8080, "/?q"));
    let t = target("https://[2001:db8::1]/x").unwrap();
    assert_eq!((t.host.as_str(), t.port), ("2001:db8::1", 443));
    assert!(target("ftp://x").is_err());
    assert!(target("https://x.com:abc/").is_err());
}

#[test]
fn resolves() {
    assert_eq!(resolve("https://a.com/d/f.zip?x", "g.zip"), "https://a.com/d/g.zip");
    assert_eq!(resolve("https://a.com/d/f", "/r"), "https://a.com/r");
    assert_eq!(resolve("https://a.com/d", "//cdn.b.com/x"), "https://cdn.b.com/x");
    assert_eq!(resolve("https://a.com?q", "x"), "https://a.com/x");
    assert_eq!(resolve("http://a.com/", "https://b.com/y"), "https://b.com/y");
    assert_eq!(without_cookie("A: 1\r\nCookie: s=1\r\nB: 2"), "A: 1\r\nB: 2");
    assert_eq!(with_header("", "Range: bytes=0-"), "Range: bytes=0-");
    assert_eq!(with_header("A: 1", "B: 2"), "A: 1\r\nB: 2");
}

#[test]
fn content_ranges() {
    assert_eq!(content_range_total("bytes 0-0/1234"), Some(1234));
    assert_eq!(content_range_total("bytes 0-0/*"), None);
    assert_eq!(content_range_start("bytes 500-999/1234"), Some(500));
    assert_eq!(content_range_start("bytes  7-8/9"), Some(7));
}

#[test]
fn table_splits_and_commits() {
    let total = 10 * MIN_SPLIT;
    let mut t = Table::initial(total, 2);
    assert_eq!(t.segs.len(), 2);
    let a = t.claim().unwrap();
    let b = t.claim().unwrap();
    assert_ne!(a, b);
    // İkisi de meşgul: üçüncü bağlantı en büyük kalanın yarısını alır.
    let c = t.claim().unwrap();
    assert_eq!(t.segs.len(), 3);
    assert!(t.segs.iter().any(|s| s.end == t.segs[c].pos), "bölünen parça yeni parçanın başında biter");
    // Ayrılan ama yazılmayan bayt sayılmaz.
    let (at, n) = t.reserve(a, 1000);
    assert_eq!((at, n), (0, 1000));
    assert_eq!(t.written(total), 0);
    t.commit(a, 1000);
    assert_eq!(t.written(total), 1000);
    // Bırakılan parça, onaylanan yerden sürer.
    let _ = t.reserve(a, 500);
    t.release(a);
    assert_eq!(t.range(a).0, 1000);
    // Parça sonunu aşan istek kırpılır.
    let (_, end) = t.range(c);
    let (_, n) = t.reserve(c, u64::MAX);
    assert_eq!(n, end - t.segs[c].done);
}

#[test]
fn table_resume_and_finish() {
    let mut t = Table::resume(&[(10, 20), (30, 40)]);
    assert_eq!(t.written(40), 20);
    for _ in 0..2 {
        let i = t.claim().unwrap();
        let (_, n) = t.reserve(i, 100);
        t.commit(i, n);
    }
    assert!(t.finished());
    assert!(t.snapshot().is_empty());
    // Küçük kalan bölünmez.
    let mut t = Table::initial(MIN_SPLIT, 1);
    t.claim().unwrap();
    assert_eq!(t.claim(), None);
}

#[test]
fn table_tiny_total() {
    let t = Table::initial(3, 64);
    assert_eq!(t.segs.len(), 3);
    assert_eq!(t.segs.iter().map(|s| s.end - s.pos).sum::<u64>(), 3);
}

#[test]
fn workers_count() {
    use carlui_dl::fetch::{workers, MIN_PER_CONN};
    assert_eq!(workers(100, 8), 1);
    assert_eq!(workers(5 * MIN_PER_CONN, 8), 5);
    assert_eq!(workers(1000 * MIN_PER_CONN, 64), 64);
}

#[test]
fn categories() {
    carlui_core::lang::apply("tr");
    assert_eq!(Category::of("Setup.EXE"), Category::Programs);
    assert_eq!(Category::of("a.tar.gz"), Category::Compressed);
    assert_eq!(Category::of("film.mkv"), Category::Video);
    assert_eq!(Category::of("şarkı.mp3"), Category::Music);
    assert_eq!(Category::of("ödev.pdf"), Category::Documents);
    assert_eq!(Category::of("README"), Category::Other);
    let base = Path::new("C:\\İndirilenler");
    assert_eq!(folder(base, "x.exe", true), base.join("Programlar"));
    assert_eq!(folder(base, "x.exe", false), base);
    assert_eq!(folder(base, "x.bin", true), base);
}

#[test]
fn commands_round_trip() {
    for c in [Cmd::Add("https://a.com/x.zip".into()), Cmd::Pause(3), Cmd::Resume(4), Cmd::Cancel(5), Cmd::Retry(6), Cmd::Remove(7), Cmd::Clear] {
        assert_eq!(Cmd::from_json(&c.to_json()), Some(c));
    }
    assert_eq!(Cmd::from_json(&serde_json::json!({"op": "add", "url": "file:///c:/x"})), None);
    assert_eq!(Cmd::from_json(&serde_json::json!({"op": "pause"})), None);
    assert!(valid_url("https://a.com/x"));
    assert!(!valid_url("https://a.com/x y"));
    assert!(!valid_url("javascript:alert(1)"));
}

#[test]
fn history_keeps_live() {
    let mut items: Vec<Item> = (0..KEEP as u64 + 10).map(|id| Item { id, state: State::Done, ..Default::default() }).collect();
    items[0].state = State::Paused;
    let out = trim(&items);
    assert_eq!(out.len(), KEEP);
    assert_eq!(out[0].id, 0, "süren kayıt atılmaz");
    assert_eq!(out[1].id, 11);
}

#[test]
fn set_cookies_merge() {
    use carlui_dl::http::with_cookies;
    let set = vec!["b=2; Path=/; Secure".to_string(), "c=3".to_string()];
    assert_eq!(with_cookies("Referer: x\r\nCookie: a=1; b=old", &set), "Referer: x\r\nCookie: a=1; b=2; c=3");
    assert_eq!(with_cookies("Referer: x", &set), "Referer: x\r\nCookie: b=2; c=3");
    assert_eq!(with_cookies("", &[]), "");
}
