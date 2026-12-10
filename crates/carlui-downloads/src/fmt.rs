//! Ekrandaki kısa metinler: boyut, hız, kalan süre, durum satırı, tarih.

use carlui_dl::store::{Item, State};

pub fn size(b: u64) -> String {
    if b < 1024 {
        return format!("{b} B");
    }
    carlui_sys::bytes(b as f64)
}

pub fn speed(b: f64) -> String {
    format!("{}{}", carlui_sys::bytes(b), t!("/sn", "/s"))
}

/// Kalan süre: "45 sn", "3 dk", "1 sa 5 dk".
pub fn left(secs: u64) -> String {
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    if secs < 60 {
        t!(format!("{secs} sn"), format!("{secs}s"))
    } else if h == 0 {
        t!(format!("{m} dk"), format!("{m} min"))
    } else {
        t!(format!("{h} sa {m} dk"), format!("{h} h {m} min"))
    }
}

pub fn frac(it: &Item) -> f32 {
    if it.total > 0 { (it.got as f64 / it.total as f64).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

fn amount(it: &Item) -> String {
    if it.total > 0 { format!("{} / {}", size(it.got), size(it.total)) } else { size(it.got) }
}

/// Satırın ikinci satırı: "%12 · 420 MB / 3,5 GB · 48 MB/sn · 1 dk".
pub fn status(it: &Item) -> String {
    match it.state {
        State::Running => {
            let mut p = Vec::new();
            if let Some(v) = (it.got * 100).checked_div(it.total) {
                p.push(carlui_core::lang::pct(v.min(99) as f32));
            }
            p.push(amount(it));
            if it.speed > 1.0 {
                p.push(speed(it.speed));
                if it.total > it.got {
                    p.push(left(((it.total - it.got) as f64 / it.speed).ceil() as u64));
                }
            }
            if it.conns > 1 {
                p.push(t!(format!("{} bağlantı", it.conns), format!("{} connections", it.conns)));
            }
            p.join(" · ")
        }
        State::Paused => format!("{} · {}", t!("Duraklatıldı", "Paused"), amount(it)),
        State::Done => size(it.total.max(it.got)),
        State::Failed if it.error.is_empty() => t!("İndirilemedi", "Failed").into(),
        State::Failed => format!("{}: {}", t!("İndirilemedi", "Failed"), it.error),
        State::Cancelled => t!("İptal edildi", "Cancelled").into(),
    }
}

/// Yerel saat: (yıl, ay, gün, saat, dakika).
pub type Stamp = (u16, u16, u16, u16, u16);

/// Bugünse "14:05", dünse "Dün 14:05", değilse "10.12.2026".
pub fn day(t: Stamp, today: Stamp, yesterday: Stamp) -> String {
    let same = |a: Stamp, b: Stamp| (a.0, a.1, a.2) == (b.0, b.1, b.2);
    if same(t, today) {
        format!("{:02}:{:02}", t.3, t.4)
    } else if same(t, yesterday) {
        format!("{} {:02}:{:02}", t!("Dün", "Yesterday"), t.3, t.4)
    } else {
        format!("{:02}.{:02}.{}", t.2, t.1, t.0)
    }
}

/// Unix saniyesinin yerel saati.
pub fn local(secs: u64) -> Option<Stamp> {
    use windows::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    let ft = (secs + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).ok()?;
    }
    Some((loc.wYear, loc.wMonth, loc.wDay, loc.wHour, loc.wMinute))
}

/// Eklenme zamanı, kısa.
pub fn when(secs: u64) -> String {
    let now = carlui_dl::store::now();
    match (local(secs), local(now), local(now.saturating_sub(86_400))) {
        (Some(t), Some(a), Some(b)) => day(t, a, b),
        _ => String::new(),
    }
}
