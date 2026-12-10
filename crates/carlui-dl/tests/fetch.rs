//! Uçtan uca: yerel sunucudan indirip bayt bayt karşılaştırır.

mod server;

use carlui_dl::{fetch, probe, Ctl, End};
use std::{
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

const MB: u64 = 1024 * 1024;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("carlui-dl-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("{name}-{}.carlui-part", std::process::id()));
    let _ = std::fs::remove_file(&p);
    carlui_dl::side::remove(&p);
    p
}

fn check(part: &PathBuf, size: u64) {
    let got = std::fs::read(part).unwrap();
    assert_eq!(got.len() as u64, size, "boyut");
    let want = server::body(size);
    if let Some(i) = got.iter().zip(&want).position(|(a, b)| a != b) {
        panic!("{i}. bayt farklı");
    }
    assert!(!carlui_dl::side::path_of(part).exists(), "yan dosya kalmamalı");
    let _ = std::fs::remove_file(part);
}

fn run(mode: &str, size: u64, conns: usize) -> (End, PathBuf, Ctl) {
    let base = server::start();
    let info = probe(&format!("{base}/{mode}/{size}"), "").unwrap();
    let part = temp(&format!("{mode}-{size}-{conns}"));
    let ctl = Ctl::default();
    let end = fetch(&info, &part, conns, &ctl);
    (end, part, ctl)
}

#[test]
fn probe_sees_ranges() {
    let base = server::start();
    let i = probe(&format!("{base}/r/5000"), "").unwrap();
    assert_eq!((i.total, i.ranges, i.validator.as_str()), (5000, true, "\"v1\""));
    let i = probe(&format!("{base}/n/5000"), "").unwrap();
    assert_eq!((i.total, i.ranges), (5000, false));
    assert_eq!(probe(&format!("{base}/yok"), ""), Err(carlui_dl::http::Fail::Status(404)));
}

#[test]
fn confirmation_page_is_followed_not_saved() {
    let base = server::start();
    let i = probe(&format!("{base}/gate/5000"), "").unwrap();
    assert_eq!((i.total, i.ranges), (5000, true));
    assert_eq!(i.url, format!("{base}/r/5000?confirm=t"));
    // Onay çerezi sonraki isteğe taşınır; dosya o çerezle bütünüyle iner.
    let i = probe(&format!("{base}/cgate/300000"), "Cookie: oturum=abc").unwrap();
    assert_eq!((i.total, i.url.as_str()), (300_000, format!("{base}/cr/300000?confirm=t").as_str()));
    assert!(i.headers.contains("oturum=abc") && i.headers.contains("dl_ok=1"));
    let part = temp("cgate");
    assert_eq!(fetch(&i, &part, 4, &Ctl::default()), End::Done);
    check(&part, 300_000);
    // Tarayıcı başlıklarıyla sayfa gelirse başlıksız denenir.
    let i = probe(&format!("{base}/nc/4000"), "Cookie: SID=x\r\nReferer: https://x/").unwrap();
    assert_eq!(i.total, 4000);
    assert!(i.headers.is_empty());
    let e = probe(&format!("{base}/page/x.rar"), "").unwrap_err();
    assert!(carlui_dl::page::refused(&e.text()));
}

#[test]
fn segmented_is_exact() {
    let size = 20 * MB + 12_345;
    let (end, part, ctl) = run("r", size, 8);
    assert_eq!(end, End::Done);
    assert_eq!(ctl.got.load(Ordering::Relaxed), size);
    check(&part, size);
}

#[test]
fn sixty_four_connections() {
    let size = 40 * MB + 7;
    let (end, part, _) = run("r", size, 64);
    assert_eq!(end, End::Done);
    check(&part, size);
}

#[test]
fn small_file_one_connection() {
    let (end, part, _) = run("r", 100_000, 8);
    assert_eq!(end, End::Done);
    check(&part, 100_000);
}

#[test]
fn no_ranges_single_stream() {
    let size = 3 * MB + 1;
    let (end, part, _) = run("n", size, 8);
    assert_eq!(end, End::Done);
    check(&part, size);
}

#[test]
fn lying_server_falls_back() {
    let size = 10 * MB + 99;
    let (end, part, _) = run("lie", size, 8);
    assert_eq!(end, End::Done);
    check(&part, size);
}

#[test]
fn busy_server_fewer_connections() {
    let size = 12 * MB + 5;
    let (end, part, _) = run("busy", size, 8);
    assert_eq!(end, End::Done);
    check(&part, size);
}

#[test]
fn changed_file_restarts() {
    let size = 8 * MB + 3;
    let (end, part, _) = run("chg", size, 4);
    assert_eq!(end, End::Done);
    check(&part, size);
}

#[test]
fn pause_then_resume() {
    let size = 24 * MB + 11;
    let base = server::start();
    let url = format!("{base}/slow/{size}");
    let info = probe(&url, "").unwrap();
    let part = temp("pause");
    let ctl = Arc::new(Ctl::default());
    let (c, p, i) = (ctl.clone(), part.clone(), info.clone());
    let h = std::thread::spawn(move || fetch(&i, &p, 4, &c));
    while ctl.got.load(Ordering::Relaxed) < 3 * MB {
        std::thread::sleep(Duration::from_millis(20));
    }
    ctl.pause.store(true, Ordering::Relaxed);
    assert_eq!(h.join().unwrap(), End::Paused);
    let half = ctl.got.load(Ordering::Relaxed);
    assert!(half > 0 && half < size);
    assert!(carlui_dl::side::path_of(&part).exists());
    // Yeni bir kumanda ile (uygulama yeniden açılmış gibi) sürdür.
    let ctl = Ctl::default();
    let info = probe(&url, "").unwrap();
    assert_eq!(fetch(&info, &part, 4, &ctl), End::Done);
    check(&part, size);
}

#[test]
fn cancel_removes_part() {
    let size = 24 * MB;
    let base = server::start();
    let info = probe(&format!("{base}/slow/{size}"), "").unwrap();
    let part = temp("cancel");
    let ctl = Arc::new(Ctl::default());
    let (c, p) = (ctl.clone(), part.clone());
    let h = std::thread::spawn(move || fetch(&info, &p, 4, &c));
    while ctl.got.load(Ordering::Relaxed) < MB {
        std::thread::sleep(Duration::from_millis(20));
    }
    ctl.cancel.store(true, Ordering::Relaxed);
    assert_eq!(h.join().unwrap(), End::Cancelled);
    assert!(!part.exists());
    assert!(!carlui_dl::side::path_of(&part).exists());
}

#[test]
fn sixteen_falls_back_to_eight() {
    let size = 24 * MB + 5;
    let (end, part, ctl) = run("cap8", size, 16);
    assert_eq!(end, End::Done);
    assert!(ctl.want.load(Ordering::Relaxed) <= 8, "16 kabul edilmeyince 8'e inmeli: {}", ctl.want.load(Ordering::Relaxed));
    check(&part, size);
}

#[test]
fn connections_change_live() {
    let size = 32 * MB + 3;
    let base = server::start();
    let info = probe(&format!("{base}/slow/{size}"), "").unwrap();
    let part = temp("live");
    let ctl = Arc::new(Ctl::default());
    let (c, p) = (ctl.clone(), part.clone());
    let h = std::thread::spawn(move || fetch(&info, &p, 2, &c));
    while ctl.got.load(Ordering::Relaxed) < MB {
        std::thread::sleep(Duration::from_millis(20));
    }
    ctl.set_conns(8);
    assert_eq!(h.join().unwrap(), End::Done);
    assert_eq!(ctl.want.load(Ordering::Relaxed), 8);
    check(&part, size);
}
