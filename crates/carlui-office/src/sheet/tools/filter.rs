//! Bu modül "sütun süzgeci: düğmesi, menüsü ve gizlenen satırlar" sorununu
//! çözüyor.

use super::*;

/// Süzgeç: başlık satırı, sütun aralığı ve sütun başına gizlenen değerler.
#[derive(Clone, Default)]
pub struct Filter {
    pub row: u32,
    pub c0: u32,
    pub c1: u32,
    pub off: HashMap<u32, HashSet<String>>,
}

impl SheetView {
    pub(in crate::sheet) fn toggle_filter(&mut self) {
        if self.pane().is_some_and(|p| p.filter.is_some()) {
            let p = self.pane_mut();
            p.filter = None;
            p.hidden.clear();
            return;
        }
        let (a, b) = self.sel();
        let (a, b) = if a == b { self.region(a) } else { self.sel_used() };
        if a == b && !self.filled(a.0, a.1) {
            app::toast(t!("Süzmek için bir tablo seçin", "Select a table to filter"));
            return;
        }
        self.pane_mut().filter = Some(Filter { row: a.0, c0: a.1, c1: b.1, off: HashMap::new() });
        self.apply_filter();
    }

    /// Süzgecin kapsadığı satırların sonu (hariç): başlığın altındaki ilk boş
    /// satıra kadar; Excel gibi tablonun hemen altına eklenen satırlar da girer.
    pub(super) fn filter_end(&self, f: &Filter) -> u32 {
        let mut r = f.row + 1;
        while r <= MAX_R && (f.c0..=f.c1).any(|c| self.filled(r, c)) {
            r += 1;
        }
        r
    }

    /// Süzgece göre gizli satırları yeniden hesaplar.
    pub(in crate::sheet) fn apply_filter(&mut self) {
        let Some(f) = self.pane().and_then(|p| p.filter.clone()) else { return };
        let last = self.filter_end(&f);
        let hidden: BTreeSet<u32> = (f.row + 1..last).filter(|r| f.off.iter().any(|(c, set)| set.contains(&self.book.display(self.sh, *r, *c)))).collect();
        if hidden.contains(&self.act.0) {
            let r = (f.row..=MAX_R).find(|r| !hidden.contains(r)).unwrap_or(f.row);
            self.act = (r, self.act.1);
            self.end = self.act;
        }
        self.pane_mut().hidden = hidden;
    }

    /// Başlıktaki süzgeç düğmesi.
    pub(in crate::sheet) fn filter_button(&self, r: u32, c: u32) -> Option<R> {
        let f = self.pane()?.filter.as_ref()?;
        if r != f.row || c < f.c0 || c > f.c1 {
            return None;
        }
        let cr = self.cell_rect(r, c)?;
        let s = (cr.h - 4.0).clamp(10.0, 18.0);
        Some(R::new(cr.right() - s - 3.0, cr.y + (cr.h - s) / 2.0, s, s))
    }

    pub(in crate::sheet) fn filter_menu(&mut self, c: u32) {
        let Some(f) = self.pane().and_then(|p| p.filter.clone()) else { return };
        let last = self.filter_end(&f);
        let off = f.off.get(&c).cloned().unwrap_or_default();
        let mut vals: BTreeSet<String> = (f.row + 1..last).map(|r| self.book.display(self.sh, r, c)).collect();
        vals.extend(off.iter().cloned());
        let vals: Vec<String> = vals.into_iter().take(60).collect();
        let mut rows = vec![
            Row::Item { id: 1, text: t!("A → Z sırala", "Sort A → Z").into(), icon: Icon::Glyph('\u{E74A}', None) },
            Row::Item { id: 2, text: t!("Z → A sırala", "Sort Z → A").into(), icon: Icon::Glyph('\u{E74B}', None) },
            Row::Sep,
        ];
        if !off.is_empty() {
            rows.push(Row::Item { id: 3, text: t!("Bu sütunun süzgecini temizle", "Clear filter from this column").into(), icon: Icon::Glyph('\u{E894}', None) });
        }
        rows.push(Row::Item { id: 4, text: t!("Süzgeci kaldır", "Remove filter").into(), icon: Icon::Glyph('\u{E711}', None) });
        rows.push(Row::Sep);
        rows.push(Row::Header(t!("Görünen değerler", "Shown values").into()));
        for (i, v) in vals.iter().enumerate() {
            let text = if v.is_empty() { t!("(Boş)", "(Blanks)").to_string() } else { v.clone() };
            let icon = if off.contains(v) { Icon::None } else { Icon::Glyph('\u{E73E}', None) };
            rows.push(Row::Item { id: 100 + i, text, icon });
        }
        let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) else { return };
        match id {
            1 | 2 => {
                let last = last.saturating_sub(1).max(f.row);
                let u = self.book.sort_rows(self.sh, (f.row, f.c0), (last, f.c1), c, id == 2, true);
                if !u.cells.is_empty() {
                    self.push(u);
                }
            }
            3 => {
                if let Some(x) = self.pane_mut().filter.as_mut() {
                    x.off.remove(&c);
                }
            }
            4 => {
                self.toggle_filter();
                return;
            }
            i if i >= 100 => {
                let v = vals[i - 100].clone();
                if let Some(x) = self.pane_mut().filter.as_mut() {
                    let set = x.off.entry(c).or_default();
                    if !set.remove(&v) {
                        set.insert(v);
                    }
                    if set.is_empty() {
                        x.off.remove(&c);
                    }
                }
            }
            _ => {}
        }
        self.apply_filter();
    }
}
