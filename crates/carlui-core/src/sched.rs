//! Bu modül "hatırlatma ve alarm uygulama kapalıyken de çalsın" sorununu şu
//! yöntemle çözüyor: Carl Takvim ve Carl Saat yalnızca kendi JSON dosyasını
//! yazar, sürekli açık olan ada bu dosyaları okuyup vakti geleni çalar ve
//! kendi durumunu (sayaçlar, ertelemeler, son bakılan an) ayrı dosyada tutar.
//! Her dosyanın tek yazarı olduğundan süreçler birbirinin yazdığını ezmez.
//!
//! - `reminders.json`: Carl Takvim yazar.
//! - `alarms.json`: Carl Saat yazar.
//! - `clock-state.json`: ada yazar.
//!
//! Takvim saatleri (`at`, `since`) yerel saatin 1970'ten beri saniyesidir;
//! böylece yaz saati değişse de "07:00" hep duvar saatindeki 07:00'dir.
//! Sayaçlar ise kesintisiz aksın diye UTC milisaniye kullanır.

use crate::paths;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{path::PathBuf, time::SystemTime};

pub const DAY: i64 = 86_400;
/// Gecikmiş alarm bu süreden eskiyse çalmaz, "kaçırıldı" diye bildirilir.
pub const ALARM_LATE: i64 = 10 * 60;

/// Takvimde bir güne eklenen saatli not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: u64,
    /// Çalacağı an (yerel saniye).
    pub at: i64,
    pub text: String,
    /// Eklendiği ya da düzenlendiği an; bundan eski vakit çalınmaz.
    #[serde(default)]
    pub since: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub id: u64,
    pub hour: u8,
    pub min: u8,
    /// Tekrar günleri: bit 0 pazartesi … bit 6 pazar; 0 ise bir kez çalar.
    #[serde(default)]
    pub days: u8,
    #[serde(default)]
    pub label: String,
    pub on: bool,
    /// Kurulduğu an; tek seferlik alarm bundan sonraki ilk vaktinde çalar.
    #[serde(default)]
    pub since: i64,
}

/// Bir ertelenmiş alarm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snooze {
    pub id: u64,
    pub at: i64,
    /// Kimse dokunmadığı için kendiliğinden kaçıncı erteleme.
    #[serde(default)]
    pub auto: u8,
}

/// Geri sayım (`total` var) ya da kronometre.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timer {
    /// Son sürdürme anı (UTC ms); duraklatılmışsa None.
    pub run: Option<i64>,
    /// Duraklatmadan önce biriken süre (ms).
    #[serde(default)]
    pub acc: i64,
    /// Geri sayım süresi (ms); None ise kronometre.
    pub total: Option<i64>,
    #[serde(default)]
    pub label: String,
    /// Her turun bittiği an, baştan beri geçen ms.
    #[serde(default)]
    pub laps: Vec<i64>,
}

/// Adanın tuttuğu durum.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// Buraya kadar olan hatırlatma ve alarmlar işlendi (yerel saniye).
    #[serde(default)]
    pub checked: i64,
    #[serde(default)]
    pub snoozed: Vec<Snooze>,
    #[serde(default)]
    pub countdown: Option<Timer>,
    #[serde(default)]
    pub stopwatch: Option<Timer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Which {
    Countdown,
    Stopwatch,
}

/// Uygulamadan adaya giden komut (veri yolunda `clock` olayı).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cmd {
    Countdown { secs: u32, label: String },
    Stopwatch,
    /// Duraklat / sürdür.
    Toggle(Which),
    Reset(Which),
    Lap,
    /// Çalan alarm: ertele ya da kapat.
    Snooze,
    Dismiss,
}

pub const EVENT: &str = "clock";

impl Cmd {
    /// Ada çalışmıyorsa `false`.
    pub fn send(&self) -> bool {
        let Ok(data) = serde_json::to_value(self) else { return false };
        crate::bus::BusClient::send_once(&crate::bus::Event::Custom { name: EVENT.into(), data })
    }
}

impl State {
    pub fn slot(&mut self, w: Which) -> &mut Option<Timer> {
        match w {
            Which::Countdown => &mut self.countdown,
            Which::Stopwatch => &mut self.stopwatch,
        }
    }
}

// ---- Dosyalar ----

pub fn reminders_file() -> PathBuf {
    paths::data_dir().join("reminders.json")
}

pub fn alarms_file() -> PathBuf {
    paths::data_dir().join("alarms.json")
}

pub fn state_file() -> PathBuf {
    paths::data_dir().join("clock-state.json")
}

/// Dosya yoksa varsayılan, o an okunamıyorsa None. Bozuk dosya sonraki
/// kayıtta yok olmasın diye `.bak` olarak saklanır.
pub fn load<T: DeserializeOwned + Default>(file: &PathBuf) -> Option<T> {
    let raw = match std::fs::read(file) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(T::default()),
        Err(e) => {
            crate::error!("{} okunamadı: {e}", file.display());
            return None;
        }
    };
    match serde_json::from_slice(&raw) {
        Ok(v) => Some(v),
        Err(e) => {
            crate::error!("{} bozuk: {e}", file.display());
            let _ = std::fs::copy(file, file.with_extension("bak"));
            Some(T::default())
        }
    }
}

