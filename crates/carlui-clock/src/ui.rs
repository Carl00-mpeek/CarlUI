//! Saat penceresi: Alarm, Kronometre ve Geri sayım sekmeleri.

use crate::field::Field;
use carlui_core::sched::{self, Alarm, Cmd, State, Timer, Which, DAY};
use carlui_ui::{
    paint::{Align, Painter, GREEN, ORANGE, R, TEXT},
    view::{self, Ctx, Opts, View},
};
use std::time::{Duration, Instant, SystemTime};
use windows::core::Result;

pub const CLASS: &str = "CarlClock";
const PAD: f32 = 16.0;
const HEAD: f32 = 62.0;
const ROW: f32 = 60.0;
const EDITOR: f32 = 178.0;
const LAP: f32 = 30.0;
const PRESETS: [u32; 8] = [1, 3, 5, 10, 15, 30, 45, 60];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Alarm,
    Stopwatch,
    Countdown,
}

#[derive(Clone, Debug)]
pub enum A {
    Nothing,
    Tab(Tab),
    /// Kutuya odaklan (0: saat/süre, 1: etiket).
    Focus(usize),
    Day(u8),
    Edit(u64),
    Delete(u64),
    On(u64),
    Save,
    Cancel,
    Preset(u32),
    StartCountdown,
    Send(Cmd),
}

struct Ui {
    tab: Tab,
    alarms: Vec<Alarm>,
    state: State,
    stamp: Option<SystemTime>,
    /// Son komutun gittiği an; adanın yanıtı gelene kadar sık bakılır.
    sent: Option<Instant>,
    /// Alarm kutuları: saat ve etiket.
    alarm: [Field; 2],
    days: u8,
    edit: Option<u64>,
    /// Geri sayım kutuları: süre ve etiket.
    count: [Field; 2],
    focus: usize,
    scroll: usize,
    note: Option<(String, bool, Instant)>,
}

/// "5" → 5 dk, "5:30" → 5 dk 30 sn, "1:30:00" → 1,5 saat.
fn parse_span(s: &str) -> Option<u32> {
    let parts = s.trim().split(':').map(|p| p.trim().parse::<u32>().ok()).collect::<Option<Vec<_>>>()?;
    let secs = match parts[..] {
        [m] => m.checked_mul(60)?,
        [m, s] if s < 60 => m.checked_mul(60)?.checked_add(s)?,
        [h, m, s] if m < 60 && s < 60 => h.checked_mul(3600)?.checked_add(m * 60 + s)?,
        _ => return None,
    };
    (1..=99 * 3600).contains(&secs).then_some(secs)
}

fn days_text(days: u8) -> String {
    match days {
        0x7F => t!("Her gün", "Every day").into(),
        0x1F => t!("Hafta içi", "Weekdays").into(),
        0x60 => t!("Hafta sonu", "Weekends").into(),
        _ => (0..7).filter(|d| days >> d & 1 == 1).map(sched::day_name).collect::<Vec<_>>().join(", "),
    }
}

/// Alarmın altındaki açıklama: günler ya da tek seferin günü.
fn when(a: &Alarm, now: i64) -> String {
    if a.days != 0 {
        return days_text(a.days);
    }
    if !a.active(now) {
        return t!("Bir kez", "Once").into();
    }
    let day = a.next(a.since) / DAY;
    if day == now / DAY { t!("Bir kez, bugün", "Once, today") } else { t!("Bir kez, yarın", "Once, tomorrow") }.into()
}

/// Kurulan alarma ne kadar kaldığı.
fn left(secs: i64) -> String {
    let m = (secs + 59) / 60;
    let (h, m) = (m / 60, m % 60);
    if h >= 48 {
        return t!(format!("{} gün sonra çalacak", h / 24), format!("Rings in {} days", h / 24));
    }
    match (h, m) {
        (0, m) => t!(format!("{m} dk sonra çalacak"), format!("Rings in {m} min")),
        (h, 0) => t!(format!("{h} sa sonra çalacak"), format!("Rings in {h} h")),
        (h, m) => t!(format!("{h} sa {m} dk sonra çalacak"), format!("Rings in {h} h {m} min")),
    }
}

