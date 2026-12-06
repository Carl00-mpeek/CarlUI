//! Bu modül "bir komut için kullanıcıdan bir-iki değer iste (ör. 'şundan
//! büyük olanları renklendir: 100')" sorununu çözüyor: tablonun üstünde
//! yüzen, etiketli alanları ve Tamam / İptal düğmesi olan küçük bir panel.
//! Klavye panel açıkken hep paneldedir; Enter onaylar, Esc kapatır.

use super::{
    grid::{Geo, GREEN},
    tools::{ASK_CANCEL, ASK_OK},
    view::SheetView,
};
use crate::{
    app::{self, Act, Cmd, Keys},
    clip,
    field::Field,
};
use carlui_core::t;
use carlui_ui::paint::{Align, Painter, R};

const INK: u32 = 0x1F1F1F;

/// Panel onaylanınca ne yapılacak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AskFor {
    /// Koşullu biçimlendirme menüsündeki kural.
    Cf(usize),
    /// Grafik başlığı.
    ChartTitle(usize),
    /// Veri doğrulama kuralı (menüdeki tür).
    Valid(usize),
    /// Yinelenenleri kaldır.
    Dups,
    /// Metni sütunlara böl: ayırıcı.
    Split,
}

pub struct Ask {
    pub what: AskFor,
    pub title: String,
    pub labels: Vec<String>,
    pub fields: Vec<Field>,
    pub focus: usize,
    pub msg: String,
    pub panel: R,
    pub rects: Vec<R>,
}

impl SheetView {
    pub(super) fn ask(&mut self, what: AskFor, title: &str, fields: &[(&str, &str)]) {
        if !self.commit() {
            return;
        }
        let mut fs: Vec<Field> = fields.iter().map(|(_, v)| Field::new(v)).collect();
        if let Some(f) = fs.first_mut() {
            f.select_all();
        }
        self.ask = Some(Ask { what, title: title.into(), labels: fields.iter().map(|(l, _)| l.to_string()).collect(), fields: fs, focus: 0, msg: String::new(), panel: R::default(), rects: Vec::new() });
        app::caret_reset();
    }

    pub(super) fn ask_ok(&mut self) {
        let Some(a) = self.ask.as_ref() else { return };
        let what = a.what;
        let vals: Vec<String> = a.fields.iter().map(|f| f.text.trim().to_string()).collect();
        match self.ask_done(what, &vals) {
            Ok(()) => self.ask = None,
            Err(m) => {
                if let Some(a) = self.ask.as_mut() {
                    a.msg = m;
                }
            }
        }
    }

    fn ask_done(&mut self, what: AskFor, vals: &[String]) -> Result<(), String> {
        match what {
            AskFor::Cf(id) => self.cf_apply(id, vals),
            AskFor::ChartTitle(i) => self.chart_title(i, vals),
            AskFor::Valid(id) => self.valid_apply(id, vals),
            AskFor::Dups => self.dups_apply(vals),
            AskFor::Split => self.split_apply(vals.first().map_or("", |s| s)),
        }
    }

    pub(super) fn ask_key(&mut self, vk: u16, k: &Keys) -> bool {
        match vk {
            0x1B => self.ask = None,
            0x0D => self.ask_ok(),
            0x09 => {
                if let Some(a) = self.ask.as_mut() {
                    let n = a.fields.len().max(1);
                    a.focus = if k.shift { (a.focus + n - 1) % n } else { (a.focus + 1) % n };
                    if let Some(f) = a.fields.get_mut(a.focus) {
                        f.select_all();
                    }
                }
            }
            _ => {
                let Some(a) = self.ask.as_mut() else { return false };
                let i = a.focus;
                let Some(f) = a.fields.get_mut(i) else { return true };
                match vk {
                    0x41 if k.ctrl => f.select_all(),
                    0x56 if k.ctrl => {
                        if let Some(t) = clip::paste(app::hwnd()) {
                            f.insert(t.lines().next().unwrap_or(""));
                        }
                    }
                    0x43 if k.ctrl => {
                        let s = f.selected();
                        if !s.is_empty() {
                            clip::copy(app::hwnd(), &s);
                        }
                    }
                    _ => {
                        f.key(vk, k);
                    }
                }
                a.msg.clear();
            }
        }
        true
    }

