//! Takvim penceresi: solda ay ızgarası, sağda seçili günün hatırlatmaları ve
//! ekleme/düzenleme kutuları.

use crate::field::Field;
use carlui_core::sched::{self, Reminder, DAY};
use carlui_ui::{
    paint::{Align, Painter, GREEN, ORANGE, R, TEXT},
    view::{self, Ctx, Opts, View},
};
use std::time::{Duration, Instant};
use windows::core::Result;

pub const CLASS: &str = "CarlCalendar";
const PAD: f32 = 16.0;
const HEAD: f32 = 60.0;
const SIDE: f32 = 320.0;
const ROW: f32 = 46.0;
const EDITOR: f32 = 138.0;

#[derive(Clone, Debug)]
pub enum A {
    Nothing,
    Month(i32),
    Today,
    Day(i64),
    Edit(u64),
    Delete(u64),
    Time,
    Text,
    Save,
    Cancel,
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Time,
    Text,
}

struct Ui {
    items: Vec<Reminder>,
    /// Görünen ay.
    year: i32,
    month: u32,
    /// Seçili gün (1970'ten beri gün).
    day: i64,
    time: Field,
    text: Field,
    focus: Focus,
    edit: Option<u64>,
    scroll: usize,
    rows: usize,
    side: R,
    /// Kısa bilgi satırı, uyarı mı, ne zaman yazıldı.
    note: Option<(String, bool, Instant)>,
}

fn full_day(wd: u32) -> &'static str {
    let i = (wd % 7) as usize;
    t!(["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"][i], ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][i])
}

fn title(day: i64) -> String {
    let (_, m, d) = sched::date(day);
    let (month, wd) = (sched::month_name(m), full_day(sched::weekday(day)));
    t!(format!("{d} {month} {wd}"), format!("{wd}, {month} {d}"))
}

/// Yeni hatırlatma için önerilen saat: bugünse sıradaki tam saat, değilse 09:00.
fn suggest(day: i64, now: i64) -> String {
    let next = (now / 3600 + 1) * 3600;
    if day == now / DAY && next / DAY == day { sched::hm(next) } else { "09:00".into() }
}

/// `by` ay ileri/geri.
fn shift(y: i32, m: u32, by: i32) -> (i32, u32) {
    let n = y * 12 + m as i32 - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) as u32 + 1)
}

/// Aynı gün numarasıyla `by` ay öteki gün (31 Ocak → 28 Şubat).
fn shift_day(day: i64, by: i32) -> i64 {
    let (y, m, d) = sched::date(day);
    let (y, m) = shift(y, m, by);
    sched::days(y, m, d.min(sched::month_len(y, m)))
}

impl Ui {
    fn new(now: i64) -> Self {
        let day = now / DAY;
        let (year, month, _) = sched::date(day);
        let mut items: Vec<Reminder> = sched::load(&sched::reminders_file()).unwrap_or_default();
        items.sort_by_key(|r| r.at);
        Self { items, year, month, day, time: Field::new(&suggest(day, now)), text: Field::default(), focus: Focus::Text, edit: None, scroll: 0, rows: 1, side: R::default(), note: None }
    }

    fn say(&mut self, s: &str, warn: bool) {
        self.note = Some((s.to_string(), warn, Instant::now()));
    }

    fn of_day(&self, day: i64) -> impl Iterator<Item = &Reminder> {
        self.items.iter().filter(move |r| r.at.div_euclid(DAY) == day)
    }

    fn show_month(&mut self, by: i32) {
        (self.year, self.month) = shift(self.year, self.month, by);
    }

    fn select(&mut self, day: i64) {
        if day != self.day {
            self.scroll = 0;
            // Yarım kalmış yazı kaybolmasın: yalnızca boşken saat önerisi yenilenir.
            if self.edit.is_none() && self.text.text.trim().is_empty() {
                self.time = Field::new(&suggest(day, sched::now()));
            }
        }
        self.day = day;
        (self.year, self.month, _) = sched::date(day);
    }

    fn reset(&mut self) {
        self.edit = None;
        self.text = Field::default();
        self.time = Field::new(&suggest(self.day, sched::now()));
        self.focus = Focus::Text;
    }

    /// Listeyi yazar; yazılamazsa eski haline döner.
    fn store(&mut self, new: Vec<Reminder>) -> bool {
        let old = std::mem::replace(&mut self.items, new);
        self.items.sort_by_key(|r| r.at);
        if let Err(e) = sched::save(&sched::reminders_file(), &self.items) {
            error!("hatırlatmalar yazılamadı: {e}");
            self.items = old;
            self.say(t!("Kaydedilemedi.", "Couldn't save."), true);
            return false;
        }
        true
    }

