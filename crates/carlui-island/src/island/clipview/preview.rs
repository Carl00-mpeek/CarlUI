//! Önizlemenin kaydırma, yakınlaştırma ve sürüklemesi.

use super::*;

impl Island {
    /// Kaydırma/yakınlaştırma durumunu görsellere uygular.
    pub(super) fn pv_apply(&mut self, animate: bool) {
        let s = self.s;
        let p = &mut self.clip_pv;
        let Some(inner) = p.inner.clone() else { return };
        let (sw, sh) = (p.cw * p.zoom, p.ch * p.zoom);
        p.x = p.x.clamp(0.0, (sw - p.vw).max(0.0));
        p.y = p.y.clamp(0.0, (sh - p.vh).max(0.0));
        let tx = if sw < p.vw { if p.image { ((p.vw - sw) / 2.0).round() } else { 0.0 } } else { -p.x };
        let ty = if sh < p.vh { if p.image { ((p.vh - sh) / 2.0).round() } else { 0.0 } } else { -p.y };
        let _ = inner.SetScale(Vector3 { X: p.zoom, Y: p.zoom, Z: 1.0 });
        let _ = inner.StopAnimation(h!("Offset.X"));
        let _ = inner.StopAnimation(h!("Offset.Y"));
        if animate {
            let _ = self.motion.animate(&inner, h!("Offset.X"), tx, 1.0, 30, 0);
            let _ = self.motion.animate(&inner, h!("Offset.Y"), ty, 1.0, 30, 0);
        } else {
            let _ = inner.SetOffset(v3(tx, ty));
        }
        // Kaydırma göstergeleri (yalnızca taşan yönde).
        let th = 4.0 * s;
        if let Some((vb, g)) = &p.vbar {
            if sh > p.vh + 0.5 {
                let len = (p.vh * p.vh / sh).max(20.0 * s);
                let pos = (p.vh - len) * p.y / (sh - p.vh);
                let _ = vb.SetSize(v2(th, len));
                let _ = g.SetSize(v2(th, len));
                let _ = vb.SetOffset(v3(p.ox + p.vw - th - 2.0 * s, p.oy + pos));
                let _ = vb.SetOpacity(1.0);
            } else {
                let _ = vb.SetOpacity(0.0);
            }
        }
        if let Some((hb, g)) = &p.hbar {
            if sw > p.vw + 0.5 {
                let len = (p.vw * p.vw / sw).max(20.0 * s);
                let pos = (p.vw - len) * p.x / (sw - p.vw);
                let _ = hb.SetSize(v2(len, th));
                let _ = g.SetSize(v2(len, th));
                let _ = hb.SetOffset(v3(p.ox + pos, p.oy + p.vh - th - 2.0 * s));
                let _ = hb.SetOpacity(1.0);
            } else {
                let _ = hb.SetOpacity(0.0);
            }
        }
    }

    /// Pencere koordinatı önizleme penceresinin içindeyse oradaki yerel nokta.
    pub fn preview_point(&self, x: i32, y: i32) -> Option<(f32, f32)> {
        let p = &self.clip_pv;
        p.inner.as_ref()?;
        let lx = x as f32 - self.ox() - p.origin.0 - p.ox;
        let ly = y as f32 - self.top - p.origin.1 - p.oy;
        (lx >= 0.0 && ly >= 0.0 && lx < p.vw && ly < p.vh).then_some((lx, ly))
    }

    /// Önizlemeyi kaydırır (piksel). Bir şey değiştiyse true.
    pub fn preview_scroll(&mut self, dx: f32, dy: f32) -> bool {
        if self.clip_pv.inner.is_none() {
            return false;
        }
        let (x, y) = (self.clip_pv.x, self.clip_pv.y);
        self.clip_pv.x += dx;
        self.clip_pv.y += dy;
        self.pv_apply(true);
        (x, y) != (self.clip_pv.x, self.clip_pv.y)
    }

