//! Bu modül "tabloda fare ve tekerlek ne yapar" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    pub(in crate::sheet) fn on_mouse(&mut self, m: Mouse, pt: (f32, f32), k: &Keys) {
        match m {
            Mouse::Down | Mouse::Double => self.press(m, pt, k),
            Mouse::Move => match self.drag {
                Drag::Cells | Drag::Fill { .. } => {
                    let g = &self.geo;
                    if pt.1 > g.grid.bottom() {
                        self.top = (self.top + 1).min(MAX_R);
                    } else if pt.1 < g.grid.y {
                        self.top = self.top.saturating_sub(1);
                    }
                    if pt.0 > g.grid.right() {
                        self.left = (self.left + 1).min(MAX_C);
                    } else if pt.0 < g.grid.x {
                        self.left = self.left.saturating_sub(1);
                    }
                    let to = self.cell_near(pt);
                    if self.drag == Drag::Cells {
                        self.end = to;
                    } else {
                        self.drag = Drag::Fill { to };
                    }
                }
                Drag::Resize { col, x0, w0 } => {
                    let px = (w0 + (pt.0 - x0) / self.zoom).max(8.0);
                    let s = &mut self.book.sheets[self.sh];
                    s.col_w.insert(col, ((px - 5.0) / 7.0 * 100.0).round() / 100.0);
                    s.cols_dirty = true;
                    self.dirty = true;
                }
                Drag::Field => {
                    if let (Some(e), Some(rt)) = (self.edit.as_mut(), self.rt.as_ref()) {
                        e.field.click(rt, self.geo.bar, 13.0, pt.0, true);
                    }
                }
                Drag::Chart { i, edges, pt0, from0, to0 } => self.chart_drag(i, edges, pt0, from0, to0, pt),
                Drag::None => {}
            },
            Mouse::Up => {
                if matches!(self.drag, Drag::Chart { .. }) {
                    self.chart_drop();
                }
                if let Drag::Fill { to } = self.drag {
                    if let Some(plan) = self.fill_plan(to) {
                        self.fill_to(plan);
                    }
                }
                self.drag = Drag::None;
            }
            Mouse::Right => {
                if self.chart_right(pt) {
                    return;
                }
                let (a, b) = self.sel();
                match self.spot(pt) {
                    grid::Spot::Cell(r, c) if r < a.0 || r > b.0 || c < a.1 || c > b.1 => {
                        if !self.commit() {
                            return;
                        }
                        self.go((r, c), false);
                    }
                    // Başlıkta sağ tık: seçim dışındaysa o satırı / sütunu seç.
                    grid::Spot::Row(r) if r < a.0 || r > b.0 || b.1 != MAX_C => {
                        if !self.commit() {
                            return;
                        }
                        self.act = (r, 0);
                        self.end = (r, MAX_C);
                    }
                    grid::Spot::Col(c) if c < a.1 || c > b.1 || b.0 != MAX_R => {
                        if !self.commit() {
                            return;
                        }
                        self.act = (0, c);
                        self.end = (MAX_R, c);
                    }
                    _ => {}
                }
                self.context_menu();
            }
        }
    }

    pub(in crate::sheet) fn on_wheel(&mut self, d: f32, k: &Keys) {
        if k.ctrl {
            self.cmd(Cmd::Zoom(if d > 0.0 { 1 } else { -1 }));
            return;
        }
        let n = (d.abs() * 3.0).round().max(1.0) as u32;
        if k.shift {
            self.left = if d > 0.0 { self.left.saturating_sub(n.div_ceil(2)) } else { (self.left + n.div_ceil(2)).min(MAX_C) };
        } else {
            self.top = if d > 0.0 { self.top.saturating_sub(n) } else { (self.top + n).min(MAX_R) };
        }
    }

    pub(in crate::sheet) fn press(&mut self, m: Mouse, pt: (f32, f32), k: &Keys) {
        self.finish_rename();
        if self.ask_press(pt, k.shift) {
            return;
        }
        if self.find_press(pt, k.shift) {
            return;
        }
        if self.chart_press(m == Mouse::Double, pt) {
            return;
        }
        // Doldurma tutamacı (formül yazarken değil).
        if self.edit.as_ref().is_none_or(|e| !e.field.text.starts_with('=')) && self.handle_rect().is_some_and(|h| h.contains(pt)) {
            if !self.commit() {
                return;
            }
            if m == Mouse::Double {
                self.fill_down_auto();
            } else {
                self.drag = Drag::Fill { to: self.end };
            }
            return;
        }
        if self.drop_rect().is_some_and(|r| r.contains(pt)) {
            self.drop_menu();
            return;
        }
        let spot = self.spot(pt);
        if let (grid::Spot::Cell(r, c), None) = (&spot, &self.edit) {
            if self.filter_button(*r, *c).is_some_and(|b| b.contains(pt)) {
                self.filter_menu(*c);
                return;
            }
        }
        // Formül yazarken başka hücreye tıklamak o hücrenin adını ekler.
        if let (Some(e), grid::Spot::Cell(r, c)) = (self.edit.as_mut(), &spot) {
            let t = &e.field.text;
            if t.starts_with('=') && (*r, *c) != e.at && t.ends_with(['=', '(', ';', ',', '+', '-', '*', '/', ':', '&', '<', '>', '^']) {
                e.field.insert(&formula::cell_name(*r, *c));
                return;
            }
        }
        match spot {
            grid::Spot::Bar => {
                if self.edit.is_none() {
                    self.start_edit(None, true);
                }
                if let (Some(e), Some(rt)) = (self.edit.as_mut(), self.rt.as_ref()) {
                    e.in_bar = true;
                    e.typed = false;
                    e.field.click(rt, self.geo.bar, 13.0, pt.0, k.shift);
                    if m == Mouse::Double {
                        e.field.select_all();
                    }
                }
                self.drag = Drag::Field;
            }
            grid::Spot::Cell(r, c) => {
                let cr = self.cell_rect(r, c).unwrap_or_default();
                if let Some(e) = self.edit.as_mut() {
                    if e.at == (r, c) && !e.in_bar {
                        if let Some(rt) = self.rt.as_ref() {
                            e.field.click(rt, cr, self.zoom * 13.0, pt.0, k.shift);
                        }
                        return;
                    }
                }
                if !self.commit() {
                    return;
                }
                self.go((r, c), k.shift);
                if m == Mouse::Double {
                    self.start_edit(None, false);
                } else {
                    self.drag = Drag::Cells;
                }
            }
            grid::Spot::Col(c) => {
                if !self.commit() {
                    return;
                }
                if k.shift {
                    self.end = (MAX_R, c);
                    self.act.0 = 0;
                } else {
                    self.act = (0, c);
                    self.end = (MAX_R, c);
                }
            }
            grid::Spot::Row(r) => {
                if !self.commit() {
                    return;
                }
                if k.shift {
                    self.end = (r, MAX_C);
                    self.act.1 = 0;
                } else {
                    self.act = (r, 0);
                    self.end = (r, MAX_C);
                }
            }
            grid::Spot::ColEdge(c) => {
                if m == Mouse::Double {
                    self.autofit(c);
                } else {
                    let w0 = self.col_px(c) / self.zoom;
                    self.drag = Drag::Resize { col: c, x0: pt.0, w0 };
                }
            }
            grid::Spot::Corner => {
                if !self.commit() {
                    return;
                }
                self.act = (0, 0);
                self.end = (MAX_R, MAX_C);
            }
            grid::Spot::Outside => {}
        }
    }

    /// Sütun kenarına çift tık: en uzun yazıya göre genişlik (yaklaşık ölçü).
    pub(in crate::sheet) fn autofit(&mut self, c: u32) {
        let s = &self.book.sheets[self.sh];
        let longest = s.cells.iter().filter(|(k, _)| k.1 == c).map(|(k, _)| self.book.display(self.sh, k.0, k.1).chars().count()).max().unwrap_or(0);
        let w = (longest as f32 * 1.1 + 1.0).clamp(4.0, 80.0);
        let s = &mut self.book.sheets[self.sh];
        s.col_w.insert(c, (w * 100.0).round() / 100.0);
        s.cols_dirty = true;
        self.dirty = true;
    }
}
