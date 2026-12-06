//! Bu modül "sayfa düzeni nasıl ayarlanır" sorununu çözüyor: araç çubuğundaki
//! menü, seçili satırları başlık yapma ve yazdırma alanı. Her değişiklik geri alınır.

use super::super::{
    formula, names,
    view::{cursor, SheetView, MAX_C, MAX_R},
};
use super::{Setup, NARROW, NORMAL, WIDE};
use crate::app;
use carlui_core::t;
use carlui_ui::glassmenu::{self, Icon, Row};

/// Alt bilgide ortada "2 / 5".
pub(super) const PAGE_NO: &str = "&C&P / &N";

fn pick(id: usize, text: &str, on: bool) -> Row {
    Row::Item { id, text: text.into(), icon: if on { Icon::Glyph('\u{E73E}', None) } else { Icon::None } }
}

impl SheetView {
    pub(in crate::sheet) fn page_menu(&mut self) {
        let set = self.book.sheets[self.sh].page.clone();
        let titles = self.book.name_areas(self.sh, names::TITLES);
        let (trows, tcols) = (titles.iter().any(|(_, b)| b.1 >= MAX_C), titles.iter().any(|(_, b)| b.1 < MAX_C));
        let area = self.book.sheet_name(self.sh, names::AREA).is_some();
        let mut rows = vec![
            Row::Header(t!("Yön ve kâğıt", "Orientation and paper").into()),
            pick(1, t!("Dikey", "Portrait"), !set.landscape),
            pick(2, t!("Yatay", "Landscape"), set.landscape),
            pick(3, "A4", set.paper == 9),
            pick(4, "A3", set.paper == 8),
            pick(17, "Letter", set.paper == 1),
            Row::Header(t!("Ölçek", "Scale").into()),
            pick(5, t!("Gerçek boyut", "Actual size"), set.fit.is_none() && set.scale == 100),
            pick(6, t!("Sütunları bir sayfa genişliğine sığdır", "Fit all columns on one page"), set.fit == Some((1, 0))),
            pick(7, t!("Tamamını tek sayfaya sığdır", "Fit sheet on one page"), set.fit == Some((1, 1))),
            Row::Header(t!("Kenar boşlukları", "Margins").into()),
            pick(8, t!("Normal", "Normal"), set.margins == NORMAL),
            pick(9, t!("Dar", "Narrow"), set.margins == NARROW),
            pick(10, t!("Geniş", "Wide"), set.margins == WIDE),
            Row::Sep,
            pick(11, t!("Kılavuz çizgilerini yazdır", "Print gridlines"), set.lines),
            pick(12, t!("Sayfa numarası", "Page numbers"), set.footer.contains("&P")),
            pick(13, if trows { t!("Üstte yinelenen satırlar", "Rows repeated at top") } else { t!("Seçili satırları her sayfada yinele", "Repeat selected rows on every page") }, trows),
            pick(14, if tcols { t!("Solda yinelenen sütunlar", "Columns repeated at left") } else { t!("Seçili sütunları her sayfada yinele", "Repeat selected columns on every page") }, tcols),
            Row::Sep,
            pick(15, t!("Seçimi yazdırma alanı yap", "Set selection as print area"), false),
        ];
        if area {
            rows.push(pick(16, t!("Yazdırma alanını temizle", "Clear print area"), false));
        }
        let (a, b) = self.sel();
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(1) => self.page_change(|s| s.landscape = false),
            Some(2) => self.page_change(|s| s.landscape = true),
            Some(3) => self.page_change(|s| s.paper = 9),
            Some(4) => self.page_change(|s| s.paper = 8),
            Some(17) => self.page_change(|s| s.paper = 1),
            Some(5) => self.page_change(|s| (s.fit, s.scale) = (None, 100)),
            Some(6) => self.page_change(|s| s.fit = Some((1, 0))),
            Some(7) => self.page_change(|s| s.fit = Some((1, 1))),
            Some(8) => self.page_change(|s| s.margins = NORMAL),
            Some(9) => self.page_change(|s| s.margins = NARROW),
            Some(10) => self.page_change(|s| s.margins = WIDE),
            Some(11) => self.page_change(|s| s.lines = !s.lines),
            Some(12) => self.page_change(toggle_numbers),
            Some(13) => self.set_titles(true, (!trows).then_some((a.0, b.0.min(a.0 + 50)))),
            Some(14) => self.set_titles(false, (!tcols).then_some((a.1, b.1.min(a.1 + 50)))),
            Some(15) => self.set_print_area(),
            Some(16) => self.set_print_name(names::AREA, None),
            _ => {}
        }
    }

    fn page_change(&mut self, f: impl FnOnce(&mut Setup)) {
        let mut new = self.book.sheets[self.sh].page.clone();
        f(&mut new);
        if new != self.book.sheets[self.sh].page {
            let u = self.book.snapshot_all(self.sh);
            let s = &mut self.book.sheets[self.sh];
            s.page = new;
            s.page_dirty = true;
            self.push(u);
        }
    }

    pub(super) fn set_print_name(&mut self, name: &str, refers: Option<String>) {
        let u = self.book.snapshot_all(self.sh);
        if self.book.set_sheet_name(self.sh, name, refers) {
            self.push(u);
        }
    }

    fn set_print_area(&mut self) {
        let (a, b) = self.sel();
        let sheet = formula::quote_sheet(&self.book.sheets[self.sh].name);
        let (ca, cb) = (formula::col_name(a.1), formula::col_name(b.1));
        let at = if b.0 >= MAX_R {
            format!("${ca}:${cb}")
        } else if b.1 >= MAX_C {
            format!("${}:${}", a.0 + 1, b.0 + 1)
        } else {
            format!("${ca}${}:${cb}${}", a.0 + 1, b.0 + 1)
        };
        self.set_print_name(names::AREA, Some(format!("{sheet}!{at}")));
    }

    /// Yinelenen satırlar (`rows`) ya da sütunlar; öbür yöndeki başlık korunur.
    pub(super) fn set_titles(&mut self, rows: bool, span: Option<(u32, u32)>) {
        let old = self.book.name_areas(self.sh, names::TITLES);
        let mut cols = old.iter().find(|(_, b)| b.0 >= MAX_R && b.1 < MAX_C).map(|(a, b)| (a.1, b.1));
        let mut lines = old.iter().find(|(_, b)| b.1 >= MAX_C).map(|(a, b)| (a.0, b.0));
        if rows {
            lines = span;
        } else {
            cols = span;
        }
        let sheet = formula::quote_sheet(&self.book.sheets[self.sh].name);
        let mut parts = Vec::new();
        if let Some((a, b)) = cols {
            parts.push(format!("{sheet}!${}:${}", formula::col_name(a), formula::col_name(b)));
        }
        if let Some((a, b)) = lines {
            parts.push(format!("{sheet}!${}:${}", a + 1, b + 1));
        }
        self.set_print_name(names::TITLES, (!parts.is_empty()).then(|| parts.join(",")));
    }
}

/// Sayfa numarasını açar / kapar; kullanıcının alt bilgisi varsa sağına eklenir.
fn toggle_numbers(s: &mut Setup) {
    const RIGHT: &str = "&R&P / &N";
    s.footer = match s.footer.as_str() {
        "" => PAGE_NO.into(),
        f if f.ends_with(RIGHT) => f[..f.len() - RIGHT.len()].into(),
        f if f.contains("&P") => String::new(),
        f => format!("{f}{RIGHT}"),
    };
}