/// Akan rakamlar titremesin diye her rakam eşit genişlikte çizilir.
fn digits(p: &mut Painter<A>, s: &str, r: R, size: f32) {
    let wide = p.fonts.width("0", size, true);
    let cell = |c: char| if c.is_ascii_digit() { wide } else { wide * 0.5 };
    let mut x = r.x + (r.w - s.chars().map(cell).sum::<f32>()) / 2.0;
    for c in s.chars() {
        let w = cell(c);
        p.text(&c.to_string(), R::new(x - wide, r.y, w + wide * 2.0, r.h), size, true, TEXT, 0.97, Align::Center);
        x += w;
    }
}

impl Ui {
    fn new(now: i64) -> Self {
        let mut ui = Self {
            tab: Tab::Alarm,
            alarms: sched::load(&sched::alarms_file()).unwrap_or_default(),
            state: State::default(),
            stamp: None,
            sent: None,
            alarm: [Field::default(), Field::default()],
            days: 0,
            edit: None,
            count: [Field::new("5"), Field::default()],
            focus: 0,
            scroll: 0,
            note: None,
        };
        ui.reset(now);
        ui.reload();
        // Çalışan bir sayaç varsa doğrudan onun sekmesi açılır.
        if ui.state.countdown.is_some() {
            ui.tab = Tab::Countdown;
        } else if ui.state.stopwatch.is_some() {
            ui.tab = Tab::Stopwatch;
        }
        ui
    }

    fn reload(&mut self) {
        let file = sched::state_file();
        let stamp = sched::stamp(&file);
        if stamp != self.stamp {
            if let Some(s) = sched::load(&file) {
                self.state = s;
                self.stamp = stamp;
            }
        }
    }

    /// Adanın yazdığı durumu alır, eskiyen notu kaldırır. Yalnızca `tick`'te
    /// yapılamaz: sürekli çizim sürerken Windows WM_TIMER'ı hiç iletmez.
    fn poll(&mut self) {
        self.reload();
        if self.note.as_ref().is_some_and(|(_, _, t)| t.elapsed() > Duration::from_secs(5)) {
            self.note = None;
        }
    }

    fn say(&mut self, s: impl Into<String>, warn: bool) {
        self.note = Some((s.into(), warn, Instant::now()));
    }

    /// Düzenleme kutularını yeni alarm için boşaltır.
    fn reset(&mut self, now: i64) {
        let next = (now / 3600 + 1) * 3600;
        self.alarm = [Field::rename(&sched::hm(next), true), Field::default()];
        self.days = 0;
        self.edit = None;
        self.focus = 0;
    }

    fn store(&mut self, new: Vec<Alarm>) -> bool {
        let old = std::mem::replace(&mut self.alarms, new);
        self.alarms.sort_by_key(|a| (a.hour, a.min));
        if let Err(e) = sched::save(&sched::alarms_file(), &self.alarms) {
            error!("alarmlar yazılamadı: {e}");
            self.alarms = old;
            self.say(t!("Kaydedilemedi.", "Couldn't save."), true);
            return false;
        }
        true
    }

    fn save(&mut self) {
        let Some((hour, min)) = sched::parse_hm(&self.alarm[0].text) else {
            self.focus = 0;
            return self.say(t!("Saati 07:30 gibi yaz.", "Type the time like 07:30."), true);
        };
        let now = sched::now();
        let mut new = self.alarms.clone();
        let id = self.edit.filter(|id| new.iter().any(|a| a.id == *id)).unwrap_or_else(|| sched::new_id(new.iter().map(|a| a.id)));
        let a = Alarm { id, hour, min, days: self.days, label: self.alarm[1].text.trim().to_string(), on: true, since: now };
        let next = a.next(now) - now;
        new.retain(|x| x.id != id);
        new.push(a);
        if self.store(new) {
            self.reset(now);
            self.say(left(next), false);
        }
    }

    fn switch(&mut self, id: u64) {
        let now = sched::now();
        let mut new = self.alarms.clone();
        let Some(a) = new.iter_mut().find(|a| a.id == id) else { return };
        a.on = !a.active(now);
        a.since = now;
        let next = a.on.then(|| a.next(now) - now);
        if self.store(new) {
            if let Some(n) = next {
                self.say(left(n), false);
            }
        }
    }

    fn delete(&mut self, id: u64) {
        let new = self.alarms.iter().filter(|a| a.id != id).cloned().collect();
        if self.store(new) && self.edit == Some(id) {
            self.reset(sched::now());
        }
    }

    fn send(&mut self, c: Cmd) {
        if c.send() {
            self.sent = Some(Instant::now());
        } else {
            self.say(t!("CarlUI çalışmıyor; önce CarlUI'yi başlat.", "CarlUI isn't running; start CarlUI first."), true);
        }
    }