/// Önce yan dosyaya yazar, sonra yerine koyar; yarım kalmış dosya okunmaz.
pub fn save<T: Serialize>(file: &PathBuf, v: &T) -> std::io::Result<()> {
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(&tmp, file)
}

pub fn stamp(file: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

pub fn new_id(used: impl Iterator<Item = u64>) -> u64 {
    used.max().unwrap_or(0) + 1
}

// ---- Zaman ----

pub fn utc_ms() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Yerel duvar saati, 1970'ten beri saniye.
pub fn now() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let d = days(t.wYear as i32, t.wMonth as u32, t.wDay as u32);
    d * DAY + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64
}

/// Tarihin 1970-01-01'den gün uzaklığı.
pub fn days(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m as i64 + 9) % 12) + 2) / 5 + d as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// `days` fonksiyonunun tersi: (yıl, ay, gün).
pub fn date(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    (y as i32, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

/// 0 pazartesi … 6 pazar.
pub fn weekday(days: i64) -> u32 {
    (days + 3).rem_euclid(7) as u32
}

pub fn month_len(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days(ny, nm, 1) - days(y, m, 1)) as u32
}

pub fn month_name(m: u32) -> &'static str {
    let tr = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
    let en = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let i = (m.clamp(1, 12) - 1) as usize;
    t!(tr[i], en[i])
}

/// Kısa gün adı; 0 pazartesi.
pub fn day_name(wd: u32) -> &'static str {
    let i = (wd % 7) as usize;
    t!(["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"][i], ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i])
}

/// "07:05"
pub fn hm(at: i64) -> String {
    let s = at.rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}

/// Elle yazılan saat: "7", "730", "7:30", "07.30". Geçersizse None.
pub fn parse_hm(s: &str) -> Option<(u8, u8)> {
    let s = s.trim();
    let (h, m) = match s.split_once([':', '.', ' ']) {
        Some((h, m)) => (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?),
        None if s.bytes().all(|b| b.is_ascii_digit()) && !s.is_empty() && s.len() <= 4 => {
            let n: u16 = s.parse().ok()?;
            if s.len() <= 2 { (n as u8, 0) } else { ((n / 100) as u8, (n % 100) as u8) }
        }
        None => return None,
    };
    (h < 24 && m < 60).then_some((h, m))
}

