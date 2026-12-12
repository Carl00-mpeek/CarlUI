//! Bu modül "hatırlatma, alarm ve sayaçlar uygulama kapalıyken de çalışsın"
//! sorununu şu yöntemle çözüyor: sürekli açık olan ada, Carl Takvim ve Carl
//! Saat'in yazdığı dosyaları saniyede bir (yalnızca değişince) okur, vakti
//! geleni bildirim ya da çalan kart olarak gösterir. Aramadan kurulan
//! zamanlayıcı ("5dk çay") da aynı sayaçtır. Durum `clock-state.json`'da
//! tutulur; ada yeniden başlasa da sayaç ve ertelemeler sürer.

use crate::*;
use carlui_core::sched::{self, Alarm, Reminder, Snooze, State, Timer, Which};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME, SND_LOOP, SND_NODEFAULT};

pub(crate) const TIMER_COUNT: usize = 30;
pub(crate) const TIMER_SCHED: usize = 34;

/// Ertele düğmesi ve kimse dokunmayınca kendiliğinden erteleme (sn).
const SNOOZE: i64 = 5 * 60;
/// Alarm bu kadar çaldıktan sonra kendiliğinden ertelenir.
const RING_MAX: Duration = Duration::from_secs(150);
/// Bu kadar kendiliğinden ertelemeden sonra alarm susar.
const AUTO_MAX: u8 = 3;

/// Alarm çalarken diğer bildirim sesleri onu kesmesin.
static RINGING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// (saniye, etiket)
    Start(u32, String),
    Stopwatch,
    Stop,
}

/// Çalmakta olan alarm.
struct Ring {
    id: u64,
    at: i64,
    label: String,
    auto: u8,
    since: Instant,
}

#[derive(Default)]
pub(crate) struct Clock {
    st: State,
    reminders: Vec<Reminder>,
    alarms: Vec<Alarm>,
    seen: [Option<SystemTime>; 2],
    loaded: [bool; 2],
    rings: Vec<Ring>,
    sounding: bool,
    /// Son çizilen sayaç metni.
    last: String,
}

impl Clock {
    pub(crate) fn any(&self) -> bool {
        self.st.countdown.is_some() || self.st.stopwatch.is_some()
    }

    fn running(&self) -> bool {
        [&self.st.countdown, &self.st.stopwatch].into_iter().flatten().any(|t| t.run.is_some())
    }

    pub(crate) fn ringing(&self) -> bool {
        !self.rings.is_empty()
    }

    /// Hapta saatin yerine geçen metin; önce geri sayım.
    pub(crate) fn pill(&self) -> Option<String> {
        let t = self.st.countdown.as_ref().or(self.st.stopwatch.as_ref())?;
        let g = if t.run.is_some() { "⏱" } else { "⏸" };
        let time = t.text(sched::utc_ms());
        Some(if t.label.is_empty() { format!("{g} {time}") } else { format!("{g} {time} · {}", t.label) })
    }

    pub(crate) fn rows(&self) -> Vec<island::TimerRow> {
        let now = sched::utc_ms();
        [(Which::Countdown, &self.st.countdown), (Which::Stopwatch, &self.st.stopwatch)]
            .into_iter()
            .filter_map(|(which, t)| t.as_ref().map(|t| island::TimerRow { which, time: t.text(now), label: t.label.clone(), paused: t.run.is_none() }))
            .collect()
    }

    pub(crate) fn alarm(&self) -> Option<island::AlarmView> {
        self.rings.first().map(|r| island::AlarmView { key: r.at ^ ((r.id as i64) << 40), time: sched::hm(r.at), label: r.label.clone(), more: self.rings.len() - 1 })
    }

