//! Saat, tarih ve süre yazıları.

use super::*;

pub(super) const MONTHS: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
pub(super) const DAYS: [&str; 7] = ["Pazar", "Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi"];
pub(super) const MONTHS_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub(super) const DAYS_EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

pub(super) const DAYS_SHORT: [&str; 7] = ["Paz", "Pzt", "Sal", "Çar", "Per", "Cum", "Cmt"];

/// Saat ve tarih biçimleri; ayar değişince `set_date_format` ile güncellenir.
pub(super) static CLOCK_FMT: std::sync::Mutex<(HourFormat, DateFormat, DateFormat)> = std::sync::Mutex::new((HourFormat::H24, DateFormat::Long, DateFormat::Long));

pub(super) fn clock_fmt() -> (HourFormat, DateFormat, DateFormat) {
    *CLOCK_FMT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_date_format(c: &carlui_core::config::ClockConfig) {
    *CLOCK_FMT.lock().unwrap_or_else(|e| e.into_inner()) = (c.hour, c.date, c.hub_date);
}

/// Tarih gizli mi (saate tıklayınca tarih görünümü açılmaz).
pub fn date_hidden() -> bool {
    clock_fmt().1 == DateFormat::Hidden
}

pub(super) fn fmt_date(t: &windows::Win32::Foundation::SYSTEMTIME, f: DateFormat) -> String {
    let (m, d) = ((t.wMonth as usize).clamp(1, 12) - 1, t.wDayOfWeek as usize % 7);
    match f {
        DateFormat::Long => t!(format!("{} {} {}", t.wDay, MONTHS[m], DAYS[d]), format!("{}, {} {}", DAYS_EN[d], MONTHS_EN[m], t.wDay)),
        DateFormat::Full => t!(format!("{} {} {} {}", t.wDay, MONTHS[m], t.wYear, DAYS[d]), format!("{}, {} {}, {}", DAYS_EN[d], MONTHS_EN[m], t.wDay, t.wYear)),
        DateFormat::Short => t!(format!("{} {:02}.{:02}", DAYS_SHORT[d], t.wDay, t.wMonth), format!("{} {:02}/{:02}", &DAYS_EN[d][..3], t.wMonth, t.wDay)),
        DateFormat::Numeric => t!(format!("{:02}.{:02}.{}", t.wDay, t.wMonth, t.wYear), format!("{:02}/{:02}/{}", t.wMonth, t.wDay, t.wYear)),
        DateFormat::Iso => format!("{}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay),
        DateFormat::Hidden => String::new(),
    }
}

/// (dakika, saniye, saat yazısı, saate tıklayınca görünen tarih)
pub fn now_hm() -> (u16, u16, String, String) {
    let t = unsafe { GetLocalTime() };
    let (hour, date, _) = clock_fmt();
    (t.wMinute, t.wSecond, hour.time(t.wHour, t.wMinute), fmt_date(&t, date))
}

/// Fare üstüne gelince açılan kısımdaki tarih.
pub fn hub_date() -> String {
    let t = unsafe { GetLocalTime() };
    fmt_date(&t, clock_fmt().2)
}

pub fn fmt_time(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
