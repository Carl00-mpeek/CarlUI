//! Bu modül "tablo hangi satır ve sütunlardan kâğıtlara bölünecek" sorununu
//! çözüyor: ölçek ya da sığdırma yüzdesi, her sayfada yinelenen başlıklar,
//! gizli satırların atlanması. Excel gibi önce aşağı, sonra sağa ilerler.

use super::super::{
    names::{self, Area},
    view::{SheetView, MAX_C, MAX_R},
    Cell, Sheet, Val,
};
use carlui_ui::paint::Fonts;
use std::ops::Range;

/// Dizin ve uzunluk (piksel).
type Line = (u32, f32);

/// Basılacak bir kâğıt: yinelenen başlıklar dahil sütun ve satırlar.
pub struct Cut {
    pub(super) cols: Vec<Line>,
    pub(super) rows: Vec<Line>,
    /// Baştaki yinelenen sütun / satır sayısı.
    pub(super) head: (usize, usize),
    pub(super) zoom: f32,
}

/// Öğeleri `avail` uzunluğundaki sayfalara böler. `title` (dizin aralığı) sonraki
/// sayfalarda başa yinelenir; dönen bayrak "bu sayfada başlık yinelenecek" demek.
pub(super) fn split(items: &[Line], title: Option<(u32, u32)>, title_len: f32, avail: f32) -> Vec<(bool, Range<usize>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < items.len() {
        // Sayfayı neredeyse dolduran başlık yinelenmez: gövdeye yer kalmazdı.
        let repeat = title.is_some_and(|t| items[i].0 > t.1) && title_len < avail * 0.8;
        let room = avail - if repeat { title_len } else { 0.0 };
        let from = i;
        let mut sum = 0.0;
        while i < items.len() && (i == from || sum + items[i].1 <= room + 0.01) {
            sum += items[i].1;
            i += 1;
        }
        out.push((repeat, from..i));
    }
    out
}