/// "04:32" ya da "1:04:32"
pub fn clock(secs: i64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// Kronometre için yüzde bir saniyeli: "04:32,17"
pub fn clock_cs(ms: i64) -> String {
    format!("{},{:02}", clock(ms / 1000), ms % 1000 / 10)
}

// ---- Kurallar ----

impl Reminder {
    /// `checked` ile `now` arasında vakti geldi mi?
    pub fn due(&self, checked: i64, now: i64) -> bool {
        self.at > checked.max(self.since) && self.at <= now
    }
}

impl Alarm {
    /// `after` anından sonraki ilk çalma vakti.
    pub fn next(&self, after: i64) -> i64 {
        let time = self.hour as i64 * 3600 + self.min as i64 * 60;
        let first = after.div_euclid(DAY);
        (first..=first + 7)
            .find(|d| d * DAY + time > after && (self.days == 0 || self.days >> weekday(*d) & 1 == 1))
            .map_or(i64::MAX, |d| d * DAY + time)
    }

    /// Hâlâ çalacak mı? Tek seferlik alarm çaldıktan sonra kapalı sayılır.
    pub fn active(&self, now: i64) -> bool {
        self.on && (self.days != 0 || self.next(self.since) > now)
    }

    /// `checked` ile `now` arasında çalması gereken en son vakit.
    pub fn due(&self, checked: i64, now: i64) -> Option<i64> {
        if !self.on {
            return None;
        }
        if self.days == 0 {
            let at = self.next(self.since);
            return (at > checked && at <= now).then_some(at);
        }
        // Bilgisayar günlerce kapalı kaldıysa yalnızca son vakit önemli.
        let mut at = self.next(checked.max(self.since).max(now - 8 * DAY));
        if at > now {
            return None;
        }
        loop {
            let n = self.next(at);
            if n > now {
                return Some(at);
            }
            at = n;
        }
    }
}

impl Timer {
    pub fn start(total: Option<i64>, label: String, now_ms: i64) -> Self {
        Self { run: Some(now_ms), total, label, ..Default::default() }
    }

    pub fn elapsed(&self, now_ms: i64) -> i64 {
        self.acc + self.run.map_or(0, |r| (now_ms - r).max(0))
    }

    /// Görünen süre: geri sayımda kalan, kronometrede geçen (ms).
    pub fn shown(&self, now_ms: i64) -> i64 {
        match self.total {
            Some(t) => (t - self.elapsed(now_ms)).max(0),
            None => self.elapsed(now_ms),
        }
    }

    /// Saniyeli metin. Geri sayım yukarı yuvarlanır: 5 dk "05:00" ile başlar.
    pub fn text(&self, now_ms: i64) -> String {
        let ms = self.shown(now_ms);
        clock(if self.total.is_some() { (ms + 999) / 1000 } else { ms / 1000 })
    }

    pub fn done(&self, now_ms: i64) -> bool {
        self.run.is_some() && self.total.is_some_and(|t| self.elapsed(now_ms) >= t)
    }

    pub fn toggle(&mut self, now_ms: i64) {
        match self.run {
            Some(_) => {
                self.acc = self.elapsed(now_ms);
                self.run = None;
            }
            None => self.run = Some(now_ms),
        }
    }

    pub fn lap(&mut self, now_ms: i64) {
        if self.run.is_some() {
            self.laps.push(self.elapsed(now_ms));
        }
    }
}

impl State {
    /// Saat çok geri alındıysa hatırlatmalar sonsuza dek susmasın.
    pub fn fix_clock(&mut self, now: i64) {
        if self.checked == 0 || self.checked > now + 2 * 3600 {
            self.checked = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: i64, min: i64) -> i64 {
        days(y, m, d) * DAY + h * 3600 + min * 60
    }

    fn alarm(hour: u8, min: u8, days: u8, since: i64) -> Alarm {
        Alarm { id: 1, hour, min, days, label: String::new(), on: true, since }
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(weekday(days(2026, 12, 12)), 5);
        for d in (-200_000..200_000).step_by(37) {
            let (y, m, dd) = date(d);
            assert_eq!(days(y, m, dd), d);
        }
        assert_eq!(month_len(2024, 2), 29);
        assert_eq!(month_len(2026, 2), 28);
        assert_eq!(month_len(2026, 12), 31);
    }

    #[test]
    fn typed_times() {
        assert_eq!(parse_hm("7"), Some((7, 0)));
        assert_eq!(parse_hm("730"), Some((7, 30)));
        assert_eq!(parse_hm("07.05"), Some((7, 5)));
        assert_eq!(parse_hm("23:59"), Some((23, 59)));
        assert_eq!(parse_hm("24:00"), None);
        assert_eq!(parse_hm("1260"), None);
        assert_eq!(parse_hm(""), None);
        assert_eq!(parse_hm("abc"), None);
    }

    #[test]
    fn reminder_fires_once_and_survives_restart() {
        let r = Reminder { id: 1, at: 1000, text: "x".into(), since: 500 };
        assert!(!r.due(600, 999));
        assert!(r.due(600, 1000));
        assert!(!r.due(1000, 1001));
        // Ada kapalıyken geçen vakit açılınca çalar.
        assert!(r.due(600, 90_000));
        // Geçmiş bir saate yazılan not çalmaz.
        assert!(!Reminder { since: 1500, ..r }.due(600, 2000));
    }

    #[test]
    fn one_shot_alarm() {
        let set = at(2026, 12, 12, 8, 0);
        let a = alarm(7, 30, 0, set);
        assert_eq!(a.next(set), at(2026, 12, 13, 7, 30));
        assert!(a.active(set));
        let ring = at(2026, 12, 13, 7, 30);
        assert_eq!(a.due(ring - 1, ring), Some(ring));
        assert_eq!(a.due(ring, ring + 5), None);
        assert!(!a.active(ring));
    }

    #[test]
    fn repeating_alarm() {
        // 2026-12-12 cumartesi; hafta içi alarmı pazartesi çalar.
        let sat = at(2026, 12, 12, 8, 0);
        let a = alarm(7, 0, 0b001_1111, sat);
        assert_eq!(a.next(sat), at(2026, 12, 14, 7, 0));
        // Salı açılan bilgisayarda yalnızca son vakit döner.
        assert_eq!(a.due(sat, at(2026, 12, 15, 9, 0)), Some(at(2026, 12, 15, 7, 0)));
        // Yalnızca bugünün günü seçili ve vakit geçmişse haftaya kalır.
        let b = alarm(7, 0, 0b010_0000, sat);
        assert_eq!(b.next(sat), at(2026, 12, 19, 7, 0));
        assert_eq!(Alarm { on: false, ..b }.due(sat, sat + 30 * DAY), None);
    }

    #[test]
    fn timer_pause_and_laps() {
        let mut t = Timer::start(Some(10_000), String::new(), 1000);
        assert_eq!(t.text(1000), "00:10");
        assert_eq!(t.text(1001), "00:10");
        t.toggle(5000);
        assert_eq!(t.shown(50_000), 6000);
        assert!(!t.done(50_000));
        t.toggle(50_000);
        assert!(t.done(56_000));

        let mut s = Timer::start(None, String::new(), 0);
        s.lap(1500);
        s.toggle(2000);
        s.lap(9000);
        assert_eq!(s.laps, [1500]);
        assert_eq!(clock_cs(s.shown(9000)), "00:02,00");
        assert_eq!(clock(3661), "1:01:01");
    }

    #[test]
    fn state_clock_moved_back() {
        let mut s = State { checked: 100_000, ..Default::default() };
        s.fix_clock(99_000);
        assert_eq!(s.checked, 100_000);
        s.fix_clock(10_000);
        assert_eq!(s.checked, 10_000);
    }
}
