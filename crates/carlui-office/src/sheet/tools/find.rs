//! Bu modül "tabloda bul / değiştir paneli" sorununu
//! çözüyor.

use super::*;

pub(super) const NEXT: u8 = 20;
pub(super) const REPLACE: u8 = 21;
pub(super) const REPLACE_ALL: u8 = 22;
pub(super) const CLOSE: u8 = 23;

pub struct Find {
    pub what: Field,
    pub with: Field,
    pub replace: bool,
    pub on_with: bool,
    /// Klavye bu panelde.
    pub active: bool,
    pub msg: String,
    pub panel: R,
    pub what_r: R,
    pub with_r: R,
}

impl Find {
    pub(super) fn field(&mut self) -> &mut Field {
        if self.on_with && self.replace {
            &mut self.with
        } else {
            &mut self.what
        }
    }
}

impl SheetView {
    // ---- Bul / değiştir ----

    pub(in crate::sheet) fn open_find(&mut self, replace: bool) {
        if !self.commit() {
            return;
        }
        match self.find.as_mut() {
            Some(f) => {
                f.replace |= replace;
                f.on_with = false;
                f.active = true;
                f.what.select_all();
            }
            None => {
                self.find = Some(Find { what: Field::new(""), with: Field::new(""), replace, on_with: false, active: true, msg: String::new(), panel: R::default(), what_r: R::default(), with_r: R::default() });
            }
        }
        app::caret_reset();
    }

    pub(super) fn find_next(&mut self) {
        let Some(f) = self.find.as_mut() else { return };
        let what = f.what.text.clone();
        if what.is_empty() {
            return;
        }
        match self.book.find_next(self.sh, self.act, &what) {
            Some(k) => {
                self.go(k, false);
                if let Some(f) = self.find.as_mut() {
                    f.msg.clear();
                }
            }
            None => {
                if let Some(f) = self.find.as_mut() {
                    f.msg = t!("Bulunamadı", "Not found").into();
                }
            }
        }
    }

    pub(super) fn replace_one(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let (what, with) = (f.what.text.clone(), f.with.text.clone());
        if what.is_empty() {
            return;
        }
        let (r, c) = self.act;
        if self.book.edit_text(self.sh, r, c).to_lowercase().contains(&what.to_lowercase()) {
            let u = self.book.snapshot(self.sh, [(r, c)]);
            if self.book.replace_in(self.sh, r, c, &what, &with) > 0 {
                self.book.recalc();
                self.push(u);
            }
        }
        self.find_next();
    }

    pub(super) fn replace_all(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let (what, with) = (f.what.text.clone(), f.with.text.clone());
        if what.is_empty() {
            return;
        }
        let (n, u) = self.book.replace_all(self.sh, &what, &with);
        if n > 0 {
            self.push(u);
        }
        if let Some(f) = self.find.as_mut() {
            f.msg = format!("{n} {}", t!("hücre değişti", "cells changed"));
        }
    }

    /// Bul paneli açıkken tuşlar.
    pub(in crate::sheet) fn find_key(&mut self, vk: u16, k: &Keys) -> bool {
        match vk {
            0x1B => self.find = None,
            0x0D => {
                let on_with = self.find.as_ref().is_some_and(|f| f.on_with && f.replace);
                if on_with {
                    self.replace_one();
                } else {
                    self.find_next();
                }
            }
            0x09 => {
                if let Some(f) = self.find.as_mut().filter(|f| f.replace) {
                    f.on_with = !f.on_with;
                    f.field().select_all();
                }
            }
            0x46 | 0x48 if k.ctrl => self.open_find(vk == 0x48),
            0x41 if k.ctrl => {
                if let Some(f) = self.find.as_mut() {
                    f.field().select_all();
                }
            }
            0x56 if k.ctrl => {
                if let (Some(t), Some(f)) = (clip::paste(app::hwnd()), self.find.as_mut()) {
                    f.field().insert(t.lines().next().unwrap_or(""));
                }
            }
            0x43 if k.ctrl => {
                if let Some(f) = self.find.as_mut() {
                    let s = f.field().selected();
                    if !s.is_empty() {
                        clip::copy(app::hwnd(), &s);
                    }
                }
            }
            _ => return self.find.as_mut().is_some_and(|f| f.field().key(vk, k)),
        }
        true
    }

    pub(in crate::sheet) fn find_char(&mut self, ch: char) -> bool {
        match self.find.as_mut().filter(|f| f.active) {
            Some(f) => {
                f.field().insert(&ch.to_string());
                f.msg.clear();
                true
            }
            None => false,
        }
    }

