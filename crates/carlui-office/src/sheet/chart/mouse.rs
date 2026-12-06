//! Bu modül "grafiği fareyle seçelim, taşıyalım, boyutlandıralım; klavyeyle
//! kaydıralım, silelim" sorununu çözüyor.

use super::*;

// ---------------------------------------------------------------- görünüm

/// Tutamak boyu (piksel).
const HANDLE: f32 = 7.0;
impl SheetView {
    /// Sütunun ekrandaki sol kenarı (görünmüyorsa da hesaplanır).
    fn col_x(&self, c: u32) -> f32 {
        let (_, fc) = self.frozen();
        let mut x = self.geo.grid.x;
        if c < fc {
            return x + (0..c).map(|k| self.col_px(k)).sum::<f32>();
        }
        x += (0..fc).map(|k| self.col_px(k)).sum::<f32>();
        if c >= self.left {
            for k in self.left..c {
                x += self.col_px(k);
                if x > self.geo.grid.right() + 4000.0 {
                    break;
                }
            }
        } else {
            for k in c..self.left {
                x -= self.col_px(k);
                if x < self.geo.grid.x - 4000.0 {
                    break;
                }
            }
        }
        x
    }

    fn row_y(&self, r: u32) -> f32 {
        let (fr, _) = self.frozen();
        let mut y = self.geo.grid.y;
        if r < fr {
            return y + (0..r).map(|k| self.row_px(k)).sum::<f32>();
        }
        y += (0..fr).map(|k| self.row_px(k)).sum::<f32>();
        if r >= self.top {
            for k in self.top..r {
                y += self.row_px(k);
                if y > self.geo.grid.bottom() + 4000.0 {
                    break;
                }
            }
        } else {
            for k in r..self.top {
                y -= self.row_px(k);
                if y < self.geo.grid.y - 4000.0 {
                    break;
                }
            }
        }
        y
    }

    pub(in crate::sheet) fn chart_rect(&self, ch: &Chart) -> R {
        let z = self.zoom;
        let x0 = self.col_x(ch.from.c) + (ch.from.dx as f64 / EMU) as f32 * z;
        let y0 = self.row_y(ch.from.r) + (ch.from.dy as f64 / EMU) as f32 * z;
        let x1 = self.col_x(ch.to.c) + (ch.to.dx as f64 / EMU) as f32 * z;
        let y1 = self.row_y(ch.to.r) + (ch.to.dy as f64 / EMU) as f32 * z;
        R::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }

    fn picked(&self) -> Option<usize> {
        self.chart.filter(|(s, i)| *s == self.sh && *i < self.book.sheets[self.sh].charts.len()).map(|(_, i)| i)
    }

    pub(in crate::sheet) fn paint_charts(&self, p: &mut Painter<Act>) {
        let g = &self.geo.grid;
        let picked = self.picked();
        for (i, ch) in self.book.sheets[self.sh].charts.iter().enumerate() {
            let r = self.chart_rect(ch);
            if r.right() < g.x || r.x > g.right() || r.bottom() < g.y || r.y > g.bottom() {
                continue;
            }
            paint(p, r, &self.book, self.sh, ch, self.zoom);
            if picked == Some(i) {
                p.outline(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 3.0, crate::sheet::grid::GREEN, 1.0);
                for (x, y) in corners(r) {
                    let h = R::new(x - HANDLE / 2.0, y - HANDLE / 2.0, HANDLE, HANDLE);
                    p.fill(h, 0xFFFFFF, 1.0);
                    p.outline(h, 0.0, crate::sheet::grid::GREEN, 1.0);
                }
            }
        }
    }

    /// Noktadaki grafik ve sürüklenecek kenarlar (1 sol, 2 üst, 4 sağ, 8 alt; 15 taşı).
    pub(super) fn chart_at(&self, pt: (f32, f32)) -> Option<(usize, u8)> {
        if !self.geo.grid.contains(pt) {
            return None;
        }
        let charts = &self.book.sheets[self.sh].charts;
        if let Some(i) = self.picked() {
            let r = self.chart_rect(&charts[i]);
            for (k, (x, y)) in corners(r).into_iter().enumerate() {
                if (pt.0 - x).abs() <= HANDLE && (pt.1 - y).abs() <= HANDLE {
                    return Some((i, [3, 6, 9, 12][k]));
                }
            }
        }
        (0..charts.len()).rev().find(|i| self.chart_rect(&charts[*i]).contains(pt)).map(|i| (i, 15))
    }

    /// Grafiğe tıklandıysa seçer ve sürüklemeyi başlatır.
    pub(in crate::sheet) fn chart_press(&mut self, double: bool, pt: (f32, f32)) -> bool {
        let Some((i, edges)) = self.chart_at(pt) else {
            self.chart = None;
            return false;
        };
        if !self.commit() {
            return true;
        }
        self.chart = Some((self.sh, i));
        if double {
            self.chart_edit_menu(i);
            return true;
        }
        let ch = &self.book.sheets[self.sh].charts[i];
        self.chart_undo = Some(self.book.snapshot_all(self.sh));
        self.drag = Drag::Chart { i, edges, pt0: pt, from0: ch.from, to0: ch.to };
        true
    }

    pub(in crate::sheet) fn chart_drag(&mut self, i: usize, edges: u8, pt0: (f32, f32), from0: Anchor, to0: Anchor, pt: (f32, f32)) {
        let z = self.zoom as f64;
        let (dx, dy) = ((pt.0 - pt0.0) as f64 / z, (pt.1 - pt0.1) as f64 / z);
        let s = &self.book.sheets[self.sh];
        let mut from = from0;
        let mut to = to0;
        if edges & 1 != 0 {
            from = shift_x(s, from, dx);
        }
        if edges & 2 != 0 {
            from = shift_y(s, from, dy);
        }
        if edges & 4 != 0 {
            to = shift_x(s, to, dx);
        }
        if edges & 8 != 0 {
            to = shift_y(s, to, dy);
        }
        let (w, h) = span(s, from, to);
        if w < 80.0 || h < 60.0 {
            return;
        }
        let ch = &mut self.book.sheets[self.sh].charts[i];
        if ch.from != from || ch.to != to {
            ch.from = from;
            ch.to = to;
        }
    }

    pub(in crate::sheet) fn chart_drop(&mut self) {
        let Some(u) = self.chart_undo.take() else { return };
        let moved = u.sheets.as_ref().is_some_and(|old| old.0[self.sh].charts != self.book.sheets[self.sh].charts);
        if moved {
            self.book.sheets[self.sh].charts_dirty = true;
            self.push(u);
        }
    }

    /// Grafikler üzerinde geri alınabilir değişiklik.
    pub(super) fn chart_change(&mut self, f: impl FnOnce(&mut Vec<Chart>)) {
        let u = self.book.snapshot_all(self.sh);
        let before = self.book.sheets[self.sh].charts.clone();
        let s = &mut self.book.sheets[self.sh];
        f(&mut s.charts);
        if s.charts != before {
            s.charts_dirty = true;
            self.push(u);
        }
    }

    pub(in crate::sheet) fn chart_key(&mut self, vk: u16) -> bool {
        let Some(i) = self.picked() else { return false };
        match vk {
            0x2E | 0x08 => {
                self.chart_change(|c| {
                    c.remove(i);
                });
                self.chart = None;
                true
            }
            0x1B => {
                self.chart = None;
                true
            }
            _ => {
                self.chart = None;
                false
            }
        }
    }
}

fn corners(r: R) -> [(f32, f32); 4] {
    [(r.x, r.y), (r.right(), r.y), (r.x, r.bottom()), (r.right(), r.bottom())]
}
