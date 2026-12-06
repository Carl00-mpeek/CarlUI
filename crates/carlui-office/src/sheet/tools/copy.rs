//! Bu modül "hücreleri formülleriyle kopyalayıp yapıştıralım" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    // ---- Pano ----

    /// Seçimi panoya (metin olarak) ve uygulama içi panoya (formülleriyle) koyar.
    pub(in crate::sheet) fn copy_cells(&mut self, cut: bool) -> bool {
        let (a, b) = self.sel_used();
        let c = self.book.clip(self.sh, a, b, cut);
        let ok = clip::copy(app::hwnd(), &c.text);
        if ok {
            self.clip = Some(c);
        }
        ok
    }

    /// Panodaki metin bizim kopyaladığımızsa hücreleri formülleriyle yapıştırır.
    pub(in crate::sheet) fn paste_clip(&mut self, text: &str) -> bool {
        let norm = |s: &str| s.replace("\r\n", "\n").trim_end_matches('\n').to_string();
        let Some(c) = self.clip.clone().filter(|c| norm(&c.text) == norm(text)) else { return false };
        let (a, b) = self.sel();
        let h = c.cells.len().max(1) as u32;
        let w = c.cells.first().map_or(1, |r| r.len().max(1)) as u32;
        let (sh, sw) = (b.0 - a.0 + 1, b.1 - a.1 + 1);
        // Seçim kopyanın katıysa (ör. 1 hücre → 10 satır) her yere yapıştır.
        let tiles = if b.0 != MAX_R && b.1 != MAX_C && sh % h == 0 && sw % w == 0 { (sh / h, sw / w) } else { (1, 1) };
        let u = self.book.paste_cells(self.sh, a, &c, tiles);
        self.push(u);
        self.act = a;
        self.end = ((a.0 + h * tiles.0 - 1).min(MAX_R), (a.1 + w * tiles.1 - 1).min(MAX_C));
        if c.cut {
            self.clip = None;
        }
        true
    }
}