    fn save(&mut self) {
        let text = self.text.text.trim().to_string();
        if text.is_empty() {
            self.focus = Focus::Text;
            return self.say(t!("Önce notu yaz.", "Write the note first."), true);
        }
        let Some((h, m)) = sched::parse_hm(&self.time.text) else {
            self.focus = Focus::Time;
            return self.say(t!("Saati 14:30 gibi yaz.", "Type the time like 14:30."), true);
        };
        let now = sched::now();
        let at = self.day * DAY + h as i64 * 3600 + m as i64 * 60;
        if at <= now {
            self.focus = Focus::Time;
            return self.say(t!("Bu saat geçti; ileri bir saat seç.", "That time has passed; pick a later one."), true);
        }
        let mut new = self.items.clone();
        match self.edit.and_then(|id| new.iter_mut().find(|r| r.id == id)) {
            Some(r) => *r = Reminder { id: r.id, at, text, since: now },
            None => new.push(Reminder { id: sched::new_id(new.iter().map(|r| r.id)), at, text, since: now }),
        }
        if self.store(new) {
            let left = t!(format!("Kaydedildi: {}", sched::hm(at)), format!("Saved: {}", sched::hm(at)));
            self.reset();
            self.say(&left, false);
        }
    }

    fn delete(&mut self, id: u64) {
        let new = self.items.iter().filter(|r| r.id != id).cloned().collect();
        if self.store(new) {
            if self.edit == Some(id) {
                self.reset();
            }
            self.say(t!("Silindi.", "Deleted."), false);
        }
    }

    fn field(&mut self) -> &mut Field {
        match self.focus {
            Focus::Time => &mut self.time,
            Focus::Text => &mut self.text,
        }
    }

    fn paint_head(&self, p: &mut Painter<A>, w: f32) {
        let name = format!("{} {}", sched::month_name(self.month), self.year);
        p.text(&name, R::new(PAD + 4.0, 14.0, 260.0, 32.0), 20.0, true, TEXT, 0.95, Align::Left);
        let x = w - PAD - SIDE - 12.0;
        p.button(R::new(x - 32.0, 15.0, 32.0, 30.0), Some('\u{E76C}'), "", A::Month(1), true, false);
        p.button(R::new(x - 104.0, 15.0, 66.0, 30.0), None, t!("Bugün", "Today"), A::Today, true, false);
        p.button(R::new(x - 142.0, 15.0, 32.0, 30.0), Some('\u{E76B}'), "", A::Month(-1), true, false);
    }

    fn paint_month(&self, p: &mut Painter<A>, r: R, now: i64) {
        p.card(r);
        let g = R::new(r.x + 8.0, r.y + 30.0, r.w - 16.0, r.h - 38.0);
        let (cw, ch) = (g.w / 7.0, g.h / 6.0);
        for i in 0..7 {
            p.text(sched::day_name(i), R::new(g.x + cw * i as f32, r.y + 6.0, cw, 22.0), 12.0, false, TEXT, 0.5, Align::Center);
        }
        let first = sched::days(self.year, self.month, 1);
        let start = first - sched::weekday(first) as i64;
        let today = now / DAY;
        for i in 0..42i64 {
            let day = start + i;
            let (_, m, d) = sched::date(day);
            let c = R::new(g.x + cw * (i % 7) as f32, g.y + ch * (i / 7) as f32, cw, ch).inset(2.0);
            let a = if m == self.month { 1.0 } else { 0.35 };
            if day == self.day {
                p.round(c, 7.0, p.accent, 0.22);
                p.outline(c, 7.0, p.accent, 0.9);
            } else if p.hover(c) {
                p.round(c, 7.0, 0xFFFFFF, 0.07);
            }
            let num = R::new(c.x + 5.0, c.y + 5.0, 24.0, 24.0);
            if day == today {
                p.round(num, 12.0, p.accent, 1.0);
                p.text(&d.to_string(), num, 13.0, true, 0x000000, 0.9, Align::Center);
            } else {
                p.text(&d.to_string(), num, 13.0, false, TEXT, 0.92 * a, Align::Center);
            }
            // Sığdığı kadar hatırlatma, kalanı sayı olarak.
            let all: Vec<&Reminder> = self.of_day(day).collect();
            let fit = ((c.bottom() - num.bottom() - 2.0) / 15.0).max(0.0) as usize;
            let show = if all.len() > fit { fit.saturating_sub(1) } else { all.len() };
            for (n, it) in all.iter().take(show).enumerate() {
                let l = R::new(c.x + 8.0, num.bottom() + 1.0 + n as f32 * 15.0, c.w - 14.0, 15.0);
                let on = it.at > now;
                p.round(R::new(l.x, l.y + 5.0, 5.0, 5.0), 2.5, if on { p.accent } else { TEXT }, if on { 1.0 } else { 0.3 } * a);
                p.text(&it.text, R::new(l.x + 9.0, l.y, l.w - 9.0, l.h), 11.0, false, TEXT, if on { 0.85 } else { 0.45 } * a, Align::Left);
            }
            if all.len() > show {
                let l = R::new(c.x + 8.0, num.bottom() + 1.0 + show as f32 * 15.0, c.w - 14.0, 15.0);
                p.text(&format!("+{}", all.len() - show), l, 11.0, true, TEXT, 0.6 * a, Align::Left);
            }
            p.hit(c, A::Day(day));
        }
    }