    fn countdown(&mut self, secs: u32) {
        let label = self.count[1].text.trim().to_string();
        self.send(Cmd::Countdown { secs, label });
    }

    fn start_countdown(&mut self) {
        match parse_span(&self.count[0].text) {
            Some(s) => self.countdown(s),
            None => {
                self.focus = 0;
                self.say(t!("Süreyi dakika (5) ya da 5:30 gibi yaz.", "Type minutes (5) or 5:30."), true);
            }
        }
    }

    fn field(&mut self) -> Option<&mut Field> {
        match self.tab {
            Tab::Alarm => Some(&mut self.alarm[self.focus]),
            Tab::Countdown if self.state.countdown.is_none() => Some(&mut self.count[self.focus]),
            _ => None,
        }
    }

    fn set_tab(&mut self, t: Tab) {
        self.tab = t;
        self.focus = 0;
        self.scroll = 0;
        self.note = None;
    }

    fn paint_note(&self, p: &mut Painter<A>, r: R, idle: &str) {
        match &self.note {
            Some((s, warn, _)) => p.text(s, r, 12.0, false, if *warn { ORANGE } else { GREEN }, 0.95, Align::Center),
            None => p.text(idle, r, 12.0, false, TEXT, 0.45, Align::Center),
        }
    }

    fn paint_alarms(&mut self, p: &mut Painter<A>, r: R, now: i64) {
        let list = R::new(r.x, r.y, r.w, r.h - EDITOR - 10.0);
        p.card(list);
        let rows = (((list.h - 12.0) / ROW) as usize).max(1);
        self.scroll = self.scroll.min(self.alarms.len().saturating_sub(rows));
        if self.alarms.is_empty() {
            p.text(t!("Henüz alarm yok.", "No alarms yet."), list, 13.0, false, TEXT, 0.45, Align::Center);
        }
        for (i, a) in self.alarms.iter().skip(self.scroll).take(rows).enumerate() {
            let c = R::new(list.x + 6.0, list.y + 6.0 + i as f32 * ROW, list.w - 12.0, ROW - 4.0);
            let on = a.active(now);
            let hot = p.hover(c);
            if self.edit == Some(a.id) {
                p.round(c, 6.0, p.accent, 0.18);
            } else if hot {
                p.round(c, 6.0, 0xFFFFFF, 0.07);
            }
            let alpha = if on { 0.95 } else { 0.45 };
            p.text(&format!("{:02}:{:02}", a.hour, a.min), R::new(c.x + 12.0, c.y, 84.0, c.h), 24.0, true, TEXT, alpha, Align::Left);
            let x = c.x + 104.0;
            let w = c.right() - 92.0 - x;
            let snoozed = self.state.snoozed.iter().find(|s| s.id == a.id);
            let sub = match snoozed {
                Some(s) => t!(format!("Ertelendi: {}", sched::hm(s.at)), format!("Snoozed until {}", sched::hm(s.at))),
                None => when(a, now),
            };
            let color = if snoozed.is_some() { ORANGE } else { TEXT };
            if a.label.is_empty() {
                p.text(&sub, R::new(x, c.y, w, c.h), 13.0, false, color, alpha * 0.8, Align::Left);
            } else {
                p.text(&a.label, R::new(x, c.y + 8.0, w, 21.0), 14.0, false, TEXT, alpha, Align::Left);
                p.text(&sub, R::new(x, c.y + 29.0, w, 18.0), 12.0, false, color, alpha * 0.7, Align::Left);
            }
            p.hit(c, A::Edit(a.id));
            p.switch(c.right() - 82.0, c.y + (c.h - 18.0) / 2.0, on, true, A::On(a.id));
            let del = R::new(c.right() - 36.0, c.y + (c.h - 28.0) / 2.0, 28.0, 28.0);
            let over = p.hover(del);
            if over {
                p.round(del, 6.0, 0xFFFFFF, 0.10);
            }
            p.glyph('\u{E74D}', del, 13.0, TEXT, if over { 0.95 } else if hot { 0.6 } else { 0.35 });
            p.hit(del, A::Delete(a.id));
        }
        if self.alarms.len() > self.scroll + rows {
            p.glyph('\u{E70D}', R::new(list.x, list.bottom() - 13.0, list.w, 12.0), 9.0, TEXT, 0.5);
        }
        self.paint_editor(p, R::new(r.x, r.bottom() - EDITOR, r.w, EDITOR));
    }

