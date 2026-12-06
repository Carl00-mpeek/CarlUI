//! Bu modül "metni böl, temizle ve özel yapıştır komutları ekrandan nasıl
//! verilsin" sorununu çözüyor.

use super::*;
use crate::{
    app, clip,
    sheet::{
        ask::AskFor,
        say,
        view::{cursor, SheetView},
    },
};
use carlui_core::t;
use carlui_ui::glassmenu::{self, Icon, Row};

fn item(id: usize, text: &str, g: char) -> Row {
    Row::Item { id, text: text.into(), icon: Icon::Glyph(g, None) }
}

impl SheetView {
    // ---- Metni sütunlara böl ----

    pub(in crate::sheet) fn split_menu(&mut self) {
        let (a, b) = self.sel_used();
        if a.1 != b.1 {
            app::note(t!("Tek bir sütun seçin", "Select a single column"));
            return;
        }
        let kinds = [(",", t!("Virgül", "Comma")), (";", t!("Noktalı virgül", "Semicolon")), ("\t", t!("Sekme", "Tab")), (" ", t!("Boşluk", "Space")), ("|", "|"), ("-", "-"), ("/", "/")];
        let mut rows = vec![Row::Header(t!("Ayırıcı", "Separator").into())];
        for (i, (d, name)) in kinds.iter().enumerate() {
            let n = self.book.split_size(self.sh, (a.0, b.0), a.1, d).0;
            if n > 1 {
                rows.push(item(i + 1, &say(format!("{name} ({n} sütun)"), format!("{name} ({n} columns)")), '\u{E8E9}'));
            }
        }
        rows.push(item(20, t!("Başka bir ayırıcı…", "Other separator…"), '\u{E70F}'));
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(20) => self.ask(AskFor::Split, t!("Metni sütunlara böl", "Text to columns"), &[(t!("Ayırıcı", "Separator"), "")]),
            Some(i) => {
                let _ = self.split_apply(kinds[i - 1].0);
            }
            None => {}
        }
    }

    pub(in crate::sheet) fn split_apply(&mut self, d: &str) -> Result<(), String> {
        let (a, b) = self.sel_used();
        let (rows, col) = ((a.0, b.0), a.1);
        let (n, hit) = self.book.split_size(self.sh, rows, col, d);
        if d.is_empty() || a.1 != b.1 || n < 2 {
            return Err(t!("Seçimde bu ayırıcı yok", "Separator not found").into());
        }
        let mut undo = None;
        if hit > 0 {
            let ask = vec![
                Row::Header(say(format!("Sağda {hit} dolu hücre var"), format!("{hit} cells to the right have data"))),
                item(1, t!("Araya sütun ekle", "Insert columns"), '\u{E710}'),
                item(2, t!("Üstüne yaz", "Overwrite"), '\u{E70F}'),
            ];
            match glassmenu::run(app::hwnd(), ask, None, cursor()) {
                Some(1) => undo = Some(self.book.shift_lines(self.sh, false, col + 1, n as i64 - 1)),
                Some(2) => {}
                _ => return Ok(()),
            }
        }
        let u = self.book.split_text(self.sh, rows, col, d);
        // Sütun eklendiyse tüm sayfanın kaydı ikisini birden geri alır.
        self.push(undo.unwrap_or(u));
        self.act = a;
        self.end = (b.0, (col + n - 1).min(MAX_C));
        Ok(())
    }

    // ---- Temizle ----

    pub(in crate::sheet) fn tidy_sel(&mut self) {
        let (n, u) = self.book.tidy_text(self.sh, self.sel_used());
        self.cleaned(n, u, t!("Temizlenecek metin yok", "Nothing to clean"));
    }

    pub(in crate::sheet) fn numbers_sel(&mut self) {
        let (n, u) = self.book.text_to_numbers(self.sh, self.sel_used());
        self.cleaned(n, u, t!("Metin olarak duran sayı yok", "No numbers stored as text"));
    }

    fn cleaned(&mut self, n: usize, u: Undo, none: &'static str) {
        if n == 0 {
            app::note(none);
            return;
        }
        self.push(u);
        app::toast(say(format!("{n} hücre düzeltildi"), format!("{n} cells fixed")));
    }

    // ---- Özel yapıştır ----

    pub(in crate::sheet) fn special_menu(&mut self) {
        let rows = vec![
            Row::Header(t!("Özel yapıştır", "Paste special").into()),
            item(1, t!("Yalnızca değerler  (Ctrl+Shift+V)", "Values only  (Ctrl+Shift+V)"), '\u{E8EF}'),
            item(2, t!("Yalnızca formüller", "Formulas only"), '\u{E943}'),
            item(3, t!("Yalnızca biçim", "Formatting only"), '\u{E790}'),
            item(4, t!("Devrik (satır ↔ sütun)", "Transpose (rows ↔ columns)"), '\u{E8AB}'),
            Row::Sep,
            Row::Header(t!("Hedefteki sayılarla işlem", "Combine with target numbers").into()),
            item(5, t!("Topla", "Add"), '\u{E948}'),
            item(6, t!("Çıkar", "Subtract"), '\u{E949}'),
            item(7, t!("Çarp", "Multiply"), '\u{E947}'),
            item(8, t!("Böl", "Divide"), '\u{E94A}'),
        ];
        let how = match glassmenu::run_popup(app::hwnd(), rows, None, self.under_cell()) {
            Some(1) => Paste::Values,
            Some(2) => Paste::Formulas,
            Some(3) => Paste::Formats,
            Some(4) => Paste::Transpose,
            Some(i @ 5..=8) => Paste::Math(['+', '-', '*', '/'][i - 5]),
            _ => return,
        };
        self.special_paste(how);
    }

    pub(in crate::sheet) fn special_paste(&mut self, how: Paste) {
        if !self.commit() {
            return;
        }
        let Some(text) = clip::paste(app::hwnd()).filter(|t| !t.is_empty()) else { return };
        let own = self.own_clip(&text);
        if own.is_none() && matches!(how, Paste::Formats) {
            app::note(t!("Önce buradan bir hücre kopyalayın", "Copy a cell from here first"));
            return;
        }
        let mut c = own.unwrap_or_else(|| Clip::from_text(&text));
        if how == Paste::Transpose {
            c = c.transposed();
        }
        let (a, size) = (self.sel().0, c.size());
        let tiles = self.tiles(size);
        let u = self.book.paste_special(self.sh, a, &c, tiles, how);
        self.push(u);
        self.act = a;
        self.end = ((a.0 + size.0 * tiles.0 - 1).min(MAX_R), (a.1 + size.1 * tiles.1 - 1).min(MAX_C));
    }
}
