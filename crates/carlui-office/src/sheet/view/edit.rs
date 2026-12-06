//! Bu modül "hücre düzenleme, biçim, pano, satır/sütun ekleme ve geri al / yinele" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    pub(in crate::sheet) fn push(&mut self, u: Undo) {
        self.undo.push(u);
        if self.undo.len() > 300 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    pub(in crate::sheet) fn start_edit(&mut self, text: Option<&str>, in_bar: bool) {
        let at = self.act;
        let t = match text {
            Some(t) => t.to_string(),
            None => self.book.edit_text(self.sh, at.0, at.1),
        };
        self.edit = Some(Edit { field: Field::new(&t), in_bar, at, typed: text.is_some() });
        app::caret_reset();
    }

    /// Düzenlemeyi hücreye yazar. Veri doğrulama kuralı girişi engellerse düzenleme
    /// açık kalır ve `false` döner; çağıran işini yapmadan vazgeçmeli.
    #[must_use]
    pub(in crate::sheet) fn commit(&mut self) -> bool {
        let Some(mut e) = self.edit.take() else { return true };
        let (r, c) = e.at;
        if e.field.text == self.book.edit_text(self.sh, r, c) {
            return true;
        }
        let u = self.book.snapshot(self.sh, [(r, c)]);
        self.book.set_input(self.sh, r, c, e.field.text.trim_end());
        if let Some((msg, stop)) = valid::broken(&self.book, self.sh, r, c).and_then(|x| x.alert()) {
            app::note(msg);
            if stop {
                self.book.restore(u);
                e.field.select_all();
                self.edit = Some(e);
                return false;
            }
        }
        self.push(u);
        self.widen_for(r, c);
        true
    }

    /// Seçili hücrelerin stilini değiştirir.
    pub(in crate::sheet) fn restyle(&mut self, code: Option<&str>, f: impl Fn(&mut Look) + Copy) {
        if !self.commit() {
            return;
        }
        let (a, b) = self.sel_used();
        let keys: Vec<(u32, u32)> = (a.0..=b.0).flat_map(|r| (a.1..=b.1).map(move |c| (r, c))).collect();
        let u = self.book.snapshot(self.sh, keys.iter().copied());
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut changed = false;
        for (r, c) in keys {
            let cell = self.book.sheets[self.sh].get(r, c).cloned().unwrap_or_default();
            let ns = match map.get(&cell.s) {
                Some(s) => *s,
                None => {
                    let s = self.book.restyle(cell.s, code, f);
                    map.insert(cell.s, s);
                    s
                }
            };
            if ns != cell.s {
                self.book.put(self.sh, r, c, Cell { s: ns, raw: None, ..cell });
                changed = true;
            }
        }
        if changed {
            self.push(u);
        }
    }

    pub(in crate::sheet) fn act_look(&self) -> Look {
        self.book.sheets[self.sh].get(self.act.0, self.act.1).map(|c| self.book.look(c.s)).unwrap_or_default()
    }

    pub(in crate::sheet) fn copy(&mut self) -> bool {
        self.copy_cells(false)
    }

    pub(in crate::sheet) fn cut(&mut self) {
        if self.copy_cells(true) {
            self.clear();
        }
    }

    pub(in crate::sheet) fn clear(&mut self) {
        let (a, b) = self.sel_used();
        let u = self.book.clear(self.sh, a, b);
        if !u.cells.is_empty() {
            self.push(u);
        }
    }

    pub(in crate::sheet) fn paste(&mut self) {
        let Some(text) = clip::paste(app::hwnd()) else { return };
        if text.is_empty() || self.paste_clip(&text) {
            return;
        }
        let (a, _) = self.sel();
        let u = self.book.paste_tsv(self.sh, a.0, a.1, &text);
        let rows = text.trim_end_matches(['\r', '\n']).split('\n').count() as u32;
        let cols = text.lines().map(|l| l.split('\t').count()).max().unwrap_or(1) as u32;
        self.push(u);
        self.act = a;
        self.end = (a.0 + rows.max(1) - 1, a.1 + cols.max(1) - 1);
    }

    /// Seçimin satırlarına (`rows`) ya da sütunlarına göre ekler / siler.
    /// `after`: seçimin altına / sağına ekle; `delete`: seçili satırları / sütunları sil.
    pub(in crate::sheet) fn lines(&mut self, rows: bool, after: bool, delete: bool) {
        if !self.commit() {
            return;
        }
        let (a, b) = self.sel();
        let (lo, hi, max) = if rows { (a.0, b.0, MAX_R) } else { (a.1, b.1, MAX_C) };
        // Tümü seçiliyken eklemek milyon satır demek olurdu: bir tane yeter.
        let count = if !delete && lo == 0 && hi == max { 1 } else { hi - lo + 1 };
        let at = if delete { lo } else if after { hi + 1 } else { lo };
        if at > max {
            return;
        }
        let n = if delete { -(count as i64) } else { count as i64 };
        let u = self.book.shift_lines(self.sh, rows, at, n);
        self.push(u);
        if delete {
            let keep = |v: u32| v.min(at);
            if rows {
                self.act = (keep(a.0), a.1);
                self.end = (keep(a.0), b.1);
            } else {
                self.act = (a.0, keep(a.1));
                self.end = (b.0, keep(a.1));
            }
        } else {
            let last = (at + count - 1).min(max);
            if rows {
                self.act = (at, a.1);
                self.end = (last, b.1);
            } else {
                self.act = (a.0, at);
                self.end = (b.0, last);
            }
        }
    }

    pub(in crate::sheet) fn history(&mut self, redo: bool) {
        if !self.commit() {
            return;
        }
        let item = if redo { self.redo.pop() } else { self.undo.pop() };
        if let Some(u) = item {
            let sheet = u.sheet;
            let first = u.cells.first().map(|x| x.0);
            let back = self.book.restore(u);
            if redo {
                self.undo.push(back);
            } else {
                self.redo.push(back);
            }
            self.dirty = true;
            if sheet < self.book.sheets.len() {
                self.sh = sheet;
            }
            self.sh = self.sh.min(self.book.sheets.len() - 1);
            if let Some(k) = first {
                self.go(k, false);
            }
        }
    }
}