    fn paint_editor(&self, p: &mut Painter<A>, e: R) {
        p.card(e);
        let edit = self.edit.is_some();
        let (x, w) = (e.x + 12.0, e.w - 24.0);
        p.text(if edit { t!("Alarmı düzenle", "Edit alarm") } else { t!("Yeni alarm", "New alarm") }, R::new(x, e.y + 8.0, w, 20.0), 12.0, true, TEXT, 0.6, Align::Left);
        self.alarm[0].paint(p, R::new(x, e.y + 32.0, 76.0, 34.0), self.focus == 0, "07:30", A::Focus(0));
        self.alarm[1].paint(p, R::new(x + 84.0, e.y + 32.0, w - 84.0, 34.0), self.focus == 1, t!("Etiket (isteğe bağlı)", "Label (optional)"), A::Focus(1));
        // Hiç gün seçilmezse alarm bir kez çalar.
        let dw = (w - 6.0 * 6.0) / 7.0;
        for d in 0..7u8 {
            let b = R::new(x + d as f32 * (dw + 6.0), e.y + 74.0, dw, 30.0);
            let on = self.days >> d & 1 == 1;
            let hot = p.hover(b);
            if on {
                p.round(b, 15.0, p.accent, if hot { 0.9 } else { 1.0 });
            } else {
                p.round(b, 15.0, 0xFFFFFF, if hot { 0.14 } else { 0.07 });
            }
            p.text(sched::day_name(d as u32), b, 12.0, on, if on { 0x000000 } else { TEXT }, if on { 0.9 } else { 0.75 }, Align::Center);
            p.hit(b, A::Day(d));
        }
        let y = e.y + 112.0;
        if edit {
            let bw = (w - 8.0) / 2.0;
            p.button(R::new(x, y, bw, 32.0), Some('\u{E74E}'), t!("Kaydet", "Save"), A::Save, true, false);
            p.button(R::new(x + bw + 8.0, y, bw, 32.0), None, t!("Vazgeç", "Cancel"), A::Cancel, true, false);
        } else {
            p.button(R::new(x, y, w, 32.0), Some('\u{E710}'), t!("Alarm kur", "Set alarm"), A::Save, true, false);
        }
        let idle = if self.days == 0 { t!("Gün seçilmezse bir kez çalar.", "Rings once if no day is picked.").to_string() } else { days_text(self.days) };
        self.paint_note(p, R::new(x, e.bottom() - 28.0, w, 20.0), &idle);
    }

    /// Duraklat/sürdür ve sıfırla düğmeleri.
    fn paint_controls(p: &mut Painter<A>, r: R, which: Which, t: &Timer) {
        let bw = (r.w - 8.0) / 2.0;
        let (g, s) = if t.run.is_some() { ('\u{E769}', t!("Duraklat", "Pause")) } else { ('\u{E768}', t!("Sürdür", "Resume")) };
        p.button(R::new(r.x, r.y, bw, r.h), Some(g), s, A::Send(Cmd::Toggle(which)), true, false);
        p.button(R::new(r.x + bw + 8.0, r.y, bw, r.h), Some('\u{E72C}'), t!("Sıfırla", "Reset"), A::Send(Cmd::Reset(which)), true, false);
    }

