//! Bu modül "üst satırları ve sol sütunları donduralım" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    // ---- Dondurma ----

    pub(super) fn freeze_menu(&mut self) {
        let mut rows = vec![
            Row::Item { id: 1, text: t!("Üst satırı dondur", "Freeze top row").into(), icon: Icon::Glyph('\u{E74A}', None) },
            Row::Item { id: 2, text: t!("İlk sütunu dondur", "Freeze first column").into(), icon: Icon::Glyph('\u{E76B}', None) },
            Row::Item { id: 3, text: t!("Seçili hücrenin üstünü ve solunu dondur", "Freeze above and left of selection").into(), icon: Icon::Glyph('\u{E840}', None) },
        ];
        if self.frozen() != (0, 0) {
            rows.push(Row::Sep);
            rows.push(Row::Item { id: 4, text: t!("Dondurmayı kaldır", "Unfreeze panes").into(), icon: Icon::Glyph('\u{E77A}', None) });
        }
        let to = match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(1) => (1, 0),
            Some(2) => (0, 1),
            Some(3) => (self.act.0.min(200), self.act.1.min(50)),
            Some(4) => (0, 0),
            _ => return,
        };
        // Dondurulan bölüm baştan gösterilir.
        if to.0 > 0 {
            self.top = 0;
        }
        if to.1 > 0 {
            self.left = 0;
        }
        self.pane_mut().freeze = to;
    }

    /// Görünen ilk kaydırılabilir satır / sütun (donmuşların altı).
    pub(in crate::sheet) fn scroll_top(&self) -> u32 {
        self.top.max(self.frozen().0)
    }

    pub(in crate::sheet) fn scroll_left(&self) -> u32 {
        self.left.max(self.frozen().1)
    }
}
