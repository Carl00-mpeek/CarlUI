//! Bu modül "satır / sütun ekleyip silelim; formüller, kurallar ve grafikler izlesin" sorununu
//! çözüyor.

use super::*;

impl Book {
    /// Satır (`rows`) ya da sütun ekler (`n` > 0) / siler (`n` < 0, `at..at+|n|`).
    /// Hücreler, satır yükseklikleri / sütun genişlikleri kayar; tüm sayfalardaki
    /// formüller bu sayfaya başvuruyorsa düzeltilir. Geri alma kaydı tüm sayfaları tutar.
    pub fn shift_lines(&mut self, sh: usize, rows: bool, at: u32, n: i64) -> Undo {
        let undo = self.snapshot_all(sh);
        let limit: i64 = if rows { 1_048_575 } else { 16_383 };
        let del_end = at as i64 - n.min(0);
        // Yeni dizin; silinen ya da tablodan taşan için None.
        let moved = |v: u32| -> Option<u32> {
            let v = v as i64;
            let nv = if n >= 0 {
                if v >= at as i64 { v + n } else { v }
            } else if v >= del_end {
                v + n
            } else if v >= at as i64 {
                return None;
            } else {
                v
            };
            (nv <= limit).then_some(nv as u32)
        };
        let name = self.sheets[sh].name.clone();
        let s = &mut self.sheets[sh];
        let old = std::mem::take(&mut s.cells);
        for (key, mut cell) in old {
            let k = if rows { key.0 } else { key.1 };
            let Some(nk) = moved(k) else { continue };
            let nkey = if rows { (nk, key.1) } else { (key.0, nk) };
            if nkey != key {
                // Paylaşılan grup aşağıda dağıtılır.
                cell.raw = None;
            }
            s.cells.insert(nkey, cell);
        }
        if rows {
            s.row_h = std::mem::take(&mut s.row_h).into_iter().filter_map(|(k, v)| moved(k).map(|k| (k, v))).collect();
            let old = std::mem::take(&mut s.rows);
            for (k, open) in old {
                if let Some(nk) = moved(k) {
                    s.rows.insert(nk, set_row_attr(&open, nk + 1));
                }
            }
        } else {
            s.col_w = std::mem::take(&mut s.col_w).into_iter().filter_map(|(k, v)| moved(k).map(|k| (k, v))).collect();
            s.cols_dirty = true;
        }
        if !s.cf.is_empty() {
            cf::shift(&mut s.cf, rows, at, n);
            s.cf_dirty = true;
        }
        if !s.valid.is_empty() {
            valid::shift(&mut s.valid, rows, at, n);
            s.valid_dirty = true;
        }
        chart::shift(&mut self.sheets, sh, rows, at, n);
        self.rewrite_names(|x| {
            let here = x.local == Some(sh);
            formula::restructure(&x.refers, |s| s.map_or(here, |s| s.eq_ignore_ascii_case(&name)), rows, at, n)
        });
        // Formüller: bu sayfadaki sayfasız başvurular ve her sayfadan bu sayfaya adla verilenler.
        for (i, sheet) in self.sheets.iter_mut().enumerate() {
            let here = i == sh;
            let target = |x: Option<&str>| match x {
                None => here,
                Some(x) => x.eq_ignore_ascii_case(&name),
            };
            if valid::rewrite(&mut sheet.valid, |f| formula::restructure(f, target, rows, at, n)) {
                sheet.valid_dirty = true;
            }
            let mut groups = HashSet::new();
            for cell in sheet.cells.values_mut() {
                if let Some(f) = &cell.f {
                    let nf = formula::restructure(f, target, rows, at, n);
                    if &nf != f {
                        cell.f = Some(nf);
                        cell.raw = None;
                    }
                }
                if cell.raw.is_none() {
                    if let Some(si) = cell.si.take() {
                        groups.insert(si);
                    }
                }
            }
            // Dağılan paylaşılan formül grubunun kalanı da kendi formülüyle yazılır.
            for cell in sheet.cells.values_mut() {
                if cell.si.is_some_and(|si| groups.contains(&si)) {
                    cell.si = None;
                    cell.raw = None;
                }
            }
            let keys: Vec<_> = sheet.cells.iter().filter(|(_, c)| c.raw.is_none()).map(|(k, _)| *k).collect();
            sheet.dirty.extend(keys);
            if here {
                // Yalnızca boş satır etiketleri kaysa da sayfa yeniden yazılsın.
                sheet.dirty.insert((0, 0));
            }
        }
        self.recalc();
        undo
    }
}

/// Satırın açılış etiketindeki `r="…"` değerini değiştirir.
pub(super) fn set_row_attr(open: &str, r: u32) -> String {
    if let Some(i) = open.find(" r=\"") {
        if let Some(j) = open[i + 4..].find('"') {
            return format!("{} r=\"{r}\"{}", &open[..i], &open[i + 4 + j + 1..]);
        }
    }
    format!("<row r=\"{r}\">")
}
