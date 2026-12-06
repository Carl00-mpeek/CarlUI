//! Bu modül "tabloda seçim ve gezinme: görünür tut, dolu hücrelere atla, sayfa değiştir" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    /// Seçim (sol üst, sağ alt).
    pub(in crate::sheet) fn sel(&self) -> ((u32, u32), (u32, u32)) {
        ((self.act.0.min(self.end.0), self.act.1.min(self.end.1)), (self.act.0.max(self.end.0), self.act.1.max(self.end.1)))
    }

    /// Seçimin dolu alanla sınırlanmışı (tüm sütun seçilince milyon satır dolaşılmasın).
    pub(in crate::sheet) fn sel_used(&self) -> ((u32, u32), (u32, u32)) {
        let (a, b) = self.sel();
        let (er, ec) = self.book.sheets[self.sh].extent();
        let r1 = b.0.min(er.max(a.0 + 1) - 1).max(a.0);
        let c1 = b.1.min(ec.max(a.1 + 1) - 1).max(a.1);
        (a, (r1, c1))
    }

    pub(in crate::sheet) fn ensure_visible(&mut self, (r, c): (u32, u32)) {
        let (fr, fc) = self.frozen();
        // Donmuş bölüm hep görünür; kalan yükseklik / genişlik kaydırılır.
        let fh: f32 = (0..fr).map(|i| self.row_px(i)).sum();
        let fw: f32 = (0..fc).map(|i| self.col_px(i)).sum();
        let top = self.scroll_top();
        if r < fr {
        } else if r < top {
            self.top = r;
        } else {
            let h = self.geo.grid.h - fh;
            let mut sum = 0.0;
            let mut i = r;
            loop {
                sum += self.row_px(i);
                if sum > h || i == top {
                    break;
                }
                i -= 1;
            }
            if sum > h && i >= top {
                self.top = (i + 1).min(r);
            }
        }
        let left = self.scroll_left();
        if c < fc {
        } else if c < left {
            self.left = c;
        } else {
            let w = self.geo.grid.w - fw;
            let mut sum = 0.0;
            let mut i = c;
            loop {
                sum += self.col_px(i);
                if sum > w || i == left {
                    break;
                }
                i -= 1;
            }
            if sum > w && i >= left {
                self.left = (i + 1).min(c);
            }
        }
    }

    pub(in crate::sheet) fn go(&mut self, to: (u32, u32), extend: bool) {
        let mut to = (to.0.min(MAX_R), to.1.min(MAX_C));
        // Süzgecin gizlediği satırların üstünden atla.
        if self.hidden(to.0) {
            let from = if extend { self.end.0 } else { self.act.0 };
            let up = to.0 < from;
            let mut r = to.0;
            while self.hidden(r) && ((up && r > 0) || (!up && r < MAX_R)) {
                r = if up { r - 1 } else { r + 1 };
            }
            if self.hidden(r) {
                r = from;
            }
            to.0 = r;
        }
        if extend {
            self.end = to;
        } else {
            self.act = to;
            self.end = to;
        }
        self.ensure_visible(to);
    }

    pub(in crate::sheet) fn filled(&self, r: u32, c: u32) -> bool {
        self.book.sheets[self.sh].get(r, c).is_some_and(|x| x.v != Val::Empty || x.f.is_some())
    }

    /// Ctrl+ok: dolu bloğun kenarına ya da sonraki dolu hücreye atla.
    pub(in crate::sheet) fn jump(&self, from: (u32, u32), dr: i64, dc: i64) -> (u32, u32) {
        let (er, ec) = self.book.sheets[self.sh].extent();
        let lim_r = if dr > 0 { MAX_R } else { 0 };
        let lim_c = if dc > 0 { MAX_C } else { 0 };
        let step = |p: (u32, u32)| -> Option<(u32, u32)> {
            let r = p.0 as i64 + dr;
            let c = p.1 as i64 + dc;
            if r < 0 || c < 0 || r > MAX_R as i64 || c > MAX_C as i64 {
                None
            } else {
                Some((r as u32, c as u32))
            }
        };
        let Some(next) = step(from) else { return from };
        let beyond = |p: (u32, u32)| (dr > 0 && p.0 >= er) || (dc > 0 && p.1 >= ec);
        if self.filled(from.0, from.1) && self.filled(next.0, next.1) {
            let mut p = next;
            while let Some(n) = step(p) {
                if !self.filled(n.0, n.1) {
                    break;
                }
                p = n;
            }
            return p;
        }
        let mut p = next;
        loop {
            if self.filled(p.0, p.1) {
                return p;
            }
            if beyond(p) {
                return (if dr != 0 { lim_r } else { p.0 }, if dc != 0 { lim_c } else { p.1 });
            }
            match step(p) {
                Some(n) => p = n,
                None => return p,
            }
        }
    }

    pub(in crate::sheet) fn pick(&mut self, i: usize) {
        if i < self.book.sheets.len() && i != self.sh {
            if !self.commit() {
                return;
            }
            self.sh = i;
            self.act = (0, 0);
            self.end = (0, 0);
            self.top = 0;
            self.left = 0;
        }
    }

    pub(in crate::sheet) fn page_rows(&self) -> u32 {
        (self.geo.rows.len() as u32).saturating_sub(1).max(1)
    }
}
