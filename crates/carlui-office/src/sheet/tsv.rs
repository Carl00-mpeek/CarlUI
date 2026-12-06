//! Bu modül "hücreleri sekmeli metin olarak panoya verelim, panodan alalım, silelim" sorununu
//! çözüyor.

use super::*;

impl Book {
    /// Seçili aralığı sekmeyle ayrılmış metne çevirir (Excel ile uyumlu pano).
    pub fn copy_tsv(&self, sh: usize, a: (u32, u32), b: (u32, u32)) -> String {
        let mut out = String::new();
        for r in a.0..=b.0 {
            let row: Vec<String> = (a.1..=b.1).map(|c| self.display(sh, r, c)).collect();
            out.push_str(&row.join("\t"));
            out.push_str("\r\n");
        }
        out
    }

    /// Sekmeli metni (r, c)'den başlayarak yapıştırır; geri alma kaydını döndürür.
    pub fn paste_tsv(&mut self, sh: usize, r: u32, c: u32, text: &str) -> Undo {
        let rows: Vec<Vec<&str>> = text.trim_end_matches(['\r', '\n']).split('\n').map(|l| l.trim_end_matches('\r').split('\t').collect()).collect();
        let keys: Vec<(u32, u32)> = rows.iter().enumerate().flat_map(|(i, row)| (0..row.len()).map(move |j| (r + i as u32, c + j as u32))).collect();
        let undo = self.snapshot(sh, keys);
        for (i, row) in rows.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                let (rr, cc) = (r + i as u32, c + j as u32);
                let style = self.sheets[sh].get(rr, cc).map(|x| x.s).unwrap_or(0);
                let mut cell = Cell { s: style, ..Default::default() };
                if let Some(f) = v.strip_prefix('=') {
                    cell.f = Some(formula::normalize(f));
                } else {
                    cell.v = parse_input(v);
                }
                self.put(sh, rr, cc, cell);
            }
        }
        self.recalc();
        undo
    }

    pub fn clear(&mut self, sh: usize, a: (u32, u32), b: (u32, u32)) -> Undo {
        let keys: Vec<(u32, u32)> = self.sheets[sh].cells.range((a.0, 0)..=(b.0, u32::MAX)).filter(|(k, _)| k.1 >= a.1 && k.1 <= b.1).map(|(k, _)| *k).collect();
        let undo = self.snapshot(sh, keys.clone());
        for k in keys {
            let s = self.sheets[sh].get(k.0, k.1).map(|x| x.s).unwrap_or(0);
            self.put(sh, k.0, k.1, Cell { s, ..Default::default() });
        }
        self.recalc();
        undo
    }
}