    fn paint_day(&mut self, p: &mut Painter<A>, r: R, now: i64) {
        p.text(&title(self.day), R::new(r.x + 4.0, 14.0, r.w - 8.0, 32.0), 16.0, true, TEXT, 0.95, Align::Left);
        let list = R::new(r.x, r.y, r.w, r.h - EDITOR - 10.0);
        p.card(list);
        self.side = list;
        self.rows = (((list.h - 12.0) / ROW) as usize).max(1);
        let all: Vec<Reminder> = self.of_day(self.day).cloned().collect();
        self.scroll = self.scroll.min(all.len().saturating_sub(self.rows));
        if all.is_empty() {
            p.text(t!("Bu günde hatırlatma yok.", "No reminders on this day."), list, 13.0, false, TEXT, 0.45, Align::Center);
        }
        for (i, it) in all.iter().skip(self.scroll).take(self.rows).enumerate() {
            let c = R::new(list.x + 6.0, list.y + 6.0 + i as f32 * ROW, list.w - 12.0, ROW - 4.0);
            let hot = p.hover(c);
            if self.edit == Some(it.id) {
                p.round(c, 6.0, p.accent, 0.18);
            } else if hot {
                p.round(c, 6.0, 0xFFFFFF, 0.07);
            }
            let a = if it.at > now { 0.95 } else { 0.45 };
            p.text(&sched::hm(it.at), R::new(c.x + 8.0, c.y, 50.0, c.h), 14.0, true, TEXT, a, Align::Left);
            p.text(&it.text, R::new(c.x + 62.0, c.y, c.w - 62.0 - 36.0, c.h), 13.0, false, TEXT, a, Align::Left);
            p.hit(c, A::Edit(it.id));
            let x = R::new(c.right() - 32.0, c.y + (c.h - 28.0) / 2.0, 28.0, 28.0);
            let over = p.hover(x);
            if over {
                p.round(x, 6.0, 0xFFFFFF, 0.10);
            }
            p.glyph('\u{E74D}', x, 13.0, TEXT, if over { 0.95 } else if hot { 0.6 } else { 0.35 });
            p.hit(x, A::Delete(it.id));
        }
        let more = all.len().saturating_sub(self.scroll + self.rows);
        if more > 0 {
            p.glyph('\u{E70D}', R::new(list.x, list.bottom() - 14.0, list.w, 12.0), 9.0, TEXT, 0.5);
        }
        self.paint_editor(p, R::new(r.x, r.bottom() - EDITOR, r.w, EDITOR));
    }

    fn paint_editor(&self, p: &mut Painter<A>, e: R) {
        p.card(e);
        let edit = self.edit.is_some();
        let head = if edit { t!("Hatırlatmayı düzenle", "Edit reminder") } else { t!("Yeni hatırlatma", "New reminder") };
        p.text(head, R::new(e.x + 12.0, e.y + 8.0, e.w - 24.0, 20.0), 12.0, true, TEXT, 0.6, Align::Left);
        let y = e.y + 34.0;
        self.time.paint(p, R::new(e.x + 12.0, y, 66.0, 34.0), self.focus == Focus::Time, "14:30", A::Time);
        self.text.paint(p, R::new(e.x + 86.0, y, e.w - 98.0, 34.0), self.focus == Focus::Text, t!("Ne hatırlatılsın?", "Remind me to…"), A::Text);
        let y = y + 42.0;
        let w = e.w - 24.0;
        let save = if edit { t!("Kaydet", "Save") } else { t!("Ekle", "Add") };
        if edit {
            p.button(R::new(e.x + 12.0, y, (w - 8.0) / 2.0, 32.0), Some('\u{E74E}'), save, A::Save, true, false);
            p.button(R::new(e.x + 16.0 + w / 2.0, y, (w - 8.0) / 2.0, 32.0), None, t!("Vazgeç", "Cancel"), A::Cancel, true, false);
        } else {
            p.button(R::new(e.x + 12.0, y, w, 32.0), Some('\u{E710}'), save, A::Save, true, false);
        }
        let line = R::new(e.x + 12.0, e.bottom() - 26.0, w, 20.0);
        match &self.note {
            Some((s, warn, _)) => p.text(s, line, 12.0, false, if *warn { ORANGE } else { GREEN }, 0.95, Align::Left),
            None => p.text(t!("Vakti gelince adada sesli bildirim çıkar.", "The island notifies you with a sound."), line, 12.0, false, TEXT, 0.45, Align::Left),
        }
    }
}

