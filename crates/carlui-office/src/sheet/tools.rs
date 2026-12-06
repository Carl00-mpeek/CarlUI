//! Bu modül "tabloda Excel'in vazgeçilmez araçları: formülleriyle kopyala-
//! yapıştır, doldurma tutamacı, otomatik toplam, sıralama ve süzme, bölmeleri
//! dondurma, bul / değiştir ve sayfa sekmesi menüsü (ad değiştir, sil)"
//! sorununu çözüyor. Görünüm durumu (dondurma, süzgeç) sayfa adına göre tutulur;
//! kaydetmek kitabı yeniden yüklese de kaybolmaz.

use super::{
    formula,
    grid::{Geo, GREEN},
    view::{cursor, SheetView, MAX_C, MAX_R},
    Val,
};
use crate::{
    app::{self, Act, Cmd, Keys},
    clip,
    field::Field,
};
use carlui_core::t;
use carlui_ui::{
    glassmenu::{self, Icon, Row},
    paint::{Align, Painter, R, TEXT},
};
use std::collections::{BTreeSet, HashMap, HashSet};

pub const SUM: u8 = 1;
pub const SORT: u8 = 2;
pub const FILTER: u8 = 3;
pub const FREEZE: u8 = 4;
pub const FIND: u8 = 5;
pub const CF: u8 = 6;
pub const CHART: u8 = 7;
pub const DATA: u8 = 8;
pub const PAGE: u8 = 9;
pub const ASK_OK: u8 = 30;
pub const ASK_CANCEL: u8 = 31;
const NEXT: u8 = 20;
const REPLACE: u8 = 21;
const REPLACE_ALL: u8 = 22;
const CLOSE: u8 = 23;
const INK: u32 = 0x1F1F1F;

/// Süzgeç: başlık satırı, sütun aralığı ve sütun başına gizlenen değerler.
#[derive(Clone, Default)]
pub struct Filter {
    pub row: u32,
    pub c0: u32,
    pub c1: u32,
    pub off: HashMap<u32, HashSet<String>>,
}

#[derive(Clone, Default)]
pub struct Pane {
    /// Donmuş (satır, sütun) sayısı.
    pub freeze: (u32, u32),
    pub filter: Option<Filter>,
    /// Süzgecin gizlediği satırlar.
    pub hidden: BTreeSet<u32>,
}

pub struct Find {
    pub what: Field,
    pub with: Field,
    pub replace: bool,
    pub on_with: bool,
    /// Klavye bu panelde.
    pub active: bool,
    pub msg: String,
    pub panel: R,
    pub what_r: R,
    pub with_r: R,
}

impl Find {
    fn field(&mut self) -> &mut Field {
        if self.on_with && self.replace {
            &mut self.with
        } else {
            &mut self.what
        }
    }
}

impl SheetView {
    pub(super) fn pane(&self) -> Option<&Pane> {
        self.panes.get(&self.book.sheets[self.sh].name)
    }

    fn pane_mut(&mut self) -> &mut Pane {
        let n = self.book.sheets[self.sh].name.clone();
        self.panes.entry(n).or_default()
    }

    pub(super) fn frozen(&self) -> (u32, u32) {
        self.pane().map_or((0, 0), |p| p.freeze)
    }

    pub(super) fn hidden(&self, r: u32) -> bool {
        self.pane().is_some_and(|p| p.hidden.contains(&r))
    }

    pub(super) fn tool(&mut self, id: u8) {
        if id != NEXT && id != REPLACE && id != REPLACE_ALL && id != CLOSE && id != ASK_OK && id != ASK_CANCEL && !self.commit() {
            return;
        }
        match id {
            SUM => self.auto_sum(),
            SORT => self.sort_menu(),
            FILTER => self.toggle_filter(),
            FREEZE => self.freeze_menu(),
            FIND => self.open_find(false),
            NEXT => self.find_next(),
            REPLACE => self.replace_one(),
            REPLACE_ALL => self.replace_all(),
            CLOSE => self.find = None,
            CF => self.cf_menu(),
            CHART => self.chart_menu(),
            DATA => self.data_menu(),
            PAGE => self.page_menu(),
            ASK_OK => self.ask_ok(),
            ASK_CANCEL => self.ask = None,
            _ => {}
        }
    }