    /// Dosyalar değiştiyse okur; ikisi de en az bir kez okunduysa true.
    fn reload(&mut self) -> bool {
        let (rf, af) = (sched::reminders_file(), sched::alarms_file());
        let (rs, al) = (sched::stamp(&rf), sched::stamp(&af));
        if !self.loaded[0] || rs != self.seen[0] {
            if let Some(v) = sched::load(&rf) {
                self.reminders = if installed("carlui-calendar.exe") { v } else { Vec::new() };
                self.seen[0] = rs;
                self.loaded[0] = true;
            }
        }
        if !self.loaded[1] || al != self.seen[1] {
            if let Some(v) = sched::load(&af) {
                self.alarms = if installed("carlui-clock.exe") { v } else { Vec::new() };
                self.seen[1] = al;
                self.loaded[1] = true;
            }
        }
        self.loaded == [true, true]
    }

    fn save(&self) {
        if let Err(e) = sched::save(&sched::state_file(), &self.st) {
            carlui_core::error!("saat durumu kaydedilemedi: {e}");
        }
    }
}

impl App {
    /// Açılışta önceki durumu geri getirir ve saniyelik bakışı başlatır.
    pub(crate) fn clock_restore(&mut self) {
        self.clock.st = sched::load(&sched::state_file()).unwrap_or_default();
        self.clock.st.fix_clock(sched::now());
        unsafe {
            SetTimer(self.island.hwnd, TIMER_SCHED, 1000, None);
        }
        self.clock_changed();
    }

    /// Sayaç başladı, durdu ya da silindi. Hemen kaydedilir: Carl Saat bu dosyayı izler.
    fn clock_changed(&mut self) {
        self.clock.save();
        unsafe {
            if self.clock.running() {
                SetTimer(self.island.hwnd, TIMER_COUNT, 250, None);
            } else {
                let _ = KillTimer(self.island.hwnd, TIMER_COUNT);
            }
        }
        if !self.clock.any() {
            self.timer_open = false;
        }
        self.clock.last.clear();
        self.refresh(true);
    }

    /// Aramadan gelen komut ("5dk çay", "kronometre", "zamanlayıcıyı durdur").
    pub(crate) fn timer_cmd(&mut self, cmd: Cmd) {
        info!("zamanlayıcı: {cmd:?}");
        let now = sched::utc_ms();
        match cmd {
            Cmd::Start(secs, label) => self.clock.st.countdown = Some(Timer::start(Some(secs as i64 * 1000), label, now)),
            Cmd::Stopwatch => self.clock.st.stopwatch = Some(Timer::start(None, String::new(), now)),
            Cmd::Stop => {
                self.clock.st.countdown = None;
                self.clock.st.stopwatch = None;
            }
        }
        self.clock_changed();
    }

    /// Carl Saat'ten ya da adadaki düğmelerden gelen komut.
    pub(crate) fn clock_cmd(&mut self, cmd: sched::Cmd) {
        info!("saat: {cmd:?}");
        let now = sched::utc_ms();
        match cmd {
            sched::Cmd::Countdown { secs: 0, .. } => return,
            sched::Cmd::Countdown { secs, label } => return self.timer_cmd(Cmd::Start(secs, label)),
            sched::Cmd::Stopwatch => return self.timer_cmd(Cmd::Stopwatch),
            sched::Cmd::Toggle(w) => {
                if let Some(t) = self.clock.st.slot(w) {
                    t.toggle(now);
                }
            }
            sched::Cmd::Reset(w) => *self.clock.st.slot(w) = None,
            sched::Cmd::Lap => {
                if let Some(t) = &mut self.clock.st.stopwatch {
                    t.lap(now);
                }
            }
            sched::Cmd::Snooze => return self.ring_stop(true),
            sched::Cmd::Dismiss => return self.ring_stop(false),
        }
        self.clock_changed();
    }