impl View for Ui {
    type A = A;

    fn paint(&mut self, p: &mut Painter<A>, w: f32, h: f32) {
        p.hit(R::new(0.0, 0.0, w, h), A::Nothing);
        let now = sched::now();
        self.paint_head(p, w);
        let body = h - HEAD - PAD;
        self.paint_month(p, R::new(PAD, HEAD, w - PAD * 2.0 - SIDE - 12.0, body), now);
        self.paint_day(p, R::new(w - PAD - SIDE, HEAD, SIDE, body), now);
    }

    fn click(&mut self, a: A, _ctx: &mut Ctx) {
        match a {
            A::Nothing => {}
            A::Month(by) => self.show_month(by),
            A::Today => self.select(sched::now() / DAY),
            A::Day(d) => {
                self.select(d);
                self.focus = Focus::Text;
            }
            A::Edit(id) => {
                if let Some(r) = self.items.iter().find(|r| r.id == id) {
                    self.time = Field::new(&sched::hm(r.at));
                    self.text = Field::new(&r.text);
                    self.edit = Some(id);
                    self.focus = Focus::Text;
                }
            }
            A::Delete(id) => self.delete(id),
            A::Time => self.focus = Focus::Time,
            A::Text => self.focus = Focus::Text,
            A::Save => self.save(),
            A::Cancel => self.reset(),
        }
    }

    fn key(&mut self, vk: u16, _ctx: &mut Ctx) -> bool {
        let empty = self.edit.is_none() && self.text.text.is_empty() && self.focus == Focus::Text;
        match vk {
            0x1B if self.edit.is_some() || !self.text.text.is_empty() => self.reset(),
            0x0D => self.save(),
            0x09 => self.focus = if self.focus == Focus::Time { Focus::Text } else { Focus::Time },
            0x21 => self.select(shift_day(self.day, -1)),
            0x22 => self.select(shift_day(self.day, 1)),
            0x26 => self.select(self.day - 7),
            0x28 => self.select(self.day + 7),
            // Not boşken yan oklar günler arasında gezer.
            0x25 if empty => self.select(self.day - 1),
            0x27 if empty => self.select(self.day + 1),
            0x24 if empty => self.select(sched::now() / DAY),
            _ => return self.field().key(vk, view::ctrl()),
        }
        true
    }

    fn char(&mut self, c: char, _ctx: &mut Ctx) {
        if !view::ctrl() && !c.is_control() {
            self.field().char(c);
        }
    }

    fn wheel(&mut self, delta: f32, at: (f32, f32), _ctx: &mut Ctx) {
        if self.side.contains(at) {
            self.scroll = if delta > 0.0 { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
        } else if at.0 < self.side.x {
            self.show_month(if delta > 0.0 { -1 } else { 1 });
        }
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        if self.note.as_ref().is_some_and(|(_, _, t)| t.elapsed() > Duration::from_secs(5)) {
            self.note = None;
        }
    }
}

pub fn run(at: Option<(i32, i32)>) -> Result<()> {
    let ui = Ui::new(sched::now());
    view::run(ui, Opts { title: t!("Carl Takvim", "Carl Calendar").into(), w: 960.0, h: 640.0, at, resizable: true, timer_ms: 1000, class: CLASS, ..Default::default() })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_wrap() {
        assert_eq!(shift(2026, 12, 1), (2027, 1));
        assert_eq!(shift(2026, 1, -1), (2025, 12));
        let jan31 = sched::days(2026, 1, 31);
        assert_eq!(sched::date(shift_day(jan31, 1)), (2026, 2, 28));
    }

    #[test]
    fn suggested_time() {
        let day = sched::days(2026, 12, 12);
        assert_eq!(suggest(day, day * DAY + 14 * 3600 + 60), "15:00");
        // Gece yarısına az kala bugün için tam saat kalmaz.
        assert_eq!(suggest(day, day * DAY + 23 * 3600 + 60), "09:00");
        assert_eq!(suggest(day + 1, day * DAY + 14 * 3600), "09:00");
    }
}