/// Sayfa sayısı `max`'ı aşmayan en büyük yüzde (10–100; `max` 0 ise sınırsız).
pub(super) fn fit_percent(items: &[Line], title: Option<(u32, u32)>, title_len: f32, avail: f32, max: u32) -> u32 {
    if max == 0 {
        return 100;
    }
    let (mut lo, mut hi) = (10u32, 100);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if split(items, title, title_len, avail * 100.0 / mid as f32).len() <= max as usize {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

/// Grafiklerin de sığdığı dolu alan (satır ve sütun sayısı).
fn used(s: &Sheet) -> (u32, u32) {
    let (mut r, mut c) = s.extent();
    for ch in &s.charts {
        r = r.max(ch.to.r + (ch.to.dy > 0) as u32);
        c = c.max(ch.to.c + (ch.to.dx > 0) as u32);
    }
    (r, c)
}

fn len(v: &[Line]) -> f32 {
    v.iter().map(|x| x.1).sum()
}

/// Bir yöndeki başlık: dizin aralığı ve basılacak satırları / sütunları.
#[derive(Default)]
struct Title {
    span: Option<(u32, u32)>,
    lines: Vec<Line>,
}

impl SheetView {
    /// Etkin sayfanın baskı sayfaları; sayfa boşsa liste de boş.
    pub(in crate::sheet) fn cuts(&mut self) -> Vec<Cut> {
        // Ölçüler %100'de alınır, yüzde sonra uygulanır.
        let zoom = std::mem::replace(&mut self.zoom, 1.0);
        let out = self.cuts_at_100();
        self.zoom = zoom;
        out
    }

    fn cols_px(&self, a: u32, b: u32) -> Vec<Line> {
        (a..=b).map(|c| (c, self.col_px(c))).filter(|c| c.1 > 0.0).collect()
    }

    fn rows_px(&self, a: u32, b: u32) -> Vec<Line> {
        (a..=b).map(|r| (r, self.row_px(r))).filter(|r| r.1 > 0.0).collect()
    }

    /// Yinelenen sütunlar ve satırlar.
    fn titles(&self) -> (Title, Title) {
        let (mut cols, mut rows) = (Title::default(), Title::default());
        for (a, b) in self.book.name_areas(self.sh, names::TITLES) {
            // Bozuk dosyada aralık çok uzun olabilir.
            if b.1 >= MAX_C {
                rows = Title { span: Some((a.0, b.0)), lines: self.rows_px(a.0, b.0.min(a.0 + 200)) };
            } else if b.0 >= MAX_R {
                cols = Title { span: Some((a.1, b.1)), lines: self.cols_px(a.1, b.1.min(a.1 + 200)) };
            }
        }
        (cols, rows)
    }

    fn cuts_at_100(&self) -> Vec<Cut> {
        let s = &self.book.sheets[self.sh];
        let (er, ec) = used(s);
        let mut areas: Vec<Area> = self.book.name_areas(self.sh, names::AREA);
        if areas.is_empty() {
            if er == 0 || ec == 0 {
                return Vec::new();
            }
            areas.push(((0, 0), (er - 1, self.spill_col(er, ec) - 1)));
        }
        let areas: Vec<(Vec<Line>, Vec<Line>)> = areas
            .into_iter()
            .map(|(a, b)| {
                // Tüm sütun / satır verilmişse dolu alanda biter.
                let r1 = if b.0 >= MAX_R { er.max(a.0 + 1) - 1 } else { b.0 };
                let c1 = if b.1 >= MAX_C { ec.max(a.1 + 1) - 1 } else { b.1 };
                (self.cols_px(a.1, c1), self.rows_px(a.0, r1))
            })
            .collect();
        let (tc, tr) = self.titles();
        let (cl, rl) = (len(&tc.lines), len(&tr.lines));
        let (pw, ph) = s.page.size();
        let m = s.page.margins_px();
        let (w, h) = ((pw - m[0] - m[1]).max(50.0), (ph - m[2] - m[3]).max(50.0));
        let pct = match s.page.fit {
            Some((fw, fh)) => areas.iter().map(|(c, r)| fit_percent(c, tc.span, cl, w, fw).min(fit_percent(r, tr.span, rl, h, fh))).min().unwrap_or(100),
            None => s.page.scale,
        };
        let zoom = pct as f32 / 100.0;
        let lines = |head: &[Line], body: &[Line]| -> Vec<Line> { head.iter().chain(body).map(|(i, v)| (*i, v * zoom)).collect() };
        let mut out = Vec::new();
        for (cols, rows) in &areas {
            let down = split(rows, tr.span, rl, h / zoom);
            for (rep_c, cr) in split(cols, tc.span, cl, w / zoom) {
                let hc: &[Line] = if rep_c { &tc.lines } else { &[] };
                for (rep_r, rr) in &down {
                    let hr: &[Line] = if *rep_r { &tr.lines } else { &[] };
                    out.push(Cut { cols: lines(hc, &cols[cr.clone()]), rows: lines(hr, &rows[rr.clone()]), head: (hc.len(), hr.len()), zoom });
                }
            }
        }
        out
    }

    /// Son sütunlardan sağa taşan yazılar da görünsün diye gereken sütun sayısı.
    fn spill_col(&self, rows: u32, cols: u32) -> u32 {
        let Ok(fonts) = Fonts::new() else { return cols };
        let s = &self.book.sheets[self.sh];
        // Her satırın en sağdaki dolu hücresi (çok uzun tabloda ilk 20 bin satır yeter).
        let mut last: Vec<((u32, u32), &Cell)> = Vec::new();
        for (k, cell) in s.cells.range((0, 0)..(rows.min(20_000), 0)).filter(|(_, c)| c.v != Val::Empty) {
            match last.last_mut() {
                Some(l) if l.0 .0 == k.0 => *l = (*k, cell),
                _ => last.push((*k, cell)),
            }
        }
        let mut best = cols;
        for ((r, c), cell) in last {
            let look = self.book.look(cell.s);
            if !matches!(cell.v, Val::Str(_)) || look.wrap || look.align > 1 {
                continue;
            }
            let need = fonts.width(&self.book.display(self.sh, r, c), self.font(), look.bold) + 6.0;
            let (mut w, mut k) = (self.col_px(c), c + 1);
            while w < need && k < cols + 12 {
                w += self.col_px(k);
                k += 1;
            }
            best = best.max(k);
        }
        best.min(MAX_C + 1)
    }
}