    /// Yakınlaştır/uzaklaştır; `at`: sabit kalacak nokta (önizleme içinde), yoksa orta.
    pub fn preview_zoom(&mut self, factor: f32, at: Option<(f32, f32)>) {
        let p = &mut self.clip_pv;
        if p.inner.is_none() || !p.image {
            return;
        }
        let (ax, ay) = at.unwrap_or((p.vw / 2.0, p.vh / 2.0));
        let old = p.zoom;
        let new = if factor == 0.0 { p.fit } else { (old * factor).clamp(p.fit.min(1.0) * 0.5, 8.0) };
        // Görünen noktanın içerikteki karşılığı sabit kalsın.
        let (sw, sh) = (p.cw * old, p.ch * old);
        let cx = if sw < p.vw { (ax - (p.vw - sw) / 2.0) / old } else { (p.x + ax) / old };
        let cy = if sh < p.vh { (ay - (p.vh - sh) / 2.0) / old } else { (p.y + ay) / old };
        p.zoom = new;
        p.x = cx * new - ax;
        p.y = cy * new - ay;
        self.pv_apply(false);
    }

    pub fn preview_drag_start(&mut self, x: i32, y: i32) {
        self.clip_pv.drag = Some((x, y, self.clip_pv.x, self.clip_pv.y));
    }

    pub fn preview_drag(&mut self, x: i32, y: i32) {
        let Some((x0, y0, px, py)) = self.clip_pv.drag else { return };
        self.clip_pv.x = px - (x - x0) as f32;
        self.clip_pv.y = py - (y - y0) as f32;
        self.pv_apply(false);
    }

    /// Sürükleme bitti; fare neredeyse kımıldamadıysa (tıklamaysa) true.
    pub fn preview_drag_end(&mut self, x: i32, y: i32) -> bool {
        let Some((x0, y0, ..)) = self.clip_pv.drag.take() else { return true };
        let lim = (4.0 * self.s) as i32;
        (x - x0).abs() <= lim && (y - y0).abs() <= lim
    }

    pub fn preview_debug(&self) -> serde_json::Value {
        let p = &self.clip_pv;
        serde_json::json!({
            "has": p.inner.is_some(), "image": p.image, "zoom": p.zoom, "fit": p.fit,
            "x": p.x, "y": p.y, "content": [p.cw, p.ch], "viewport": [p.vw, p.vh],
            "pane_image": p.pane_image,
            "card": p.card.as_ref().map(|c| serde_json::json!({ "to": [c.to.0, c.to.1, c.to.2, c.to.3] })),
        })
    }

    pub fn preview_is_image(&self) -> bool {
        self.clip_pv.pane_image
    }

    /// Önizlemedeki resmin yüzeyi ve ekrandaki yeri (pencere istemci koordinatı).
    pub fn preview_picture(&self) -> Option<(CompositionDrawingSurface, f32, f32, RECT)> {
        let p = &self.clip_pv;
        if !p.pane_image {
            return None;
        }
        let (surf, w, h) = p.surfaces.iter().find(|x| x.0 == p.pane_key).map(|x| (x.1.clone(), x.2, x.3))?;
        let ox = self.ox().round();
        let (px, py, pw, ph) = p.pane;
        let (vx, vy, vw, vh) = (px + 6.0 * self.s, py + (PV_HEAD * self.s).round(), pw - 12.0 * self.s, ph - (PV_HEAD * self.s).round() - 6.0 * self.s);
        let fit = (vw / w).min(vh / h).min(1.0);
        let (iw, ih) = (w * fit, h * fit);
        let (ix, iy) = (ox + vx + (vw - iw) / 2.0, self.top + vy + (vh - ih) / 2.0);
        Some((surf, w, h, RECT { left: ix as i32, top: iy as i32, right: (ix + iw) as i32, bottom: (iy + ih) as i32 }))
    }
}
