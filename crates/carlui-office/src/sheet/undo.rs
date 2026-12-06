//! Bu modül "değişikliği geri alalım" sorununu
//! çözüyor.

use super::*;

/// Geri alma kaydı: değişmeden önceki hücreler.
#[derive(Clone, Default)]
pub struct Undo {
    pub sheet: usize,
    pub cells: Vec<((u32, u32), Option<Cell>)>,
    /// Satır/sütun ekleme-silme gibi yapısal değişikliklerde tüm sayfalar ve adlar.
    pub sheets: Option<Box<(Vec<Sheet>, Vec<names::Name>)>>,
}

impl Book {
    pub fn snapshot(&self, sh: usize, keys: impl IntoIterator<Item = (u32, u32)>) -> Undo {
        Undo { sheet: sh, cells: keys.into_iter().map(|k| (k, self.sheets[sh].cells.get(&k).cloned())).collect(), sheets: None }
    }

    /// Tüm sayfaların ve adların kaydı (yapısal değişiklikten önce).
    pub fn snapshot_all(&self, sh: usize) -> Undo {
        Undo { sheet: sh, cells: Vec::new(), sheets: Some(Box::new((self.sheets.clone(), self.names.clone()))) }
    }

    pub fn restore(&mut self, u: Undo) -> Undo {
        if let Some(all) = u.sheets {
            let back = (std::mem::replace(&mut self.sheets, all.0), std::mem::replace(&mut self.names, all.1));
            self.names_dirty |= back.1 != self.names;
            // Anlık görüntüdeki eski bayraklar kaybolmasın: her şey yeniden yazılır.
            for s in self.sheets.iter_mut() {
                s.cf_dirty = true;
                s.valid_dirty = true;
                s.charts_dirty = true;
                s.page_dirty = true;
                s.cols_dirty = true;
                s.dirty.insert((0, 0));
            }
            self.recalc();
            return Undo { sheet: u.sheet, cells: u.cells, sheets: Some(Box::new(back)) };
        }
        let back = self.snapshot(u.sheet, u.cells.iter().map(|(k, _)| *k));
        let s = &mut self.sheets[u.sheet];
        for (k, c) in u.cells {
            s.dirty.insert(k);
            match c {
                Some(mut c) => {
                    c.raw = None;
                    s.cells.insert(k, c);
                }
                None => {
                    s.cells.remove(&k);
                }
            }
        }
        self.recalc();
        back
    }
}
