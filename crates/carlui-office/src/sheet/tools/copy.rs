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

    /// Panodaki metin bizim kopyaladığımızsa o hücreler.
    pub(in crate::sheet) fn own_clip(&self, text: &str) -> Option<crate::sheet::Clip> {
        let norm = |s: &str| s.replace("\r\n", "\n").trim_end_matches('\n').to_string();
        self.clip.clone().filter(|c| norm(&c.text) == norm(text))
    }

    /// Seçim kopyanın katıysa (ör. 1 hücre → 10 satır) kaç kez yapıştırılacağı.
    pub(in crate::sheet) fn tiles(&self, (h, w): (u32, u32)) -> (u32, u32) {
        let (a, b) = self.sel();
        let (sh, sw) = (b.0 - a.0 + 1, b.1 - a.1 + 1);
        if b.0 != MAX_R && b.1 != MAX_C && sh % h == 0 && sw % w == 0 {
            (sh / h, sw / w)
        } else {
            (1, 1)
        }
    }

    /// Panodaki metin bizim kopyaladığımızsa hücreleri formülleriyle yapıştırır.
    pub(in crate::sheet) fn paste_clip(&mut self, text: &str) -> bool {
        let Some(c) = self.own_clip(text) else { return false };
        let (a, (h, w)) = (self.sel().0, c.size());
        let tiles = self.tiles((h, w));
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
