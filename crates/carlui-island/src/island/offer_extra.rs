//! İndirme kartının ek parçaları: başlıktaki ayar düğmesi (bağlantı sayısı)
//! ve kartı haptaki simgeye indiren küçültme düğmesi.

use super::*;

impl Island {
    /// Sağ üstte küçük cam düğme: dişli + bağlantı sayısı ("⚙ 16").
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gear(&mut self, gfx: &Gfx, kids: &VisualCollection, conns: u32, x: f32, y: f32, w: f32, h: f32, quiet: bool) -> Result<()> {
        let s = self.s;
        let b = self.comp.CreateContainerVisual()?;
        let (bg, _) = self.rrect(w, h, h / 2.0, &self.solid(Rgba(255, 255, 255, 0x1C))?)?;
        b.Children()?.InsertAtTop(&bg)?;
        let g = self.text.glyph(gfx, '\u{E713}', (12.0 * s).round(), 0.8)?;
        let gx = 7.0 * s;
        b.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, gx, (h - g.height) / 2.0)?)?;
        let (t, _, th) = self.label(gfx, &conns.to_string(), 11.5, true, w - gx - g.width - 4.0 * s, 0.85)?;
        Self::place(&t, gx + g.width + 4.0 * s, (h - th) / 2.0)?;
        b.Children()?.InsertAtTop(&t)?;
        b.SetSize(v2(w, h))?;
        Self::place(&b, x, y)?;
        kids.InsertAtTop(&b)?;
        if !quiet {
            b.SetOpacity(0.0)?;
            self.motion.fade(&b, h!("Opacity"), 1.0, 220, 60)?;
        }
        self.hits.push((Hit::OfferGear, RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }));
        Ok(())
    }

    /// Ayar düğmesinin solunda yuvarlak cam düğme: kartı küçültür.
    pub(super) fn fold_btn(&mut self, gfx: &Gfx, kids: &VisualCollection, x: f32, y: f32, d: f32, quiet: bool) -> Result<()> {
        let b = self.comp.CreateContainerVisual()?;
        let (bg, _) = self.rrect(d, d, d / 2.0, &self.solid(Rgba(255, 255, 255, 0x1C))?)?;
        b.Children()?.InsertAtTop(&bg)?;
        let g = self.text.glyph(gfx, '\u{E921}', (11.0 * self.s).round(), 0.8)?;
        b.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, (d - g.width) / 2.0, (d - g.height) / 2.0)?)?;
        b.SetSize(v2(d, d))?;
        Self::place(&b, x, y)?;
        kids.InsertAtTop(&b)?;
        if !quiet {
            b.SetOpacity(0.0)?;
            self.motion.fade(&b, h!("Opacity"), 1.0, 220, 60)?;
        }
        self.hits.push((Hit::OfferFold, RECT { left: x as i32, top: y as i32, right: (x + d) as i32, bottom: (y + d) as i32 }));
        Ok(())
    }
}
