//! Görünüm kurarken kullanılan parçalar: fırçalar, yuvarlak kutular, yazılar,
//! kapak resmi, ekolayzer ve ilerleme çubuğu.

use super::*;

impl Island {
    pub(super) fn rrect(&self, w: f32, h: f32, r: f32, brush: &CompositionBrush) -> Result<(ShapeVisual, CompositionRoundedRectangleGeometry)> {
        let g = self.comp.CreateRoundedRectangleGeometry()?;
        g.SetSize(v2(w, h))?;
        g.SetCornerRadius(v2(r, r))?;
        let shape = self.comp.CreateSpriteShapeWithGeometry(&g)?;
        shape.SetFillBrush(brush)?;
        let v = self.comp.CreateShapeVisual()?;
        v.SetSize(v2(w, h))?;
        v.Shapes()?.Append(&shape)?;
        Ok((v, g))
    }

    pub(super) fn solid(&self, c: Rgba) -> Result<CompositionBrush> {
        self.comp.CreateColorBrushWithColor(color(c))?.cast()
    }

    /// Gölge: temadan bağımsız hep koyu.
    pub(super) fn shade(&self, a: u8) -> Result<CompositionBrush> {
        self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(Rgba(0, 0, 0, a)))?.cast()
    }

    pub(super) fn accent_brush(&self) -> Result<CompositionBrush> {
        let b = self.comp.CreateLinearGradientBrush()?;
        b.SetStartPoint(v2(0.0, 0.0))?;
        b.SetEndPoint(v2(1.0, 0.0))?;
        let stops = b.ColorStops()?;
        let (c0, c1) = self.accent_colors();
        stops.Append(&self.comp.CreateColorGradientStopWithOffsetAndColor(0.0, carlui_ui::glass::exact(c0))?)?;
        stops.Append(&self.comp.CreateColorGradientStopWithOffsetAndColor(1.0, carlui_ui::glass::exact(c1))?)?;
        b.cast()
    }

    /// Vurgu renginin iki ucu: kapak rengi varsa ondan, yoksa temadan.
    pub(super) fn accent_colors(&self) -> (Rgba, Rgba) {
        match self.mood {
            // Kapak rengi: aynı tonun parlak ve biraz kaymış iki hali.
            Some((_, Some((h, s)))) => {
                let s = s.clamp(0.5, 0.85);
                let a = hsv_to_rgb(h, s, 0.95);
                let b = hsv_to_rgb((h + 25.0).rem_euclid(360.0), s, 0.85);
                let (a, b) = (Rgba(a.0, a.1, a.2, 255), Rgba(b.0, b.1, b.2, 255));
                if carlui_ui::tone::light() {
                    (carlui_core::theme::light_rgba(a), carlui_core::theme::light_rgba(b))
                } else {
                    (a, b)
                }
            }
            _ => self.theme.accent,
        }
    }


    pub(super) fn sprite(&self, surface: &CompositionDrawingSurface, w: f32, h: f32, x: f32, y: f32) -> Result<SpriteVisual> {
        let v = self.comp.CreateSpriteVisual()?;
        v.SetSize(v2(w, h))?;
        let b = self.comp.CreateSurfaceBrushWithSurface(surface)?;
        b.SetStretch(CompositionStretch::Fill)?;
        v.SetBrush(&b)?;
        v.SetOffset(v3(x.round(), y.round()))?;
        Ok(v)
    }

    /// Metni çizip (görsel, genişlik, yükseklik) döndürür; konum sonradan verilir.
    pub(super) fn label(&self, gfx: &Gfx, s: &str, size: f32, bold: bool, max_w: f32, alpha: f32) -> Result<(SpriteVisual, f32, f32)> {
        let t = self.text.render(gfx, s, size * self.s, bold, max_w, alpha)?;
        let v = self.sprite(&t.surface, t.width, t.height, 0.0, 0.0)?;
        Ok((v, t.width, t.height))
    }

    /// `label` ile çizilen metnin büyük harf yüksekliğini (satır boşluğunu değil)
    /// `h` yüksekliğin ortasına getiren üst konumu.
    pub(super) fn mid_top(&self, s: &str, size: f32, bold: bool, max_w: f32, th: f32, h: f32) -> f32 {
        let mid = self.text.ink(s, size * self.s, bold, max_w).map_or(th / 2.0, |i| i.baseline - i.cap / 2.0);
        h / 2.0 - mid
    }

    /// İki metni aynı taban çizgisine oturtmak için `b`'nin `a`'ya göre dikey kayması.
    pub(super) fn baseline_shift(&self, a: (&str, f32, bool), b: (&str, f32, bool)) -> f32 {
        let base = |(s, size, bold): (&str, f32, bool)| self.text.ink(s, size * self.s, bold, 100_000.0).map(|i| i.baseline);
        match (base(a), base(b)) {
            (Some(x), Some(y)) => x - y,
            _ => 0.0,
        }
    }

    pub(super) fn place(v: &impl Interface, x: f32, y: f32) -> Result<()> {
        let v: Visual = v.cast()?;
        v.SetOffset(v3(x.round(), y.round()))
    }

    /// `fit`: görseli kırpmadan sığdır (bildirim önizlemesi); kapalıyken kare kırpılır (albüm kapağı).
    pub(super) fn art(&mut self, gfx: &Gfx, bytes: &std::sync::Arc<Vec<u8>>, px: f32, radius: f32, fit: bool) -> Result<Option<SpriteVisual>> {
        let key = (std::sync::Arc::as_ptr(bytes) as usize, px as u32, fit);
        if !self.art_cache.contains_key(&key) {
            if self.art_cache.len() > 8 {
                self.art_cache.clear();
            }
            match image_surface(gfx, bytes, px, fit) {
                Some(s) => {
                    self.art_cache.insert(key, s);
                }
                None => return Ok(None),
            }
        }
        let surf = self.art_cache[&key].clone();
        let v = self.sprite(&surf, px, px, 0.0, 0.0)?;
        let g = self.comp.CreateRoundedRectangleGeometry()?;
        g.SetSize(v2(px, px))?;
        g.SetCornerRadius(v2(radius, radius))?;
        v.SetClip(&self.comp.CreateGeometricClipWithGeometry(&g)?)?;
        Ok(Some(v))
    }

    /// Kapak yoksa vurgu renginde müzik notası.
    pub(super) fn art_or_glyph(&mut self, gfx: &Gfx, snap: &Snap, px: f32, radius: f32) -> Result<Visual> {
        if let Some(bytes) = &snap.art {
            if let Some(v) = self.art(gfx, bytes, px, radius, false)? {
                return v.cast();
            }
        }
        let c = self.comp.CreateContainerVisual()?;
        let (bg, _) = self.rrect(px, px, radius, &self.accent_brush()?)?;
        c.Children()?.InsertAtTop(&bg)?;
        let g = carlui_ui::tone::literal(|| self.text.glyph(gfx, '\u{EC4F}', (px * 0.5).round(), 0.95))?;
        c.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, (px - g.width) / 2.0, (px - g.height) / 2.0)?)?;
        c.cast()
    }

    /// Çalarken sese göre (bas, orta, tiz) zıplayan üç küçük çubuk (bkz. `beat.rs`).
    pub(super) fn equalizer(&self, kids: &VisualCollection, x: f32, y: f32, playing: bool) -> Result<()> {
        let s = self.s;
        let (bw, gap, mh) = ((3.0 * s).round(), (2.5 * s).round(), (13.0 * s).round());
        let brush = self.accent_brush()?;
        for i in 0..3 {
            let (bar, _) = self.rrect(bw, mh, bw / 2.0, &brush)?;
            bar.SetOffset(v3(x + i as f32 * (bw + gap), y))?;
            bar.SetCenterPoint(Vector3 { X: bw / 2.0, Y: mh, Z: 0.0 })?;
            if playing {
                let e = format!("Vector3(1, {}, 1)", beat::bar_expr(i, 0.25));
                let a = self.comp.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                a.SetReferenceParameter(h!("c"), &self.eq_fx)?;
                bar.StartAnimation(h!("Scale"), &a)?;
            } else {
                bar.SetScale(Vector3 { X: 1.0, Y: 0.3, Z: 1.0 })?;
            }
            kids.InsertAtTop(&bar)?;
        }
        Ok(())
    }

    pub(super) fn bar(&self, kids: &VisualCollection, x0: f32, y: f32, w: f32, value: f32, knob: bool) -> Result<Bar> {
        let s = self.s;
        let th = (4.0 * s).round();
        let (track, _) = self.rrect(w, th, th / 2.0, &self.solid(Rgba(255, 255, 255, 0x26))?)?;
        track.SetOffset(v3(x0, y))?;
        kids.InsertAtTop(&track)?;
        let (fill, geom) = self.rrect(w, th, th / 2.0, &self.accent_brush()?)?;
        fill.SetOffset(v3(x0, y))?;
        kids.InsertAtTop(&fill)?;
        let knob = if knob {
            let r = (7.0 * s).round();
            let (k, _) = self.rrect(r * 2.0, r * 2.0, r, &self.solid(Rgba(255, 255, 255, 0xF2))?)?;
            kids.InsertAtTop(&k)?;
            Some((k, r, y + th / 2.0))
        } else {
            None
        };
        let b = Bar { x0, w, th, geom, knob };
        Self::set_bar(&b, value);
        Ok(b)
    }

    pub(super) fn set_bar(b: &Bar, v: f32) {
        let fw = (b.w * v.clamp(0.0, 1.0)).max(0.01);
        let _ = b.geom.StopAnimation(h!("Size"));
        let _ = b.geom.SetSize(v2(fw, b.th));
        if let Some((k, r, cy)) = &b.knob {
            let _ = k.SetOffset(v3(b.x0 + fw - r, cy - r));
        }
    }
}
