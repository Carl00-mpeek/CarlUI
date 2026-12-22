//! İndirme sürerken ada küçük kalır ve saati gösterir. Hap sağa doğru biraz
//! uzar; orada indirme simgesi ve çevresinde ilerleme halkası durur. Simgeye
//! basınca ada aşağı açılır, indirmeleri büyük gösterir (ad, durum, kalın
//! çubuk, Duraklat / İptal). İndirme parçaları vurgu renginden bağımsız,
//! sade bir mavidir.

use super::*;
use crate::dlman::{DlRow, Mini};

/// İndirme mavisi: yeni logoların orta tonu (make-icons, azure).
const BLUE: Rgba = Rgba(0x39, 0x8F, 0xE0, 255);
/// Haptaki simgenin çapı ve hapa eklediği genişlik.
const CHIP: f32 = 20.0;
pub(super) const CHIP_EXTRA: f32 = 26.0;
/// Açılan panel.
const PW: f32 = 400.0;
const PAD: f32 = 16.0;
const ROW_H: f32 = 64.0;

impl Island {
    pub(super) fn dl_brush(&self) -> Result<CompositionBrush> {
        self.solid(BLUE)
    }

    /// Haptaki simge: mavi zemin, ok ve çevresinde ilerleme halkası.
    /// `x` simgenin sol kenarı; `h` hap yüksekliği.
    pub(super) fn dl_chip(&mut self, gfx: &Gfx, kids: &VisualCollection, x: f32, h: f32, d: &Mini) -> Result<()> {
        let s = self.s;
        let px = (CHIP * s).round();
        let y = ((h - px) / 2.0).round();
        let (bg, _) = self.rrect(px, px, px / 2.0, &self.solid(Rgba(BLUE.0, BLUE.1, BLUE.2, 0x40))?)?;
        Self::place(&bg, x, y)?;
        kids.InsertAtTop(&bg)?;
        let glyph = if d.paused { '\u{E769}' } else { '\u{E896}' };
        let g = self.text.glyph(gfx, glyph, (10.0 * s).round(), 0.95)?;
        kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, x + (px - g.width) / 2.0, y + (px - g.height) / 2.0)?)?;
        if let Some(f) = d.frac {
            self.ring(kids, x, y, px, f, d.paused)?;
        }
        // Basma alanı simgeden biraz geniş.
        let m = 6.0 * s;
        self.hits.push((Hit::DlBadge, RECT { left: (x - m) as i32, top: 0, right: (x + px + m) as i32, bottom: h as i32 }));
        Ok(())
    }

    /// Simgenin çevresinde, saat 12'den başlayıp `frac` kadar dolan halka.
    fn ring(&self, kids: &VisualCollection, x: f32, y: f32, px: f32, frac: f32, paused: bool) -> Result<()> {
        let s = self.s;
        let t = (2.0 * s).round().max(1.5);
        let r = px / 2.0 - t / 2.0;
        let g = self.comp.CreateEllipseGeometry()?;
        g.SetCenter(v2(px / 2.0, px / 2.0))?;
        g.SetRadius(v2(r, r))?;
        g.SetTrimEnd(frac.clamp(0.02, 1.0))?;
        let shape = self.comp.CreateSpriteShapeWithGeometry(&g)?;
        let c = if paused { Rgba(255, 255, 255, 0x80) } else { BLUE };
        shape.SetStrokeBrush(&self.solid(c)?)?;
        shape.SetStrokeThickness(t)?;
        shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
        shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
        shape.SetCenterPoint(v2(px / 2.0, px / 2.0))?;
        shape.SetRotationAngleInDegrees(-90.0)?;
        let v = self.comp.CreateShapeVisual()?;
        v.SetSize(v2(px, px))?;
        v.Shapes()?.Append(&shape)?;
        Self::place(&v, x, y)?;
        kids.InsertAtTop(&v)
    }

    /// Simgeye basınca açılan panel: her indirme büyük bir satır.
    pub(super) fn build_dl(&mut self, gfx: &Gfx, kids: &VisualCollection, d: &Mini) -> Result<(f32, f32)> {
        let s = self.s;
        let (w, pad) = ((PW * s).round(), (PAD * s).round());
        let hy = (12.0 * s).round();
        let (hd, _, hh) = self.label(gfx, t!("İndirmeler", "Downloads"), 11.0, false, w - 2.0 * pad, 0.5)?;
        Self::place(&hd, pad, hy)?;
        kids.InsertAtTop(&hd)?;
        let mut y = hy + hh + 6.0 * s;
        if d.rows.is_empty() {
            // Tarayıcının ya da başka bir programın indirmesi: düğmesiz tek satır.
            let row = DlRow { id: 0, name: d.text.clone(), got: 0, total: 0, speed: 0.0, paused: false };
            y += self.dl_big_row(gfx, kids, w, y, &row, d.frac, false)?;
        }
        for r in &d.rows {
            y += self.dl_big_row(gfx, kids, w, y, r, (r.total > 0).then(|| r.frac()), true)?;
        }
        Ok((w, (y + 6.0 * s).round()))
    }

    /// Büyük satır: tür rozeti, ad, durum, kalın çubuk; `buttons` ise sağda
    /// Duraklat/Sürdür ve İptal. Yüksekliğini döndürür.
    #[allow(clippy::too_many_arguments)]
    fn dl_big_row(&mut self, gfx: &Gfx, kids: &VisualCollection, w: f32, y: f32, r: &DlRow, frac: Option<f32>, buttons: bool) -> Result<f32> {
        let s = self.s;
        let pad = (PAD * s).round();
        let rh = (ROW_H * s).round();
        let ipx = (40.0 * s).round();
        let bs = (30.0 * s).round();
        let iy = (y + (rh - ipx) / 2.0 - 4.0 * s).round();
        let (badge, _) = self.rrect(ipx, ipx, 10.0 * s, &self.dl_brush()?)?;
        Self::place(&badge, pad, iy)?;
        kids.InsertAtTop(&badge)?;
        let g = carlui_ui::tone::literal(|| self.text.glyph(gfx, super::offer::glyph_for(&r.name), (ipx * 0.45).round(), 0.96))?;
        kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad + (ipx - g.width) / 2.0, iy + (ipx - g.height) / 2.0)?)?;

        let tx = pad + ipx + 12.0 * s;
        let right = if buttons { 2.0 * bs + 8.0 * s + 12.0 * s } else { 0.0 };
        let tmax = w - tx - pad - right;
        let (n, _, nh) = self.label_wrap(gfx, &r.name, 14.0, true, tmax, 80.0 * s, 0.97)?;
        Self::place(&n, tx, iy - 1.0 * s)?;
        kids.InsertAtTop(&n)?;
        let mut by = iy + nh + 2.0 * s;
        if r.id != 0 {
            let (st, _, sh) = self.label_wrap(gfx, &r.status(), 12.0, false, tmax, 40.0 * s, 0.66)?;
            Self::place(&st, tx, by)?;
            kids.InsertAtTop(&st)?;
            by += sh;
        }
        // Kalın çubuk (toplam bilinmiyorsa boş iz).
        let bh = (6.0 * s).round();
        let by = (by + 6.0 * s).round();
        let (track, _) = self.rrect(tmax, bh, bh / 2.0, &self.solid(Rgba(255, 255, 255, 0x1F))?)?;
        Self::place(&track, tx, by)?;
        kids.InsertAtTop(&track)?;
        if let Some(f) = frac {
            let fw = (tmax * f).round().max(bh);
            let fill = if r.paused { self.solid(Rgba(255, 255, 255, 0x66))? } else { self.dl_brush()? };
            let (fv, _) = self.rrect(fw, bh, bh / 2.0, &fill)?;
            Self::place(&fv, tx, by)?;
            kids.InsertAtTop(&fv)?;
        }
        if buttons {
            let cy = (iy + (ipx - bs) / 2.0).round();
            let mut bx = w - pad - bs;
            for (glyph, hit, danger) in [('\u{E711}', Hit::DlCancel(r.id), true), (if r.paused { '\u{E768}' } else { '\u{E769}' }, Hit::DlToggle(r.id), false)] {
                let bg = if danger { self.solid(Rgba(255, 80, 80, 0x40))? } else { self.solid(Rgba(255, 255, 255, 0x1F))? };
                let (b, _) = self.rrect(bs, bs, bs / 2.0, &bg)?;
                Self::place(&b, bx, cy)?;
                kids.InsertAtTop(&b)?;
                let g = self.text.glyph(gfx, glyph, (12.0 * s).round(), 0.9)?;
                kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, bx + (bs - g.width) / 2.0, cy + (bs - g.height) / 2.0)?)?;
                self.hits.push((hit, RECT { left: (bx - 2.0 * s) as i32, top: (cy - 2.0 * s) as i32, right: (bx + bs + 2.0 * s) as i32, bottom: (cy + bs + 2.0 * s) as i32 }));
                bx -= bs + 8.0 * s;
            }
        }
        Ok(rh.max(by + bh + 10.0 * s - y))
    }
}
