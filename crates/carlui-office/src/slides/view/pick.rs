//! Bu modül "tıklanan şekli, tutamacı ve küçük resmi bulalım; şekli kaydıralım" sorununu
//! çözüyor.

use super::*;

impl SlideView {
    /// Şeklin ekrandaki dikdörtgeni.
    pub(in crate::slides) fn rect_of(&self, si: usize) -> Option<R> {
        let s = self.d.slides.get(self.cur)?.shapes.get(si)?;
        let lay = match (s.grow, self.rt.as_ref()) {
            (true, Some(rt)) => Some(render::lay_shape(rt, &self.d.theme_for(&self.d.slides[self.cur].layout), s, self.k, false)),
            _ => None,
        };
        Some(render::shape_rect(s, self.ox, self.oy, self.k, lay.as_ref()))
    }

    /// Noktanın altındaki en üstteki şekil.
    pub(in crate::slides) fn shape_at(&self, pt: (f32, f32)) -> Option<usize> {
        let n = self.d.slides.get(self.cur)?.shapes.len();
        (0..n).rev().find(|&i| self.rect_of(i).is_some_and(|r| R::new(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0).contains(pt)))
    }

    pub(in crate::slides) fn handles(r: R) -> [(f32, f32); 8] {
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        [(r.x, r.y), (cx, r.y), (r.right(), r.y), (r.right(), cy), (r.right(), r.bottom()), (cx, r.bottom()), (r.x, r.bottom()), (r.x, cy)]
    }

    pub(in crate::slides) fn handle_at(&self, pt: (f32, f32)) -> Option<u8> {
        let si = self.sel?;
        if self.d.slides[self.cur].shapes.get(si)?.grouped {
            return None;
        }
        let r = self.rect_of(si)?;
        Self::handles(r).iter().position(|(x, y)| (pt.0 - x).abs() <= 6.0 && (pt.1 - y).abs() <= 6.0).map(|i| i as u8)
    }

    /// Nokta şeklin kenar şeridinde mi (metin kutusunu oradan taşırız).
    pub(in crate::slides) fn on_border(r: R, pt: (f32, f32)) -> bool {
        let inner = R::new(r.x + 6.0, r.y + 6.0, (r.w - 12.0).max(0.0), (r.h - 12.0).max(0.0));
        R::new(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0).contains(pt) && !inner.contains(pt)
    }

    pub(in crate::slides) fn start_edit(&mut self, si: usize, all: bool) {
        let Some(s) = self.d.slides.get_mut(self.cur).and_then(|s| s.shapes.get_mut(si)) else { return };
        if !s.has_text() {
            return;
        }
        if s.paras.is_empty() {
            s.paras.push(rich::Para::default());
        }
        let last = s.paras.len() - 1;
        let end = Pos { p: last, c: s.paras[last].len() };
        self.sel = Some(si);
        self.edit = true;
        self.last = Last::Other;
        self.ed = Editor::default();
        if all {
            self.ed.cur.set(Pos { p: 0, c: 0 }, false);
            self.ed.cur.set(end, true);
        } else {
            self.ed.cur.set(end, false);
        }
    }

    pub(in crate::slides) fn nudge(&mut self, dx: f32, dy: f32) {
        let Some(si) = self.sel else { return };
        if self.d.slides[self.cur].shapes.get(si).is_none_or(|s| s.grouped) {
            return;
        }
        self.push(self.snapshot());
        let s = &mut self.d.slides[self.cur].shapes[si];
        s.x += dx;
        s.y += dy;
        s.moved = true;
        self.touched();
    }

    pub(in crate::slides) fn mouse_rail(&mut self, m: Mouse, pt: (f32, f32)) {
        let th_h = THUMB_W * self.d.h / self.d.w.max(1.0);
        let y = pt.1 - self.area.y - THUMB_GAP + self.rail_scroll;
        let i = (y / (th_h + THUMB_GAP)).floor();
        if i >= 0.0 && (i as usize) < self.d.slides.len() {
            self.go(i as usize);
        }
        if m == Mouse::Right {
            self.slide_menu();
        }
    }
}