    // ---- Pano ----

    /// Seçimi panoya (metin olarak) ve uygulama içi panoya (formülleriyle) koyar.
    pub(super) fn copy_cells(&mut self, cut: bool) -> bool {
        let (a, b) = self.sel_used();
        let c = self.book.clip(self.sh, a, b, cut);
        let ok = clip::copy(app::hwnd(), &c.text);
        if ok {
            self.clip = Some(c);
        }
        ok
    }

    /// Panodaki metin bizim kopyaladığımızsa hücreleri formülleriyle yapıştırır.
    pub(super) fn paste_clip(&mut self, text: &str) -> bool {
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

    // ---- Doldurma ----

    /// Doldurma tutamacının (seçimin sağ alt köşesindeki kare) yeri.
    pub(super) fn handle_rect(&self) -> Option<R> {
        let (a, b) = self.sel();
        let s = self.range_rect(&self.geo, a, b)?;
        Some(R::new(s.right() - 5.0, s.bottom() - 5.0, 10.0, 10.0))
    }

    /// Aralığın ekrandaki çerçevesi (görünmeyen başı kenardan biraz taşar).
    pub(super) fn range_rect(&self, g: &Geo, a: (u32, u32), b: (u32, u32)) -> Option<R> {
        let vis_c: Vec<_> = g.cols.iter().filter(|c| c.0 >= a.1 && c.0 <= b.1).collect();
        let vis_r: Vec<_> = g.rows.iter().filter(|r| r.0 >= a.0 && r.0 <= b.0).collect();
        let (c0, c1) = (vis_c.first()?, vis_c.last()?);
        let (r0, r1) = (vis_r.first()?, vis_r.last()?);
        let x0 = if c0.0 > a.1 { c0.1 - 3.0 } else { c0.1 };
        let y0 = if r0.0 > a.0 { r0.1 - 3.0 } else { r0.1 };
        let (x1, y1) = (c1.1 + c1.2, r1.1 + r1.2);
        Some(R::new(x0 - 1.0, y0 - 1.0, x1 - x0 + 1.0, y1 - y0 + 1.0))
    }

    /// Tutamaç `to` hücresine sürüklendi: (dikey mi, kaç hücre).
    pub(super) fn fill_plan(&self, to: (u32, u32)) -> Option<(bool, i64)> {
        let (a, b) = self.sel();
        let d = |v: u32, lo: u32, hi: u32| if v > hi { (v - hi) as i64 } else if v < lo { -((lo - v) as i64) } else { 0 };
        let (dr, dc) = (d(to.0, a.0, b.0), d(to.1, a.1, b.1));
        if dr == 0 && dc == 0 {
            None
        } else if dr.abs() >= dc.abs() {
            (b.0 != MAX_R).then_some((true, dr))
        } else {
            (b.1 != MAX_C).then_some((false, dc))
        }
    }

    /// Doldurulacak aralık (seçim dahil).
    pub(super) fn fill_area(&self, (vertical, n): (bool, i64)) -> ((u32, u32), (u32, u32)) {
        let (mut a, mut b) = self.sel();
        let grow = |lo: &mut u32, hi: &mut u32, max: u32| {
            if n > 0 {
                *hi = (*hi as i64 + n).min(max as i64) as u32;
            } else {
                *lo = (*lo as i64 + n).max(0) as u32;
            }
        };
        if vertical {
            grow(&mut a.0, &mut b.0, MAX_R);
        } else {
            grow(&mut a.1, &mut b.1, MAX_C);
        }
        (a, b)
    }

    pub(super) fn fill_to(&mut self, plan: (bool, i64)) {
        let (a, b) = self.sel_used();
        let area = self.fill_area(plan);
        let u = self.book.fill(self.sh, a, b, plan.0, plan.1);
        self.push(u);
        self.act = area.0;
        self.end = area.1;
    }

    /// Tutamaca çift tık: yandaki sütunun dolu olduğu yere kadar aşağı doldur.
    pub(super) fn fill_down_auto(&mut self) {
        let (a, b) = self.sel_used();
        let run = |c: u32| (b.0 + 1..=MAX_R).take_while(|r| self.filled(*r, c)).count() as i64;
        let n = if a.1 > 0 { run(a.1 - 1) } else { 0 };
        let n = if n == 0 { run(b.1 + 1) } else { n };
        if n > 0 {
            self.fill_to((true, n));
        }
    }

    /// Ctrl+D / Ctrl+R: seçimin ilk satırını (sütununu) seçime yay.
    pub(super) fn fill_sel(&mut self, down: bool) {
        if !self.commit() {
            return;
        }
        let (a, b) = self.sel();
        let (_, b2) = self.sel_used();
        let u = if down && b.0 > a.0 {
            self.book.fill(self.sh, a, (a.0, b2.1), true, (b.0.min(MAX_R) - a.0) as i64)
        } else if !down && b.1 > a.1 {
            self.book.fill(self.sh, a, (b2.0, a.1), false, (b.1.min(MAX_C) - a.1) as i64)
        } else {
            return;
        };
        self.push(u);
    }

    // ---- Otomatik toplam ----

    fn num(&self, r: u32, c: u32) -> bool {
        matches!(self.book.sheets[self.sh].get(r, c).map(|x| &x.v), Some(Val::Num(_)))
    }

    fn blank(&self, r: u32, c: u32) -> bool {
        matches!(self.book.sheets[self.sh].get(r, c).map(|x| &x.v), None | Some(Val::Empty))
    }

    /// Tek hücrede: üstteki (yoksa soldaki) sayıların toplamını yazmaya başlar.
    /// Aralıkta: her sütunun altına toplamını yazar.
    fn auto_sum(&mut self) {
        let (a, b) = self.sel();
        if a == b {
            let (r, c) = a;
            // Excel gibi: hemen üstteki boşlukları atlayıp sayı bloğunu bulur.
            let span = |at: u32, cell: &dyn Fn(u32) -> (bool, bool)| {
                let mut i = at;
                while i > 0 && at - i < 1000 && cell(i - 1).0 {
                    i -= 1;
                }
                let gap = i;
                while i > 0 && cell(i - 1).1 {
                    i -= 1;
                }
                (i < gap).then_some(i)
            };
            let up = span(r, &|i| (self.blank(i, c), self.num(i, c)));
            let range = if let Some(r0) = up {
                Some(format!("{}:{}", formula::cell_name(r0, c), formula::cell_name(r - 1, c)))
            } else {
                span(c, &|i| (self.blank(r, i), self.num(r, i))).map(|c0| format!("{}:{}", formula::cell_name(r, c0), formula::cell_name(r, c - 1)))
            };
            let name = t!("TOPLA", "SUM");
            let text = format!("={name}({})", range.as_deref().unwrap_or(""));
            self.start_edit(Some(&text), false);
            if let Some(e) = self.edit.as_mut() {
                e.typed = false;
                if range.is_none() {
                    e.field.caret -= 1;
                    e.field.anchor = e.field.caret;
                }
            }
            return;
        }
        let (a, b) = self.sel_used();
        let r = b.0 + 1;
        if r > MAX_R {
            return;
        }
        let cols: Vec<u32> = (a.1..=b.1).filter(|c| (a.0..=b.0).any(|rr| self.num(rr, *c))).collect();
        if cols.is_empty() {
            return;
        }
        let u = self.book.snapshot(self.sh, cols.iter().map(|c| (r, *c)));
        for c in cols {
            let f = format!("=SUM({}:{})", formula::cell_name(a.0, c), formula::cell_name(b.0, c));
            self.book.set_input(self.sh, r, c, &f);
        }
        self.push(u);
        self.end = (r, b.1);
    }

    // ---- Sıralama ve süzgeç ----

    /// Hücrenin çevresindeki dolu blok (Excel'in "geçerli bölge"si).
    pub(super) fn region(&self, at: (u32, u32)) -> ((u32, u32), (u32, u32)) {
        let (mut a, mut b) = (at, at);
        loop {
            let mut grew = false;
            let cs = a.1.saturating_sub(1)..=(b.1 + 1).min(MAX_C);
            if a.0 > 0 && cs.clone().any(|c| self.filled(a.0 - 1, c)) {
                a.0 -= 1;
                grew = true;
            }
            if b.0 < MAX_R && cs.clone().any(|c| self.filled(b.0 + 1, c)) {
                b.0 += 1;
                grew = true;
            }
            let rs = a.0.saturating_sub(1)..=(b.0 + 1).min(MAX_R);
            if a.1 > 0 && rs.clone().any(|r| self.filled(r, a.1 - 1)) {
                a.1 -= 1;
                grew = true;
            }
            if b.1 < MAX_C && rs.clone().any(|r| self.filled(r, b.1 + 1)) {
                b.1 += 1;
                grew = true;
            }
            if !grew {
                return (a, b);
            }
        }
    }

    /// İlk satır başlık mı: hepsi yazı ve (altında sayı var ya da kalın).
    pub(super) fn has_header(&self, a: (u32, u32), b: (u32, u32)) -> bool {
        if a.0 >= b.0 {
            return false;
        }
        let s = &self.book.sheets[self.sh];
        let first: Vec<_> = (a.1..=b.1).filter_map(|c| s.get(a.0, c)).filter(|x| x.v != Val::Empty).collect();
        if first.is_empty() || !first.iter().all(|x| matches!(x.v, Val::Str(_))) {
            return false;
        }
        let bold = first.iter().any(|x| self.book.look(x.s).bold);
        let nums_below = (a.1..=b.1).any(|c| (a.0 + 1..=b.0.min(a.0 + 50)).any(|r| s.get(r, c).is_some_and(|x| !matches!(x.v, Val::Str(_) | Val::Empty))));
        bold || nums_below
    }

    /// Sıralanacak aralık: süzgeç varsa onun tablosu, tek hücrede çevresindeki blok.
    fn sort_target(&self) -> Option<((u32, u32), (u32, u32), bool)> {
        let col = self.act.1;
        if let Some(f) = self.pane().and_then(|p| p.filter.as_ref()).filter(|f| col >= f.c0 && col <= f.c1 && self.act.0 >= f.row) {
            let last = self.filter_end(f) - 1;
            return Some(((f.row, f.c0), (last, f.c1), true));
        }
        let (a, b) = self.sel();
        if a == b {
            let (a, b) = self.region(a);
            if a == b && !self.filled(a.0, a.1) {
                return None;
            }
            return Some((a, b, self.has_header(a, b)));
        }
        let (a, b) = self.sel_used();
        Some((a, b, false))
    }

    pub(super) fn sort(&mut self, desc: bool) {
        if !self.commit() {
            return;
        }
        let Some((a, b, header)) = self.sort_target() else { return };
        let u = self.book.sort_rows(self.sh, a, b, self.act.1, desc, header);
        if !u.cells.is_empty() {
            self.push(u);
        }
        self.apply_filter();
    }

    fn sort_menu(&mut self) {
        let rows = vec![
            Row::Item { id: 1, text: t!("A → Z sırala", "Sort A → Z").into(), icon: Icon::Glyph('\u{E74A}', None) },
            Row::Item { id: 2, text: t!("Z → A sırala", "Sort Z → A").into(), icon: Icon::Glyph('\u{E74B}', None) },
        ];
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(1) => self.sort(false),
            Some(2) => self.sort(true),
            _ => {}
        }
    }