    /// Sayaç çalışırken saniyede dört kez: süre dolduysa bildirim, metin değiştiyse çizim.
    pub(crate) fn timer_tick(&mut self) {
        if self.clock.st.countdown.as_ref().is_some_and(|t| t.done(sched::utc_ms())) {
            let Some(t) = self.clock.st.countdown.take() else { return };
            self.clock_changed();
            chime();
            let label = t.label;
            let title = if label.is_empty() { t!("Süre doldu", "Time's up").to_string() } else { t!(format!("Süre doldu: {label}"), format!("Time's up: {label}")) };
            let human = carlui_launcher::timer::human((t.total.unwrap_or(0) / 1000) as u32);
            let body = t!(format!("{human} zamanlayıcı bitti"), format!("{human} timer finished"));
            self.deliver(Note { app: t!("Zamanlayıcı", "Timer").into(), aumid: String::new(), title, body, ..Default::default() }, true);
            return;
        }
        // Arama/pano açıkken sayaç görünmüyor; boşuna yeniden kurma.
        if matches!(self.island.view, View::Clock | View::Media | View::Date | View::Timer) {
            let text: String = self.clock.rows().into_iter().map(|r| r.time + "|").collect();
            if text != self.clock.last {
                self.clock.last = text;
                self.refresh(true);
            }
        }
    }

    /// Saniyede bir: vakti gelen hatırlatma ve alarmlar.
    pub(crate) fn sched_tick(&mut self) {
        if !self.clock.reload() {
            return;
        }
        let now = sched::now();
        self.clock.st.fix_clock(now);
        let from = self.clock.st.checked;
        let mut notes = Vec::new();
        let mut save = false;

        for r in self.clock.reminders.iter().filter(|r| r.due(from, now)) {
            let (_, m, d) = sched::date(r.at.div_euclid(sched::DAY));
            let time = sched::hm(r.at);
            let late = r.at.div_euclid(sched::DAY) != now.div_euclid(sched::DAY);
            let body = if late { t!(format!("{d} {} {time}", sched::month_name(m)), format!("{} {d}, {time}", sched::month_name(m))) } else { time };
            notes.push(Note { app: t!("Carl Takvim", "Carl Calendar").into(), title: r.text.clone(), body, ..Default::default() });
        }

        // (kimlik, vakit, etiket, kaçıncı kendiliğinden erteleme)
        let mut due: Vec<(u64, i64, String, u8)> = Vec::new();
        for a in &self.clock.alarms {
            let Some(at) = a.due(from, now) else { continue };
            if now - at <= sched::ALARM_LATE {
                due.push((a.id, at, a.label.clone(), 0));
            } else {
                notes.push(missed(at, &a.label));
            }
        }
        let (ready, rest): (Vec<Snooze>, Vec<Snooze>) = std::mem::take(&mut self.clock.st.snoozed).into_iter().partition(|s| s.at <= now);
        self.clock.st.snoozed = rest;
        for s in ready {
            save = true;
            // Bu arada silinen ya da kapatılan alarm yeniden çalmaz.
            let Some(a) = self.clock.alarms.iter().find(|a| a.id == s.id && a.on) else { continue };
            if now - s.at <= sched::ALARM_LATE {
                due.push((s.id, s.at, a.label.clone(), s.auto));
            } else {
                notes.push(missed(s.at, &a.label));
            }
        }

        let mut changed = false;
        for (id, at, label, auto) in due {
            save = true;
            if self.clock.rings.iter().any(|r| r.id == id) {
                continue;
            }
            info!("alarm çalıyor: {}", sched::hm(at));
            self.clock.rings.push(Ring { id, at, label, auto, since: Instant::now() });
            changed = true;
        }

        // Kimse dokunmadı: biraz sonra yeniden dene, en sonunda sus.
        let (old, live): (Vec<Ring>, Vec<Ring>) = std::mem::take(&mut self.clock.rings).into_iter().partition(|r| r.since.elapsed() > RING_MAX);
        self.clock.rings = live;
        for r in old {
            changed = true;
            save = true;
            if r.auto < AUTO_MAX {
                self.clock.st.snoozed.push(Snooze { id: r.id, at: now + SNOOZE, auto: r.auto + 1 });
            } else {
                notes.push(missed(r.at, &r.label));
            }
        }

        self.clock.st.checked = from.max(now);
        if save || !notes.is_empty() {
            self.clock.save();
        }
        if changed {
            self.ring_changed();
        }
        if !notes.is_empty() {
            info!("takvim: {} bildirim", notes.len());
            chime();
        }
        for n in notes {
            self.deliver(n, true);
        }
    }

