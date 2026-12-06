//! Bu modül "slaydı, küçük resim şeridini ve seçim çerçevesini çizelim" sorununu
//! çözüyor.

use super::*;

pub(super) const THUMB_W: f32 = 140.0;
pub(super) const THUMB_GAP: f32 = 14.0;

/// Ekran dışı bir bitmap'e çizer (`w`×`h` mantıksal piksel, `scale` DPI çarpanı).
pub(in crate::slides) fn offscreen(rt: &ID2D1RenderTarget, w: f32, h: f32, scale: f32, f: impl FnOnce(&ID2D1RenderTarget)) -> Option<ID2D1Bitmap> {
    unsafe {
        let size = D2D_SIZE_F { width: w.max(1.0), height: h.max(1.0) };
        let px = D2D_SIZE_U { width: (w * scale).ceil().max(1.0) as u32, height: (h * scale).ceil().max(1.0) as u32 };
        let brt = rt.CreateCompatibleRenderTarget(Some(&size), Some(&px), None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
        let base: ID2D1RenderTarget = brt.cast().ok()?;
        base.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        base.BeginDraw();
        base.Clear(None);
        f(&base);
        base.EndDraw(None, None).ok()?;
        brt.GetBitmap().ok()
    }
}

pub(in crate::slides) fn blit(rt: &ID2D1RenderTarget, bm: &ID2D1Bitmap, r: R) {
    unsafe { rt.DrawBitmap(bm, Some(&r.d2d()), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
}

impl SlideView {
    // ---- Çizim ----

    /// Yazdırılacak slaytlar (gizliler hariç).
    pub(super) fn shown(&self) -> Vec<usize> {
        (0..self.d.slides.len()).filter(|&i| !self.d.slides[i].hidden).collect()
    }

    pub(in crate::slides) fn paint_rail(&mut self, p: &mut Painter<Act>, r: R) {
        p.fill(r, 0x000000, 0.14);
        let th_h = THUMB_W * self.d.h / self.d.w.max(1.0);
        let step = th_h + THUMB_GAP;
        let n = self.d.slides.len();
        let total = n as f32 * step + THUMB_GAP;
        if self.reveal_thumb {
            let y = self.cur as f32 * step;
            if y < self.rail_scroll {
                self.rail_scroll = y;
            } else if y + step + THUMB_GAP > self.rail_scroll + r.h {
                self.rail_scroll = y + step + THUMB_GAP - r.h;
            }
            self.reveal_thumb = false;
        }
        self.rail_scroll = self.rail_scroll.clamp(0.0, (total - r.h).max(0.0));
        self.thumbs.resize_with(n, || None);
        let Some(rt) = self.rt.clone() else { return };
        unsafe { p.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        let kt = THUMB_W / self.d.w.max(1.0);
        for i in 0..n {
            let y = r.y + THUMB_GAP + i as f32 * step - self.rail_scroll;
            if y > r.bottom() {
                break;
            }
            if y + th_h < r.y {
                continue;
            }
            let tr = R::new(r.x + 30.0, y, THUMB_W, th_h);
            if self.thumbs[i].is_none() {
                let (d, imgs) = (&self.d, &mut self.imgs);
                self.thumbs[i] = offscreen(&rt, THUMB_W, th_h, self.scale, |b| render::draw_slide(b, d, i, 0.0, 0.0, kt, imgs, false, None));
            }
            let hidden = self.d.slides[i].hidden;
            if let Some(bm) = &self.thumbs[i] {
                blit(p.rt, bm, tr);
            }
            if hidden {
                carlui_ui::tone::literal(|| p.fill(tr, 0x000000, 0.45));
            }
            let on = i == self.cur;
            if on {
                p.outline(R::new(tr.x - 3.0, tr.y - 3.0, tr.w + 6.0, tr.h + 6.0), 4.0, p.accent, 1.0);
            } else if p.hover(tr) {
                p.outline(R::new(tr.x - 2.0, tr.y - 2.0, tr.w + 4.0, tr.h + 4.0), 3.0, 0xFFFFFF, 0.35);
            }
            p.text(&(i + 1).to_string(), R::new(r.x + 4.0, y, 22.0, 18.0), 11.5, on, TEXT, if hidden { 0.35 } else { 0.75 }, Align::Right);
        }
        unsafe { p.rt.PopAxisAlignedClip() };
    }

    pub(in crate::slides) fn paint_canvas(&mut self, p: &mut Painter<Act>, c: R) {
        let fit = ((c.w - 48.0) / self.d.w.max(1.0)).min((c.h - 48.0) / self.d.h.max(1.0)).max(0.05);
        self.k = fit * self.zoom;
        let (sw, sh) = (self.d.w * self.k, self.d.h * self.k);
        self.ox = (c.x + (c.w - sw) / 2.0).round();
        self.oy = (c.y + (c.h - sh) / 2.0).round();
        let Some(rt) = self.rt.clone() else { return };
        let editing = if self.edit { self.sel } else { None };
        let key = MainKey { cur: self.cur, ver: self.ver, w: (sw * 4.0) as i32, editing };
        if self.main.as_ref().is_none_or(|(k, _)| *k != key) {
            let (d, imgs, cur, k) = (&self.d, &mut self.imgs, self.cur, self.k);
            self.main = offscreen(&rt, sw, sh, self.scale, |b| render::draw_slide(b, d, cur, 0.0, 0.0, k, imgs, true, editing)).map(|bm| (key, bm));
        }
        let sr = R::new(self.ox, self.oy, sw, sh);
        carlui_ui::tone::literal(|| p.fill(R::new(sr.x + 3.0, sr.y + 4.0, sr.w, sr.h), 0x000000, if carlui_ui::tone::light() { 0.12 } else { 0.35 }));
        if let Some((_, bm)) = &self.main {
            blit(p.rt, bm, sr);
        }
        self.paint_overlay(p, sr);
    }

    /// Seçili şeklin çerçevesi, tutamaçlar, metin seçimi ve imleç.
    pub(in crate::slides) fn paint_overlay(&mut self, p: &mut Painter<Act>, sr: R) {
        let Some(si) = self.sel else { return };
        let Some(r) = self.rect_of(si) else { return };
        let grouped = self.d.slides[self.cur].shapes[si].grouped;
        unsafe { p.rt.PushAxisAlignedClip(&R::new(sr.x - 8.0, sr.y - 8.0, sr.w + 16.0, sr.h + 16.0).d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        p.outline(r, 0.0, p.accent, if self.edit { 0.55 } else { 0.9 });
        if !grouped && !self.edit {
            for (x, y) in Self::handles(r) {
                let h = R::new(x - 4.0, y - 4.0, 8.0, 8.0);
                carlui_ui::tone::literal(|| p.fill(h, 0xFFFFFF, 1.0));
                p.outline(h, 0.0, p.accent, 1.0);
            }
        }
        if self.edit {
            if let Some(nav) = self.nav(si) {
                let (a, b) = self.ed.cur.range();
                if a != b {
                    for (i, pl) in nav.lay.paras.iter().enumerate() {
                        if i < a.p || i > b.p {
                            continue;
                        }
                        let Some(t) = &pl.laid else { continue };
                        let s = if i == a.p { a.c } else { 0 };
                        let e = if i == b.p { b.c } else { t.chars() };
                        for q in t.sel_rects(s, e) {
                            p.fill(R::new(nav.bx + pl.x + q.x, nav.by + pl.y + q.y, q.w, q.h), p.accent, 0.35);
                        }
                    }
                } else if app::caret_on() {
                    if let Some((x, y, h)) = nav.caret(self.ed.cur.at) {
                        let bg = self.slide_bg();
                        let lum = ((bg >> 16) & 0xFF) * 3 + ((bg >> 8) & 0xFF) * 6 + (bg & 0xFF);
                        carlui_ui::tone::literal(|| p.fill(R::new(x, y, (1.5 * self.k / 1.33).max(1.0), h), if lum > 1270 { 0x000000 } else { 0xFFFFFF }, 1.0));
                    }
                }
            }
        }
        unsafe { p.rt.PopAxisAlignedClip() };
    }

    pub(in crate::slides) fn slide_bg(&self) -> u32 {
        let s = &self.d.slides[self.cur];
        match self.d.bg(s) {
            crate::slides::Bg::Solid(c) => c,
            _ => self.d.theme_for(&s.layout).colors.get("bg1").copied().unwrap_or(0xFFFFFF),
        }
    }
}