    pub(super) fn ask_char(&mut self, ch: char) -> bool {
        let Some(a) = self.ask.as_mut() else { return false };
        let i = a.focus;
        if let Some(f) = a.fields.get_mut(i) {
            f.insert(&ch.to_string());
        }
        a.msg.clear();
        true
    }

    /// Panele tıklandıysa işler; dışarı tıklamak paneli kapatır.
    pub(super) fn ask_press(&mut self, pt: (f32, f32), shift: bool) -> bool {
        let rt = self.rt.clone();
        let Some(a) = self.ask.as_mut() else { return false };
        if !a.panel.contains(pt) {
            self.ask = None;
            return false;
        }
        if let Some(i) = a.rects.iter().position(|r| r.contains(pt)) {
            a.focus = i;
            if let Some(rt) = rt.as_ref() {
                let r = a.rects[i];
                a.fields[i].click(rt, r, 13.0, pt.0, shift);
            }
        }
        app::caret_reset();
        true
    }

    pub(super) fn paint_ask(&mut self, p: &mut Painter<Act>, g: &Geo) {
        let Some(a) = self.ask.as_mut() else { return };
        let lw = 120.0;
        let w = 380.0_f32.min(g.grid.w - 16.0);
        let h = 44.0 + a.fields.len() as f32 * 34.0 + 40.0;
        let panel = R::new(g.grid.x + (g.grid.w - w) / 2.0, g.grid.y + 24.0, w, h);
        a.panel = panel;
        p.round(R::new(panel.x - 1.0, panel.y - 1.0, panel.w + 2.0, panel.h + 2.0), 8.0, 0xC8C8C8, 1.0);
        p.round(panel, 7.0, 0xFFFFFF, 1.0);
        p.text(&a.title, R::new(panel.x + 14.0, panel.y + 8.0, panel.w - 28.0, 26.0), 13.5, true, INK, 1.0, Align::Left);
        let caret = app::caret_on();
        a.rects.clear();
        let mut y = panel.y + 40.0;
        for i in 0..a.fields.len() {
            p.text(&a.labels[i], R::new(panel.x + 14.0, y, lw - 8.0, 28.0), 12.5, false, INK, 0.8, Align::Left);
            let r = R::new(panel.x + 14.0 + lw, y, panel.w - 28.0 - lw, 28.0);
            let on = a.focus == i;
            p.round(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 5.0, if on { GREEN } else { 0xC8C8C8 }, 1.0);
            p.round(r, 4.0, 0xFFFFFF, 1.0);
            a.fields[i].draw(p, r, 13.0, INK, caret && on);
            a.rects.push(r);
            y += 34.0;
        }
        let by = panel.bottom() - 38.0;
        if !a.msg.is_empty() {
            p.text(&a.msg, R::new(panel.x + 14.0, by, panel.w - 200.0, 28.0), 12.0, false, 0xC00000, 0.95, Align::Left);
        }
        let btn = |p: &mut Painter<Act>, r: R, label: &str, id: u8, main: bool| {
            let (bg, fg) = if main { (if p.hover(r) { 0x18693C } else { GREEN }, 0xFFFFFF) } else { (if p.hover(r) { 0xE4E4E4 } else { 0xF0F0F0 }, INK) };
            p.round(r, 5.0, bg, 1.0);
            p.text(label, r, 12.5, false, fg, 1.0, Align::Center);
            p.hit(r, Act::View(Cmd::Tool(id)));
        };
        let bw = 80.0;
        btn(p, R::new(panel.right() - 14.0 - bw, by, bw, 28.0), t!("İptal", "Cancel"), ASK_CANCEL, false);
        btn(p, R::new(panel.right() - 14.0 - bw * 2.0 - 8.0, by, bw, 28.0), t!("Tamam", "OK"), ASK_OK, true);
    }
}