    pub(super) fn toggle_filter(&mut self) {
        if self.pane().is_some_and(|p| p.filter.is_some()) {
            let p = self.pane_mut();
            p.filter = None;
            p.hidden.clear();
            return;
        }
        let (a, b) = self.sel();
        let (a, b) = if a == b { self.region(a) } else { self.sel_used() };
        if a == b && !self.filled(a.0, a.1) {
            app::toast(t!("Süzmek için bir tablo seçin", "Select a table to filter"));
            return;
        }
        self.pane_mut().filter = Some(Filter { row: a.0, c0: a.1, c1: b.1, off: HashMap::new() });
        self.apply_filter();
    }

    /// Süzgecin kapsadığı satırların sonu (hariç): başlığın altındaki ilk boş
    /// satıra kadar; Excel gibi tablonun hemen altına eklenen satırlar da girer.
    fn filter_end(&self, f: &Filter) -> u32 {
        let mut r = f.row + 1;
        while r <= MAX_R && (f.c0..=f.c1).any(|c| self.filled(r, c)) {
            r += 1;
        }
        r
    }

    /// Süzgece göre gizli satırları yeniden hesaplar.
    pub(super) fn apply_filter(&mut self) {
        let Some(f) = self.pane().and_then(|p| p.filter.clone()) else { return };
        let last = self.filter_end(&f);
        let hidden: BTreeSet<u32> = (f.row + 1..last).filter(|r| f.off.iter().any(|(c, set)| set.contains(&self.book.display(self.sh, *r, *c)))).collect();
        if hidden.contains(&self.act.0) {
            let r = (f.row..=MAX_R).find(|r| !hidden.contains(r)).unwrap_or(f.row);
            self.act = (r, self.act.1);
            self.end = self.act;
        }
        self.pane_mut().hidden = hidden;
    }