    fn paint_stopwatch(&mut self, p: &mut Painter<A>, r: R, ms: i64) {
        let top = R::new(r.x, r.y, r.w, 196.0);
        p.card(top);
        let t = self.state.stopwatch.clone();
        digits(p, &sched::clock_cs(t.as_ref().map_or(0, |t| t.shown(ms))), R::new(top.x, top.y + 22.0, top.w, 76.0), 52.0);
        let b = R::new(top.x + 12.0, top.y + 112.0, top.w - 24.0, 36.0);
        match &t {
            None => p.button(b, Some('\u{E768}'), t!("Başlat", "Start"), A::Send(Cmd::Stopwatch), true, false),
            Some(t) => {
                let lw = (b.w - 8.0) / 3.0;
                p.button(R::new(b.x, b.y, lw, b.h), Some('\u{E7C1}'), t!("Tur", "Lap"), A::Send(Cmd::Lap), t.run.is_some(), false);
                Self::paint_controls(p, R::new(b.x + lw + 8.0, b.y, b.w - lw - 8.0, b.h), Which::Stopwatch, t);
            }
        }
        self.paint_note(p, R::new(b.x, top.bottom() - 32.0, b.w, 20.0), t!("Boşluk: başlat, duraklat. L: tur.", "Space: start, pause. L: lap."));

        let list = R::new(r.x, top.bottom() + 10.0, r.w, r.bottom() - top.bottom() - 10.0);
        p.card(list);
        let laps = t.map(|t| t.laps).unwrap_or_default();
        if laps.is_empty() {
            p.text(t!("Tur yok.", "No laps."), list, 13.0, false, TEXT, 0.45, Align::Center);
            return;
        }
        let rows = (((list.h - 12.0) / LAP) as usize).max(1);
        self.scroll = self.scroll.min(laps.len().saturating_sub(rows));
        // En son tur üstte: tur no, turun süresi, toplam.
        for (i, n) in (0..laps.len()).rev().skip(self.scroll).take(rows).enumerate() {
            let c = R::new(list.x + 16.0, list.y + 6.0 + i as f32 * LAP, list.w - 32.0, LAP);
            let lap = laps[n] - if n > 0 { laps[n - 1] } else { 0 };
            p.text(&t!(format!("Tur {}", n + 1), format!("Lap {}", n + 1)), c, 13.0, false, TEXT, 0.6, Align::Left);
            p.text(&sched::clock_cs(lap), c, 14.0, true, TEXT, 0.95, Align::Center);
            p.text(&sched::clock_cs(laps[n]), c, 13.0, false, TEXT, 0.6, Align::Right);
        }
    }

    fn paint_countdown(&self, p: &mut Painter<A>, r: R, ms: i64) {
        if let Some(t) = &self.state.countdown {
            let c = R::new(r.x, r.y, r.w, 224.0);
            p.card(c);
            let name = if t.label.is_empty() { t!("Geri sayım", "Countdown") } else { &t.label };
            p.text(name, R::new(c.x + 16.0, c.y + 14.0, c.w - 32.0, 22.0), 14.0, false, TEXT, 0.7, Align::Center);
            digits(p, &t.text(ms), R::new(c.x, c.y + 38.0, c.w, 76.0), 52.0);
            let total = t.total.unwrap_or(1).max(1);
            p.bar(R::new(c.x + 16.0, c.y + 124.0, c.w - 32.0, 6.0), t.shown(ms) as f32 / total as f32, p.accent);
            Self::paint_controls(p, R::new(c.x + 12.0, c.y + 146.0, c.w - 24.0, 36.0), Which::Countdown, t);
            self.paint_note(p, R::new(c.x + 12.0, c.bottom() - 32.0, c.w - 24.0, 20.0), t!("Süre dolunca ada haber verir.", "The island tells you when it's done."));
            return;
        }
        let c = R::new(r.x, r.y, r.w, 224.0);
        p.card(c);
        let (x, w) = (c.x + 12.0, c.w - 24.0);
        let bw = (w - 3.0 * 8.0) / 4.0;
        for (i, m) in PRESETS.iter().enumerate() {
            let b = R::new(x + (i % 4) as f32 * (bw + 8.0), c.y + 12.0 + (i / 4) as f32 * 44.0, bw, 36.0);
            p.button(b, None, &t!(format!("{m} dk"), format!("{m} min")), A::Preset(m * 60), true, false);
        }
        self.count[0].paint(p, R::new(x, c.y + 104.0, 86.0, 34.0), self.focus == 0, "5:30", A::Focus(0));
        self.count[1].paint(p, R::new(x + 94.0, c.y + 104.0, w - 94.0, 34.0), self.focus == 1, t!("Etiket (isteğe bağlı)", "Label (optional)"), A::Focus(1));
        p.button(R::new(x, c.y + 148.0, w, 34.0), Some('\u{E768}'), t!("Başlat", "Start"), A::StartCountdown, true, false);
        self.paint_note(p, R::new(x, c.bottom() - 32.0, w, 20.0), t!("Süre: 5 (dakika), 5:30 ya da 1:30:00", "Length: 5 (minutes), 5:30 or 1:30:00"));
    }
}

impl View for Ui {
    type A = A;