    /// Panele tıklandıysa işler.
    pub(in crate::sheet) fn find_press(&mut self, pt: (f32, f32), shift: bool) -> bool {
        let rt = self.rt.clone();
        let Some(f) = self.find.as_mut() else { return false };
        if !f.panel.contains(pt) {
            f.active = false;
            return false;
        }
        f.active = true;
        if f.replace && f.with_r.contains(pt) {
            f.on_with = true;
            if let Some(rt) = rt.as_ref() {
                let r = f.with_r;
                f.with.click(rt, r, 13.0, pt.0, shift);
            }
        } else if f.what_r.contains(pt) {
            f.on_with = false;
            if let Some(rt) = rt.as_ref() {
                let r = f.what_r;
                f.what.click(rt, r, 13.0, pt.0, shift);
            }
        }
        app::caret_reset();
        true
    }

    pub(in crate::sheet) fn paint_find(&mut self, p: &mut Painter<Act>, g: &Geo) {
        let Some(f) = self.find.as_mut() else { return };
        let w = 400.0_f32.min(g.grid.w - 16.0);
        let h = if f.replace { 76.0 } else { 44.0 };
        let panel = R::new(g.grid.right() - w - 12.0, g.grid.y + 8.0, w, h);
        f.panel = panel;
        p.round(R::new(panel.x - 1.0, panel.y - 1.0, panel.w + 2.0, panel.h + 2.0), 8.0, 0xC8C8C8, 1.0);
        p.round(panel, 7.0, 0xFFFFFF, 1.0);
        let caret = app::caret_on() && f.active;
        let btn = |p: &mut Painter<Act>, r: R, label: &str, id: u8| {
            p.round(r, 5.0, if p.hover(r) { 0xE4E4E4 } else { 0xF0F0F0 }, 1.0);
            p.text(label, r, 12.0, false, INK, 1.0, Align::Center);
            p.hit(r, Act::View(Cmd::Tool(id)));
        };
        let bw = 74.0;
        let fw = panel.w - 20.0 - bw * 2.0 - 12.0;
        let y = panel.y + 8.0;
        f.what_r = R::new(panel.x + 10.0, y, fw, 28.0);
        let focus = |on: bool| if on { GREEN } else { 0xC8C8C8 };
        let on_what = !(f.on_with && f.replace);
        p.round(R::new(f.what_r.x - 1.0, f.what_r.y - 1.0, f.what_r.w + 2.0, f.what_r.h + 2.0), 5.0, focus(on_what && f.active), 1.0);
        p.round(f.what_r, 4.0, 0xFFFFFF, 1.0);
        if f.what.text.is_empty() {
            p.text(t!("Bul", "Find"), R::new(f.what_r.x + 5.0, f.what_r.y, f.what_r.w, f.what_r.h), 13.0, false, INK, 0.4, Align::Left);
        }
        let wr = f.what_r;
        f.what.draw(p, wr, 13.0, INK, caret && on_what);
        if !f.msg.is_empty() {
            let mw = p.fonts.width(&f.msg, 11.5, false) + 8.0;
            p.text(&f.msg, R::new(wr.right() - mw, wr.y, mw - 4.0, wr.h), 11.5, false, 0xC00000, 0.9, Align::Right);
        }
        let bx = wr.right() + 6.0;
        btn(p, R::new(bx, y, bw, 28.0), t!("Sonraki", "Next"), NEXT);
        btn(p, R::new(bx + bw + 6.0, y, bw, 28.0), t!("Kapat", "Close"), CLOSE);
        if f.replace {
            let y = y + 34.0;
            f.with_r = R::new(panel.x + 10.0, y, fw, 28.0);
            let wr = f.with_r;
            p.round(R::new(wr.x - 1.0, wr.y - 1.0, wr.w + 2.0, wr.h + 2.0), 5.0, focus(!on_what && f.active), 1.0);
            p.round(wr, 4.0, 0xFFFFFF, 1.0);
            if f.with.text.is_empty() {
                p.text(t!("Yerine", "Replace with"), R::new(wr.x + 5.0, wr.y, wr.w, wr.h), 13.0, false, INK, 0.4, Align::Left);
            }
            f.with.draw(p, wr, 13.0, INK, caret && !on_what);
            btn(p, R::new(bx, y, bw, 28.0), t!("Değiştir", "Replace"), REPLACE);
            btn(p, R::new(bx + bw + 6.0, y, bw, 28.0), t!("Tümü", "All"), REPLACE_ALL);
        }
    }
}
