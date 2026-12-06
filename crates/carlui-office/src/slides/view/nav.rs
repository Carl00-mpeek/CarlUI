//! Bu modül "şekil içindeki yazıda imleci gezdirelim" sorununu
//! çözüyor.

use super::*;

/// Düzenlenen şeklin metin düzeni (ekran koordinatlarında).
pub(in crate::slides) struct ShapeNav {
    pub lay: ShapeLay,
    pub bx: f32,
    pub by: f32,
}

impl Nav for ShapeNav {
    fn caret(&self, at: Pos) -> Option<(f32, f32, f32)> {
        let pl = self.lay.paras.get(at.p)?;
        let (cx, cy, h) = pl.laid.as_ref().map(|t| t.caret(at.c)).unwrap_or((0.0, 0.0, pl.h));
        Some((self.bx + pl.x + cx, self.by + pl.y + cy, h))
    }

    fn hit(&self, x: f32, y: f32) -> Option<Pos> {
        if self.lay.paras.is_empty() {
            return None;
        }
        let i = self.lay.paras.iter().rposition(|p| p.y <= y - self.by).unwrap_or(0);
        let pl = &self.lay.paras[i];
        let c = pl.laid.as_ref().map(|t| t.hit(x - self.bx - pl.x, y - self.by - pl.y)).unwrap_or(0);
        Some(Pos { p: i, c })
    }

    fn line_bounds(&self, at: Pos) -> (usize, usize) {
        match self.lay.paras.get(at.p).and_then(|p| p.laid.as_ref()) {
            Some(t) => t.line_bounds(at.c),
            None => (0, at.c),
        }
    }

    fn page(&self) -> f32 {
        200.0
    }
}

impl SlideView {
    pub(in crate::slides) fn nav(&self, si: usize) -> Option<ShapeNav> {
        let rt = self.rt.as_ref()?;
        let slide = self.d.slides.get(self.cur)?;
        let s = slide.shapes.get(si)?;
        if !s.has_text() {
            return None;
        }
        let th = self.d.theme_for(&slide.layout);
        let lay = render::lay_shape(rt, &th, s, self.k, false);
        let r = render::shape_rect(s, self.ox, self.oy, self.k, Some(&lay));
        let (tx, ty) = render::text_origin(s, &lay, self.k);
        Some(ShapeNav { lay, bx: r.x + tx, by: r.y + ty })
    }
}
