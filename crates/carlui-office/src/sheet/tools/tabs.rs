//! Bu modül "sayfa sekmesi: ekle, sil, taşı, adını değiştir" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    // ---- Sayfa sekmeleri ----

    pub(in crate::sheet) fn tab_menu(&mut self, i: usize) {
        self.pick(i);
        let mut rows = vec![Row::Item { id: 1, text: t!("Yeniden adlandır", "Rename").into(), icon: Icon::Glyph('\u{E8AC}', None) }];
        if self.book.sheets.len() > 1 {
            rows.push(Row::Item { id: 2, text: t!("Sil", "Delete").into(), icon: Icon::Glyph('\u{E74D}', None) });
        }
        rows.push(Row::Sep);
        rows.push(Row::Item { id: 3, text: t!("Yeni sayfa ekle", "Insert sheet").into(), icon: Icon::Glyph('\u{E710}', None) });
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(1) => {
                let mut f = Field::new(&self.book.sheets[i].name);
                f.select_all();
                self.rename = Some((i, f));
                app::caret_reset();
            }
            Some(2) => {
                // Bölme (süzgeç/dondurma) silinmez: Ctrl+Z sayfayla birlikte geri getirir.
                if let Some(u) = self.book.delete_sheet(i) {
                    self.push(u);
                    self.sh = i.min(self.book.sheets.len() - 1);
                    self.act = (0, 0);
                    self.end = (0, 0);
                    self.top = 0;
                    self.left = 0;
                    app::toast(t!("Sayfa silindi (Ctrl+Z geri alır)", "Sheet deleted (Ctrl+Z to undo)"));
                }
            }
            Some(3) => self.cmd_add_sheet(),
            _ => {}
        }
    }

    pub(in crate::sheet) fn cmd_add_sheet(&mut self) {
        if !self.commit() {
            return;
        }
        let i = self.book.add_sheet();
        // Aynı adlı silinmiş sayfanın bölmesi yeni sayfaya geçmesin.
        self.panes.remove(&self.book.sheets[i].name);
        self.dirty = true;
        self.pick(i);
    }

    pub(in crate::sheet) fn finish_rename(&mut self) {
        let Some((i, f)) = self.rename.take() else { return };
        let Some(old) = self.book.sheets.get(i).map(|s| s.name.clone()) else { return };
        if f.text.trim() == old {
            return;
        }
        match self.book.rename_sheet(i, &f.text) {
            Ok(u) => {
                self.push(u);
                if let Some(p) = self.panes.remove(&old) {
                    self.panes.insert(self.book.sheets[i].name.clone(), p);
                }
            }
            Err(e) => app::toast(e),
        }
    }

    pub(in crate::sheet) fn rename_key(&mut self, vk: u16, k: &Keys) -> bool {
        match vk {
            0x0D => self.finish_rename(),
            0x1B => self.rename = None,
            0x41 if k.ctrl => {
                if let Some((_, f)) = self.rename.as_mut() {
                    f.select_all();
                }
            }
            _ => return self.rename.as_mut().is_some_and(|(_, f)| f.key(vk, k)),
        }
        true
    }

    /// Ad değiştirilen sekmenin üstüne yazı kutusu.
    pub(in crate::sheet) fn paint_rename(&mut self, p: &mut Painter<Act>, i: usize, r: R) {
        let Some((j, f)) = self.rename.as_mut() else { return };
        if *j != i {
            return;
        }
        let w = (p.fonts.width(&f.text, 12.5, false) + 24.0).max(r.w).max(90.0);
        let r = R::new(r.x, r.y, w, r.h);
        p.round(r, 5.0, 0x000000, 0.35);
        p.round(R::new(r.x, r.bottom() - 2.0, r.w, 2.0), 1.0, p.accent, 1.0);
        f.draw(p, R::new(r.x + 4.0, r.y, r.w - 8.0, r.h), 12.5, TEXT, app::caret_on());
    }
}