    /// Öndeki alarmı ertele ya da kapat.
    pub(crate) fn ring_stop(&mut self, snooze: bool) {
        if self.clock.rings.is_empty() {
            return;
        }
        let r = self.clock.rings.remove(0);
        info!("alarm {}", if snooze { "ertelendi" } else { "kapatıldı" });
        if snooze {
            self.clock.st.snoozed.push(Snooze { id: r.id, at: sched::now() + SNOOZE, auto: 0 });
        }
        self.clock.save();
        self.ring_changed();
    }

    /// Çalan alarmlar değişti: ses, kartın ekranı ve görünüm.
    pub(crate) fn ring_changed(&mut self) {
        let on = self.clock.ringing();
        if on != self.clock.sounding {
            self.clock.sounding = on;
            RINGING.store(on, Ordering::Relaxed);
            ring_sound(on);
        }
        if on {
            if self.exclusive {
                // Özel tam ekran oyunun üstüne çizilmez; kart diğer ekrana gider.
                if let Some(mon) = gamescreen::osd_monitor(&self.cfg, &self.game_monitor).filter(|m| *m != self.mon) {
                    self.move_to(mon);
                }
            }
            if self.fullscreen && self.alarm_visible() {
                unsafe {
                    let _ = SetWindowPos(self.island.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        } else if !self.exclusive {
            self.restore_monitor();
        }
        self.refresh(true);
    }

    /// Çalan alarm kartı çizilebilir mi? Özel tam ekranda yalnızca başka ekran varsa.
    pub(crate) fn alarm_visible(&self) -> bool {
        self.clock.ringing() && (!self.exclusive || gamescreen::osd_monitor(&self.cfg, &self.game_monitor).is_some())
    }
}

/// Uygulama kurucuda seçilmediyse kayıtları sessiz kalır: kapatacak pencere
/// yokken tekrarlı alarm çalmasın. Yeniden kurulunca ada da yeniden başlar.
fn installed(exe: &str) -> bool {
    std::env::current_exe().is_ok_and(|p| p.with_file_name(exe).exists())
}

fn missed(at: i64, label: &str) -> Note {
    let time = sched::hm(at);
    let body = if label.is_empty() { time } else { format!("{time} · {label}") };
    Note { app: t!("Carl Saat", "Carl Clock").into(), title: t!("Kaçırılan alarm", "Missed alarm").into(), body, ..Default::default() }
}

/// Alarm sesini döngüde başlatır ya da susturur.
fn ring_sound(on: bool) {
    unsafe {
        if !on {
            let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
            return;
        }
        let wav = carlui_core::config::expand_env("%SystemRoot%\\Media\\Alarm01.wav");
        if std::path::Path::new(&wav).is_file() {
            let _ = PlaySoundW(&windows::core::HSTRING::from(wav.as_str()), None, SND_FILENAME | SND_LOOP | SND_ASYNC | SND_NODEFAULT);
        } else {
            let _ = PlaySoundW(w!("SystemNotification"), None, SND_ALIAS | SND_LOOP | SND_ASYNC);
        }
    }
}

/// Sistem bildirim sesi.
fn chime() {
    if RINGING.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        let _ = PlaySoundW(w!("SystemNotification"), None, SND_ALIAS | SND_ASYNC);
    }
}

/// Bildirim sesi olarak seçilen .wav dosyasını çalar; dosya yoksa sistem bildirim sesi.
pub(crate) fn play_file(path: &str) {
    let path = carlui_core::config::expand_env(path.trim());
    if path.is_empty() || !std::path::Path::new(&path).is_file() {
        return chime();
    }
    if RINGING.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        let _ = PlaySoundW(&windows::core::HSTRING::from(path.as_str()), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
    }
}
