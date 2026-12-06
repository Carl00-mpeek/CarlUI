//! Bu modül "doldurma tutamacı ve Ctrl+D / Ctrl+R ile doldurma" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    // ---- Doldurma ----

    /// Doldurma tutamacının (seçimin sağ alt köşesindeki kare) yeri.
    pub(in crate::sheet) fn handle_rect(&self) -> Option<R> {
        let (a, b) = self.sel();
        let s = self.range_rect(&self.geo, a, b)?;
        Some(R::new(s.right() - 5.0, s.bottom() - 5.0, 10.0, 10.0))
    }

    /// Aralığın ekrandaki çerçevesi (görünmeyen başı kenardan biraz taşar).
    pub(in crate::sheet) fn range_rect(&self, g: &Geo, a: (u32, u32), b: (u32, u32)) -> Option<R> {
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
    pub(in crate::sheet) fn fill_plan(&self, to: (u32, u32)) -> Option<(bool, i64)> {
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
    pub(in crate::sheet) fn fill_area(&self, (vertical, n): (bool, i64)) -> ((u32, u32), (u32, u32)) {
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

    pub(in crate::sheet) fn fill_to(&mut self, plan: (bool, i64)) {
        let (a, b) = self.sel_used();
        let area = self.fill_area(plan);
        let u = self.book.fill(self.sh, a, b, plan.0, plan.1);
        self.push(u);
        self.act = area.0;
        self.end = area.1;
    }

    /// Tutamaca çift tık: yandaki sütunun dolu olduğu yere kadar aşağı doldur.
    pub(in crate::sheet) fn fill_down_auto(&mut self) {
        let (a, b) = self.sel_used();
        let run = |c: u32| (b.0 + 1..=MAX_R).take_while(|r| self.filled(*r, c)).count() as i64;
        let n = if a.1 > 0 { run(a.1 - 1) } else { 0 };
        let n = if n == 0 { run(b.1 + 1) } else { n };
        if n > 0 {
            self.fill_to((true, n));
        }
    }

    /// Ctrl+D / Ctrl+R: seçimin ilk satırını (sütununu) seçime yay.
    pub(in crate::sheet) fn fill_sel(&mut self, down: bool) {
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
}
