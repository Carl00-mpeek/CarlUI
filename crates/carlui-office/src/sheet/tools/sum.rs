//! Bu modül "Σ düğmesi: toplanacak aralığı kendimiz bulalım" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    // ---- Otomatik toplam ----

    fn num(&self, r: u32, c: u32) -> bool {
        matches!(self.book.sheets[self.sh].get(r, c).map(|x| &x.v), Some(Val::Num(_)))
    }

    fn blank(&self, r: u32, c: u32) -> bool {
        matches!(self.book.sheets[self.sh].get(r, c).map(|x| &x.v), None | Some(Val::Empty))
    }

    /// Tek hücrede: üstteki (yoksa soldaki) sayıların toplamını yazmaya başlar.
    /// Aralıkta: her sütunun altına toplamını yazar.
    pub(in crate::sheet) fn auto_sum(&mut self) {
        let (a, b) = self.sel();
        if a == b {
            let (r, c) = a;
            // Excel gibi: hemen üstteki boşlukları atlayıp sayı bloğunu bulur.
            let span = |at: u32, cell: &dyn Fn(u32) -> (bool, bool)| {
                let mut i = at;
                while i > 0 && at - i < 1000 && cell(i - 1).0 {
                    i -= 1;
                }
                let gap = i;
                while i > 0 && cell(i - 1).1 {
                    i -= 1;
                }
                (i < gap).then_some(i)
            };
            let up = span(r, &|i| (self.blank(i, c), self.num(i, c)));
            let range = if let Some(r0) = up {
                Some(format!("{}:{}", formula::cell_name(r0, c), formula::cell_name(r - 1, c)))
            } else {
                span(c, &|i| (self.blank(r, i), self.num(r, i))).map(|c0| format!("{}:{}", formula::cell_name(r, c0), formula::cell_name(r, c - 1)))
            };
            let name = t!("TOPLA", "SUM");
            let text = format!("={name}({})", range.as_deref().unwrap_or(""));
            self.start_edit(Some(&text), false);
            if let Some(e) = self.edit.as_mut() {
                e.typed = false;
                if range.is_none() {
                    e.field.caret -= 1;
                    e.field.anchor = e.field.caret;
                }
            }
            return;
        }
        let (a, b) = self.sel_used();
        let r = b.0 + 1;
        if r > MAX_R {
            return;
        }
        let cols: Vec<u32> = (a.1..=b.1).filter(|c| (a.0..=b.0).any(|rr| self.num(rr, *c))).collect();
        if cols.is_empty() {
            return;
        }
        let u = self.book.snapshot(self.sh, cols.iter().map(|c| (r, *c)));
        for c in cols {
            let f = format!("=SUM({}:{})", formula::cell_name(a.0, c), formula::cell_name(b.0, c));
            self.book.set_input(self.sh, r, c, &f);
        }
        self.push(u);
        self.end = (r, b.1);
    }
}
