//! Bu modül "veri bölgesini bulup sıralayalım" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    // ---- Sıralama ve süzgeç ----

    /// Hücrenin çevresindeki dolu blok (Excel'in "geçerli bölge"si).
    pub(in crate::sheet) fn region(&self, at: (u32, u32)) -> ((u32, u32), (u32, u32)) {
        let (mut a, mut b) = (at, at);
        loop {
            let mut grew = false;
            let cs = a.1.saturating_sub(1)..=(b.1 + 1).min(MAX_C);
            if a.0 > 0 && cs.clone().any(|c| self.filled(a.0 - 1, c)) {
                a.0 -= 1;
                grew = true;
            }
            if b.0 < MAX_R && cs.clone().any(|c| self.filled(b.0 + 1, c)) {
                b.0 += 1;
                grew = true;
            }
            let rs = a.0.saturating_sub(1)..=(b.0 + 1).min(MAX_R);
            if a.1 > 0 && rs.clone().any(|r| self.filled(r, a.1 - 1)) {
                a.1 -= 1;
                grew = true;
            }
            if b.1 < MAX_C && rs.clone().any(|r| self.filled(r, b.1 + 1)) {
                b.1 += 1;
                grew = true;
            }
            if !grew {
                return (a, b);
            }
        }
    }

    /// İlk satır başlık mı: hepsi yazı ve (altında sayı var ya da kalın).
    pub(in crate::sheet) fn has_header(&self, a: (u32, u32), b: (u32, u32)) -> bool {
        if a.0 >= b.0 {
            return false;
        }
        let s = &self.book.sheets[self.sh];
        let first: Vec<_> = (a.1..=b.1).filter_map(|c| s.get(a.0, c)).filter(|x| x.v != Val::Empty).collect();
        if first.is_empty() || !first.iter().all(|x| matches!(x.v, Val::Str(_))) {
            return false;
        }
        let bold = first.iter().any(|x| self.book.look(x.s).bold);
        let nums_below = (a.1..=b.1).any(|c| (a.0 + 1..=b.0.min(a.0 + 50)).any(|r| s.get(r, c).is_some_and(|x| !matches!(x.v, Val::Str(_) | Val::Empty))));
        bold || nums_below
    }

    /// Sıralanacak aralık: süzgeç varsa onun tablosu, tek hücrede çevresindeki blok.
    fn sort_target(&self) -> Option<((u32, u32), (u32, u32), bool)> {
        let col = self.act.1;
        if let Some(f) = self.pane().and_then(|p| p.filter.as_ref()).filter(|f| col >= f.c0 && col <= f.c1 && self.act.0 >= f.row) {
            let last = self.filter_end(f) - 1;
            return Some(((f.row, f.c0), (last, f.c1), true));
        }
        let (a, b) = self.sel();
        if a == b {
            let (a, b) = self.region(a);
            if a == b && !self.filled(a.0, a.1) {
                return None;
            }
            return Some((a, b, self.has_header(a, b)));
        }
        let (a, b) = self.sel_used();
        Some((a, b, false))
    }

    pub(in crate::sheet) fn sort(&mut self, desc: bool) {
        if !self.commit() {
            return;
        }
        let Some((a, b, header)) = self.sort_target() else { return };
        let u = self.book.sort_rows(self.sh, a, b, self.act.1, desc, header);
        if !u.cells.is_empty() {
            self.push(u);
        }
        self.apply_filter();
    }

    pub(super) fn sort_menu(&mut self) {
        let rows = vec![
            Row::Item { id: 1, text: t!("A → Z sırala", "Sort A → Z").into(), icon: Icon::Glyph('\u{E74A}', None) },
            Row::Item { id: 2, text: t!("Z → A sırala", "Sort Z → A").into(), icon: Icon::Glyph('\u{E74B}', None) },
        ];
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(1) => self.sort(false),
            Some(2) => self.sort(true),
            _ => {}
        }
    }
}