    fn paint(&mut self, p: &mut Painter<A>, w: f32, h: f32) {
        self.poll();
        p.hit(R::new(0.0, 0.0, w, h), A::Nothing);
        let tabs = [
            (t!("Alarm", "Alarm"), A::Tab(Tab::Alarm)),
            (t!("Kronometre", "Stopwatch"), A::Tab(Tab::Stopwatch)),
            (t!("Geri sayım", "Countdown"), A::Tab(Tab::Countdown)),
        ];
        p.segments(R::new(PAD, 14.0, w - PAD * 2.0, 36.0), &tabs, self.tab as usize);
        let body = R::new(PAD, HEAD, w - PAD * 2.0, h - HEAD - PAD);
        match self.tab {
            Tab::Alarm => self.paint_alarms(p, body, sched::now()),
            Tab::Stopwatch => self.paint_stopwatch(p, body, sched::utc_ms()),
            Tab::Countdown => self.paint_countdown(p, body, sched::utc_ms()),
        }
    }

    fn click(&mut self, a: A, _ctx: &mut Ctx) {
        match a {
            A::Nothing => {}
            A::Tab(t) => self.set_tab(t),
            A::Focus(i) => self.focus = i,
            A::Day(d) => self.days ^= 1 << d,
            A::Edit(id) => {
                if let Some(a) = self.alarms.iter().find(|a| a.id == id) {
                    self.alarm = [Field::rename(&format!("{:02}:{:02}", a.hour, a.min), true), Field::new(&a.label)];
                    self.days = a.days;
                    self.edit = Some(id);
                    self.focus = 0;
                }
            }
            A::Delete(id) => self.delete(id),
            A::On(id) => self.switch(id),
            A::Save => self.save(),
            A::Cancel => self.reset(sched::now()),
            A::Preset(s) => self.countdown(s),
            A::StartCountdown => self.start_countdown(),
            A::Send(c) => self.send(c),
        }
    }

    fn key(&mut self, vk: u16, _ctx: &mut Ctx) -> bool {
        let typing = self.field().is_some();
        match vk {
            0x1B if self.tab == Tab::Alarm && self.edit.is_some() => self.reset(sched::now()),
            0x09 if view::ctrl() => self.set_tab(match self.tab {
                Tab::Alarm => Tab::Stopwatch,
                Tab::Stopwatch => Tab::Countdown,
                Tab::Countdown => Tab::Alarm,
            }),
            0x09 if typing => self.focus ^= 1,
            0x0D if self.tab == Tab::Alarm => self.save(),
            0x0D if typing => self.start_countdown(),
            // Yazı kutusu yokken boşluk başlatır/duraklatır, L tur alır.
            0x20 if !typing => {
                let w = if self.tab == Tab::Countdown { Which::Countdown } else { Which::Stopwatch };
                let cmd = if self.state.slot(w).is_some() { Cmd::Toggle(w) } else { Cmd::Stopwatch };
                self.send(cmd);
            }
            0x4C if self.tab == Tab::Stopwatch => self.send(Cmd::Lap),
            _ => return self.field().is_some_and(|f| f.key(vk, view::ctrl())),
        }
        true
    }

    fn char(&mut self, c: char, _ctx: &mut Ctx) {
        if view::ctrl() || c.is_control() {
            return;
        }
        if let Some(f) = self.field() {
            f.char(c);
        }
    }

    fn wheel(&mut self, delta: f32, _at: (f32, f32), _ctx: &mut Ctx) {
        self.scroll = if delta > 0.0 { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.poll();
    }

    /// Kronometrenin salisesi akarken sürekli çizilir; geri sayıma `tick` yeter.
    fn animating(&self) -> bool {
        let flowing = self.tab == Tab::Stopwatch && self.state.stopwatch.as_ref().is_some_and(|t| t.run.is_some());
        flowing || self.sent.is_some_and(|t| t.elapsed() < Duration::from_millis(400))
    }
}

pub fn run(at: Option<(i32, i32)>) -> Result<()> {
    let ui = Ui::new(sched::now());
    view::run(ui, Opts { title: t!("Carl Saat", "Carl Clock").into(), w: 460.0, h: 620.0, at, resizable: true, timer_ms: 100, class: CLASS, ..Default::default() })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans() {
        assert_eq!(parse_span("5"), Some(300));
        assert_eq!(parse_span(" 5:30 "), Some(330));
        assert_eq!(parse_span("1:30:00"), Some(5400));
        assert_eq!(parse_span("0"), None);
        assert_eq!(parse_span("5:75"), None);
        assert_eq!(parse_span("99999999999"), None);
        assert_eq!(parse_span("4294967295:1:1"), None);
        assert_eq!(parse_span("bes"), None);
    }
}