    /// Başlıktaki süzgeç düğmesi.
    pub(super) fn filter_button(&self, r: u32, c: u32) -> Option<R> {
        let f = self.pane()?.filter.as_ref()?;
        if r != f.row || c < f.c0 || c > f.c1 {
            return None;
        }
        let cr = self.cell_rect(r, c)?;
        let s = (cr.h - 4.0).clamp(10.0, 18.0);
        Some(R::new(cr.right() - s - 3.0, cr.y + (cr.h - s) / 2.0, s, s))
    }

    pub(super) fn filter_menu(&mut self, c: u32) {
        let Some(f) = self.pane().and_then(|p| p.filter.clone()) else { return };
        let last = self.filter_end(&f);
        let off = f.off.get(&c).cloned().unwrap_or_default();
        let mut vals: BTreeSet<String> = (f.row + 1..last).map(|r| self.book.display(self.sh, r, c)).collect();
        vals.extend(off.iter().cloned());
        let vals: Vec<String> = vals.into_iter().take(60).collect();
        let mut rows = vec![
            Row::Item { id: 1, text: t!("A → Z sırala", "Sort A → Z").into(), icon: Icon::Glyph('\u{E74A}', None) },
            Row::Item { id: 2, text: t!("Z → A sırala", "Sort Z → A").into(), icon: Icon::Glyph('\u{E74B}', None) },
            Row::Sep,
        ];
        if !off.is_empty() {
            rows.push(Row::Item { id: 3, text: t!("Bu sütunun süzgecini temizle", "Clear filter from this column").into(), icon: Icon::Glyph('\u{E894}', None) });
        }
        rows.push(Row::Item { id: 4, text: t!("Süzgeci kaldır", "Remove filter").into(), icon: Icon::Glyph('\u{E711}', None) });
        rows.push(Row::Sep);
        rows.push(Row::Header(t!("Görünen değerler", "Shown values").into()));
        for (i, v) in vals.iter().enumerate() {
            let text = if v.is_empty() { t!("(Boş)", "(Blanks)").to_string() } else { v.clone() };
            let icon = if off.contains(v) { Icon::None } else { Icon::Glyph('\u{E73E}', None) };
            rows.push(Row::Item { id: 100 + i, text, icon });
        }
        let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) else { return };
        match id {
            1 | 2 => {
                let last = last.saturating_sub(1).max(f.row);
                let u = self.book.sort_rows(self.sh, (f.row, f.c0), (last, f.c1), c, id == 2, true);
                if !u.cells.is_empty() {
                    self.push(u);
                }
            }
            3 => {
                if let Some(x) = self.pane_mut().filter.as_mut() {
                    x.off.remove(&c);
                }
            }
            4 => {
                self.toggle_filter();
                return;
            }
            i if i >= 100 => {
                let v = vals[i - 100].clone();
                if let Some(x) = self.pane_mut().filter.as_mut() {
                    let set = x.off.entry(c).or_default();
                    if !set.remove(&v) {
                        set.insert(v);
                    }
                    if set.is_empty() {
                        x.off.remove(&c);
                    }
                }
            }
            _ => {}
        }
        self.apply_filter();
    }

    // ---- Dondurma ----

    fn freeze_menu(&mut self) {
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
    pub(super) fn scroll_top(&self) -> u32 {
        self.top.max(self.frozen().0)
    }

    pub(super) fn scroll_left(&self) -> u32 {
        self.left.max(self.frozen().1)
    }

    // ---- Bul / değiştir ----

    pub(super) fn open_find(&mut self, replace: bool) {
        if !self.commit() {
            return;
        }
        match self.find.as_mut() {
            Some(f) => {
                f.replace |= replace;
                f.on_with = false;
                f.active = true;
                f.what.select_all();
            }
            None => {
                self.find = Some(Find { what: Field::new(""), with: Field::new(""), replace, on_with: false, active: true, msg: String::new(), panel: R::default(), what_r: R::default(), with_r: R::default() });
            }
        }
        app::caret_reset();
    }

    fn find_next(&mut self) {
        let Some(f) = self.find.as_mut() else { return };
        let what = f.what.text.clone();
        if what.is_empty() {
            return;
        }
        match self.book.find_next(self.sh, self.act, &what) {
            Some(k) => {
                self.go(k, false);
                if let Some(f) = self.find.as_mut() {
                    f.msg.clear();
                }
            }
            None => {
                if let Some(f) = self.find.as_mut() {
                    f.msg = t!("Bulunamadı", "Not found").into();
                }
            }
        }
    }

    fn replace_one(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let (what, with) = (f.what.text.clone(), f.with.text.clone());
        if what.is_empty() {
            return;
        }
        let (r, c) = self.act;
        if self.book.edit_text(self.sh, r, c).to_lowercase().contains(&what.to_lowercase()) {
            let u = self.book.snapshot(self.sh, [(r, c)]);
            if self.book.replace_in(self.sh, r, c, &what, &with) > 0 {
                self.book.recalc();
                self.push(u);
            }
        }
        self.find_next();
    }

    fn replace_all(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let (what, with) = (f.what.text.clone(), f.with.text.clone());
        if what.is_empty() {
            return;
        }
        let (n, u) = self.book.replace_all(self.sh, &what, &with);
        if n > 0 {
            self.push(u);
        }
        if let Some(f) = self.find.as_mut() {
            f.msg = format!("{n} {}", t!("hücre değişti", "cells changed"));
        }
    }

    /// Bul paneli açıkken tuşlar.
    pub(super) fn find_key(&mut self, vk: u16, k: &Keys) -> bool {
        match vk {
            0x1B => self.find = None,
            0x0D => {
                let on_with = self.find.as_ref().is_some_and(|f| f.on_with && f.replace);
                if on_with {
                    self.replace_one();
                } else {
                    self.find_next();
                }
            }
            0x09 => {
                if let Some(f) = self.find.as_mut().filter(|f| f.replace) {
                    f.on_with = !f.on_with;
                    f.field().select_all();
                }
            }
            0x46 | 0x48 if k.ctrl => self.open_find(vk == 0x48),
            0x41 if k.ctrl => {
                if let Some(f) = self.find.as_mut() {
                    f.field().select_all();
                }
            }
            0x56 if k.ctrl => {
                if let (Some(t), Some(f)) = (clip::paste(app::hwnd()), self.find.as_mut()) {
                    f.field().insert(t.lines().next().unwrap_or(""));
                }
            }
            0x43 if k.ctrl => {
                if let Some(f) = self.find.as_mut() {
                    let s = f.field().selected();
                    if !s.is_empty() {
                        clip::copy(app::hwnd(), &s);
                    }
                }
            }
            _ => return self.find.as_mut().is_some_and(|f| f.field().key(vk, k)),
        }
        true
    }

    pub(super) fn find_char(&mut self, ch: char) -> bool {
        match self.find.as_mut().filter(|f| f.active) {
            Some(f) => {
                f.field().insert(&ch.to_string());
                f.msg.clear();
                true
            }
            None => false,
        }
    }

    /// Panele tıklandıysa işler.
    pub(super) fn find_press(&mut self, pt: (f32, f32), shift: bool) -> bool {
        let rt = self.rt.clone();
        let Some(f) = self.find.as_mut() else { return false };
        if !f.panel.contains(pt) {
            f.active = false;
            return false;
        }
        f.active = true;
        if f.replace && f.with_r.contains(pt) {
            f.on_with = true;
            if let Some(rt) = rt.as_ref() {
                let r = f.with_r;
                f.with.click(rt, r, 13.0, pt.0, shift);
            }
        } else if f.what_r.contains(pt) {
            f.on_with = false;
            if let Some(rt) = rt.as_ref() {
                let r = f.what_r;
                f.what.click(rt, r, 13.0, pt.0, shift);
            }
        }
        app::caret_reset();
        true
    }

    pub(super) fn paint_find(&mut self, p: &mut Painter<Act>, g: &Geo) {
        let Some(f) = self.find.as_mut() else { return };
        let w = 400.0_f32.min(g.grid.w - 16.0);
        let h = if f.replace { 76.0 } else { 44.0 };
        let panel = R::new(g.grid.right() - w - 12.0, g.grid.y + 8.0, w, h);
        f.panel = panel;
        p.round(R::new(panel.x - 1.0, panel.y - 1.0, panel.w + 2.0, panel.h + 2.0), 8.0, 0xC8C8C8, 1.0);
        p.round(panel, 7.0, 0xFFFFFF, 1.0);
        let caret = app::caret_on() && f.active;
        let btn = |p: &mut Painter<Act>, r: R, label: &str, id: u8| {
            p.round(r, 5.0, if p.hover(r) { 0xE4E4E4 } else { 0xF0F0F0 }, 1.0);
            p.text(label, r, 12.0, false, INK, 1.0, Align::Center);
            p.hit(r, Act::View(Cmd::Tool(id)));
        };
        let bw = 74.0;
        let fw = panel.w - 20.0 - bw * 2.0 - 12.0;
        let y = panel.y + 8.0;
        f.what_r = R::new(panel.x + 10.0, y, fw, 28.0);
        let focus = |on: bool| if on { GREEN } else { 0xC8C8C8 };
        let on_what = !(f.on_with && f.replace);
        p.round(R::new(f.what_r.x - 1.0, f.what_r.y - 1.0, f.what_r.w + 2.0, f.what_r.h + 2.0), 5.0, focus(on_what && f.active), 1.0);
        p.round(f.what_r, 4.0, 0xFFFFFF, 1.0);
        if f.what.text.is_empty() {
            p.text(t!("Bul", "Find"), R::new(f.what_r.x + 5.0, f.what_r.y, f.what_r.w, f.what_r.h), 13.0, false, INK, 0.4, Align::Left);
        }
        let wr = f.what_r;
        f.what.draw(p, wr, 13.0, INK, caret && on_what);
        if !f.msg.is_empty() {
            let mw = p.fonts.width(&f.msg, 11.5, false) + 8.0;
            p.text(&f.msg, R::new(wr.right() - mw, wr.y, mw - 4.0, wr.h), 11.5, false, 0xC00000, 0.9, Align::Right);
        }
        let bx = wr.right() + 6.0;
        btn(p, R::new(bx, y, bw, 28.0), t!("Sonraki", "Next"), NEXT);
        btn(p, R::new(bx + bw + 6.0, y, bw, 28.0), t!("Kapat", "Close"), CLOSE);
        if f.replace {
            let y = y + 34.0;
            f.with_r = R::new(panel.x + 10.0, y, fw, 28.0);
            let wr = f.with_r;
            p.round(R::new(wr.x - 1.0, wr.y - 1.0, wr.w + 2.0, wr.h + 2.0), 5.0, focus(!on_what && f.active), 1.0);
            p.round(wr, 4.0, 0xFFFFFF, 1.0);
            if f.with.text.is_empty() {
                p.text(t!("Yerine", "Replace with"), R::new(wr.x + 5.0, wr.y, wr.w, wr.h), 13.0, false, INK, 0.4, Align::Left);
            }
            f.with.draw(p, wr, 13.0, INK, caret && !on_what);
            btn(p, R::new(bx, y, bw, 28.0), t!("Değiştir", "Replace"), REPLACE);
            btn(p, R::new(bx + bw + 6.0, y, bw, 28.0), t!("Tümü", "All"), REPLACE_ALL);
        }
    }

    // ---- Sayfa sekmeleri ----

    pub(super) fn tab_menu(&mut self, i: usize) {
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

    pub(super) fn cmd_add_sheet(&mut self) {
        if !self.commit() {
            return;
        }
        let i = self.book.add_sheet();
        // Aynı adlı silinmiş sayfanın bölmesi yeni sayfaya geçmesin.
        self.panes.remove(&self.book.sheets[i].name);
        self.dirty = true;
        self.pick(i);
    }

    pub(super) fn finish_rename(&mut self) {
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

    pub(super) fn rename_key(&mut self, vk: u16, k: &Keys) -> bool {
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
    pub(super) fn paint_rename(&mut self, p: &mut Painter<Act>, i: usize, r: R) {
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
