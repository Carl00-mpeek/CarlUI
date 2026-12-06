//! Bu modül "grafik menüleri: ekle, türünü ve başlığını değiştir" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    pub(in crate::sheet) fn chart_right(&mut self, pt: (f32, f32)) -> bool {
        let Some((i, _)) = self.chart_at(pt) else { return false };
        if !self.commit() {
            return true;
        }
        self.chart = Some((self.sh, i));
        self.chart_edit_menu(i);
        true
    }

    fn kind_rows(&self, cur: Option<Kind>) -> Vec<Row> {
        let item = |id: usize, text: &str, g: char, k: Kind| Row::Item { id, text: if cur == Some(k) { format!("{text}  ✓") } else { text.into() }, icon: Icon::Glyph(g, None) };
        vec![
            item(1, t!("Sütun", "Column"), '\u{E9D2}', Kind::Column),
            item(2, t!("Çubuk", "Bar"), '\u{E8FD}', Kind::Bar),
            item(3, t!("Çizgi", "Line"), '\u{E9D9}', Kind::Line),
            item(4, t!("Pasta", "Pie"), '\u{EB05}', Kind::Pie),
        ]
    }

    pub(super) fn chart_edit_menu(&mut self, i: usize) {
        let cur = self.book.sheets[self.sh].charts[i].kind;
        let mut rows = vec![Row::Header(t!("Grafik türü", "Chart type").into())];
        rows.extend(self.kind_rows(Some(cur)));
        rows.push(Row::Sep);
        rows.push(Row::Item { id: 10, text: t!("Başlık…", "Title…").into(), icon: Icon::Glyph('\u{E8D2}', None) });
        rows.push(Row::Item { id: 11, text: t!("Grafiği sil", "Delete chart").into(), icon: Icon::Glyph('\u{E74D}', None) });
        let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) else { return };
        match id {
            1..=4 => {
                let k = [Kind::Column, Kind::Bar, Kind::Line, Kind::Pie][id - 1];
                self.chart_change(|c| c[i].kind = k);
            }
            10 => {
                let ch = &self.book.sheets[self.sh].charts[i];
                let cur = match &ch.title {
                    Some(t) => t.clone(),
                    None => data(&self.book, self.sh, ch).series.first().filter(|_| ch.series.len() == 1).map(|s| s.0.clone()).unwrap_or_default(),
                };
                self.ask(AskFor::ChartTitle(i), t!("Grafik başlığı", "Chart title"), &[(t!("Başlık", "Title"), &cur)]);
            }
            11 => {
                self.chart_change(|c| {
                    c.remove(i);
                });
                self.chart = None;
            }
            _ => {}
        }
    }

    pub(in crate::sheet) fn chart_title(&mut self, i: usize, vals: &[String]) -> Result<(), String> {
        let t = vals.first().map(|s| s.trim().to_string()).unwrap_or_default();
        if i < self.book.sheets[self.sh].charts.len() {
            self.chart_change(|c| c[i].title = Some(t));
        }
        Ok(())
    }

    /// Araç çubuğundaki "grafik ekle".
    pub(in crate::sheet) fn chart_menu(&mut self) {
        if !self.commit() {
            return;
        }
        let mut rows = vec![Row::Header(t!("Grafik ekle", "Insert chart").into())];
        rows.extend(self.kind_rows(None));
        let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) else { return };
        let Some(kind) = [Kind::Column, Kind::Bar, Kind::Line, Kind::Pie].get(id.wrapping_sub(1)).copied() else { return };
        let (a, b) = self.sel_used();
        let (a, b) = if a == b { region(&self.book.sheets[self.sh], a) } else { (a, b) };
        match from_selection(&self.book, self.sh, a, b, kind) {
            Some(ch) => {
                let n = self.book.sheets[self.sh].charts.len();
                self.chart_change(|c| c.push(ch));
                self.chart = Some((self.sh, n));
                let r = self.chart_rect(&self.book.sheets[self.sh].charts[n]);
                if r.right() > self.geo.grid.right() {
                    let c = self.book.sheets[self.sh].charts[n].from.c;
                    self.left = c.saturating_sub(2).max(self.left);
                }
            }
            None => app::toast(t!("Grafik için sayı içeren bir aralık seçin", "Select a range that contains numbers")),
        }
    }
}

#[allow(dead_code)]
fn _unused(_: HashMap<(), ()>) {}
