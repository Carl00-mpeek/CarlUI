//! Medya panelinde şarkıyla birlikte akan sözler: üç satırlık pencere; ortada
//! söylenen satır parlak, öncesi ve sonrası soluk. Satır değişince şerit
//! yaylanarak bir satır yukarı kayar, satırlar yumuşakça parlar/söner. Panel
//! yeniden kurulmaz; yalnızca görünen satırların çevresi çizilir.

use super::*;
use crate::lyrics::Lyrics;
use std::sync::Arc;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

/// Sözleri şarkıyla eşleyen yoklama (ms aralıkla).
pub const TIMER_LYRICS: usize = 53;
const TICK_MS: u32 = 100;
/// Satır yüksekliği (DIP) ve görünen satır sayısı.
const LINE_H: f32 = 22.0;
const ROWS: f32 = 3.0;
/// Adanın küçük hâlindeki tek satırın yazı boyu.
const LINE_PT: f32 = 12.5;
/// Sözler bir tık önce gelsin: göze, sesle aynı anda değişiyormuş gibi görünür.
const LEAD: f64 = 0.25;
/// Sığmayan satırda hapın çıkabileceği en büyük genişlik (DIP).
const WIDE_PILL: f32 = 590.0;
/// Uzama bu adımlarla olur (DIP): birbirine yakın boydaki uzun satırlarda hap kıpırdamaz.
const WIDE_STEP: f32 = 12.0;

/// `slot` genişliğindeki alana `text` sığmıyorsa hapa eklenecek genişlik: iki yana
/// eşit bölünsün diye `2 * step`in katı, en çok `max`.
fn stretch_for(text: f32, slot: f32, step: f32, max: f32) -> f32 {
    if text <= slot {
        return 0.0;
    }
    let two = step.round().max(1.0) * 2.0;
    (((text - slot) / two).ceil() * two).min(max)
}

pub(crate) struct LyricBox {
    strip: ContainerVisual,
    lyr: Arc<Lyrics>,
    /// Çizili satırlar ve yazı genişlikleri.
    shown: HashMap<usize, (SpriteVisual, f32)>,
    cur: Option<Option<usize>>,
    lh: f32,
    w: f32,
    /// Görünen satır sayısı (panelde 3, küçük adada 1).
    rows: f32,
    pt: f32,
    /// Hapın uzayabileceği en çok genişlik (panelde 0).
    more: f32,
}

impl Island {
    /// Panelde `y`'den başlayan söz alanını kurar; yüksekliğini döndürür.
    pub(super) fn lyric_area(&mut self, gfx: &Gfx, kids: &VisualCollection, w: f32, y: f32, lyr: Arc<Lyrics>, pos: f64) -> Result<f32> {
        let lh = (LINE_H * self.s).round();
        let h = lh * ROWS;
        let area = self.comp.CreateContainerVisual()?;
        area.SetSize(v2(w, h))?;
        // Şeridin alanın dışına taşan satırları görünmesin.
        area.SetClip(&self.comp.CreateInsetClip()?)?;
        Self::place(&area, 0.0, y)?;
        let strip = self.comp.CreateContainerVisual()?;
        area.Children()?.InsertAtTop(&strip)?;
        kids.InsertAtTop(&area)?;
        self.lyric = Some(LyricBox { strip, lyr, shown: HashMap::new(), cur: None, lh, w, rows: ROWS, pt: 13.5, more: 0.0 });
        // Yeni kurulan alan da çizilemezse boş kalır; yoklama kendini durdurur.
        let _ = self.lyric_step(gfx, pos, false);
        unsafe {
            SetTimer(self.hwnd, TIMER_LYRICS, TICK_MS, None);
        }
        Ok(h)
    }

    /// Küçük adadaki söz satırı gösteriliyor mu (hap uzayabilir mi)?
    pub(super) fn lyric_stretches(&self) -> bool {
        self.lyric.as_ref().is_some_and(|b| b.more > 0.0)
    }

    /// `base` genişliğindeki hapın en çok ne kadar uzayabileceği (çift piksel).
    pub(super) fn wide_max(&self, base: f32) -> f32 {
        (((WIDE_PILL * self.s - base) / 2.0).floor() * 2.0).max(0.0)
    }

    /// Hapın `base`den fazla olan genişliğinin yarısı: içerik ortada durduğu için
    /// kenarlar bu kadar uzaklaşır. Camın o anki boyutunu izler, ayrıca canlandırılmaz.
    fn edge_expr(&self, base: f32, sign: f32) -> Result<ExpressionAnimation> {
        let e = self.comp.CreateExpressionAnimationWithExpression(h!("D * Clamp((r.Size.X - W) / 2, 0, M)"))?;
        e.SetReferenceParameter(h!("r"), &self.glass.root)?;
        e.SetScalarParameter(h!("W"), base)?;
        e.SetScalarParameter(h!("M"), self.wide_max(base) / 2.0)?;
        e.SetScalarParameter(h!("D"), sign)?;
        Ok(e)
    }

    /// Hap uzayınca sol (`sign` -1) ya da sağ (1) kenarla birlikte giden katman.
    pub(super) fn edge_group(&self, kids: &VisualCollection, base: f32, sign: f32) -> Result<VisualCollection> {
        let g = self.comp.CreateContainerVisual()?;
        g.StartAnimation(h!("Offset.X"), &self.edge_expr(base, sign)?)?;
        kids.InsertAtTop(&g)?;
        g.Children()
    }

    /// Adanın küçük hâlinde tek satırlık söz: `(x, 0)`dan `w` genişlik, `h`
    /// yükseklik. Satır değişince eskisi yukarı kayıp söner, yenisi alttan gelir.
    /// `base` hapın uzamamış genişliği; sığmayan satırda alan hapla birlikte açılır.
    pub(super) fn lyric_line(&mut self, gfx: &Gfx, kids: &VisualCollection, base: f32, (x, w, h): (f32, f32, f32), lyr: Arc<Lyrics>, pos: f64) -> Result<()> {
        let area = self.comp.CreateContainerVisual()?;
        area.SetSize(v2(w, h))?;
        // Eksi iç boşluk kırpmayı dışarı taşırır.
        let clip = self.comp.CreateInsetClip()?;
        let open = self.edge_expr(base, -1.0)?;
        clip.StartAnimation(h!("LeftInset"), &open)?;
        clip.StartAnimation(h!("RightInset"), &open)?;
        area.SetClip(&clip)?;
        Self::place(&area, x, 0.0)?;
        let strip = self.comp.CreateContainerVisual()?;
        area.Children()?.InsertAtTop(&strip)?;
        kids.InsertAtTop(&area)?;
        self.lyric = Some(LyricBox { strip, lyr, shown: HashMap::new(), cur: None, lh: h.round(), w, rows: 1.0, pt: LINE_PT, more: self.wide_max(base) });
        let _ = self.lyric_step(gfx, pos, false);
        // `set_view` hapı doğrudan bu genişlikte kurar.
        self.wide = self.lyric_need();
        unsafe {
            SetTimer(self.hwnd, TIMER_LYRICS, TICK_MS, None);
        }
        Ok(())
    }

    /// Zamanlayıcıdan: söylenen satırı izler. Söz alanı yoksa `Ok(false)`;
    /// alan bozulduysa (kapanmış görsel) `Err`: alan atılmıştır, panel yeniden
    /// kurulmalı.
    pub fn lyric_tick(&mut self, gfx: &Gfx, pos: f64) -> Result<bool> {
        if self.lyric.is_none() {
            return Ok(false);
        }
        self.lyric_step(gfx, pos, true)?;
        let need = self.lyric_need();
        if need != self.wide {
            self.stretch(need)?;
        }
        Ok(true)
    }

    /// Söylenen satırın sığması için hapa gereken ek genişlik.
    fn lyric_need(&self) -> f32 {
        let Some(b) = self.lyric.as_ref().filter(|b| b.more > 0.0) else { return 0.0 };
        let text = b.cur.flatten().and_then(|i| b.shown.get(&i)).map_or(0.0, |t| t.1);
        stretch_for(text, b.w, WIDE_STEP * self.s, b.more)
    }

    /// Hapı `extra` kadar uzatır ya da geri çeker. İçerik yeniden kurulmaz: kenarlar
    /// ve söz alanı camın boyutunu izler.
    fn stretch(&mut self, extra: f32) -> Result<()> {
        let old = self.pill_rect();
        self.size.0 += extra - self.wide;
        self.wide = extra;
        self.motion.animate(&self.glass.root, h!("Size.X"), self.size.0, 0.9, 45, 0)?;
        if !self.slid_up {
            // Hareket boyunca geniş olanı kapsa; bitince `region_done` daraltır.
            let new = self.pill_rect();
            let r = RECT { left: old.left.min(new.left), right: old.right.max(new.right), ..new };
            self.set_region(Some((self.card_region().unwrap_or(r), false)));
            unsafe {
                SetTimer(self.hwnd, TIMER_REGION, 480, None);
            }
        }
        Ok(())
    }

    /// Söz alanını bırakır ve yoklamayı durdurur (ada gizlenirken / oyunda).
    pub fn lyric_stop(&mut self) {
        self.lyric = None;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_LYRICS);
        }
    }

    fn lyric_step(&mut self, gfx: &Gfx, pos: f64, animate: bool) -> Result<()> {
        let Some(mut b) = self.lyric.take() else { return Ok(()) };
        let idx = b.lyr.index_at(pos + LEAD);
        if b.cur != Some(idx) {
            // Bozulan alan tutulmaz: eskiden her satır değişiminde aynı hata
            // yinelenir, sözler bir sonraki yeniden kuruluşa dek görünmezdi.
            if let Err(e) = self.lyric_move(gfx, &mut b, idx, animate && self.motion.speed > 0.0) {
                carlui_core::warn!("şarkı sözü çizilemedi, alan yeniden kurulacak: {e}");
                return Err(e);
            }
            b.cur = Some(idx);
        }
        self.lyric = Some(b);
        Ok(())
    }

    fn lyric_move(&self, gfx: &Gfx, b: &mut LyricBox, idx: Option<usize>, animate: bool) -> Result<()> {
        let n = b.lyr.lines.len() as isize;
        // İlk satırdan önce: ilk satır alttaki sırada, bekliyor.
        let c = idx.map_or(-1, |i| i as isize);
        let kids = b.strip.Children()?;
        // Uzaktaki satırlar atılır, yakındakiler gerekirse çizilir.
        b.shown.retain(|&i, v| {
            let keep = (c - 3..=c + 3).contains(&(i as isize));
            if !keep {
                let _ = kids.Remove(&v.0);
            }
            keep
        });
        let pad = if b.rows > 1.0 { 24.0 * self.s } else { 0.0 };
        for i in (c - 2).max(0)..=(c + 2).min(n - 1) {
            let i = i as usize;
            if b.shown.contains_key(&i) {
                continue;
            }
            let text = b.lyr.lines[i].text.as_str();
            let text = if text.is_empty() { "♪" } else { text };
            let (v, tw, th) = self.label(gfx, text, b.pt, true, b.w + b.more - 2.0 * pad, 0.97)?;
            Self::place(&v, ((b.w - tw) / 2.0).round(), (i as f32 * b.lh + (b.lh - th) / 2.0).round())?;
            v.SetCenterPoint(Vector3 { X: tw / 2.0, Y: th / 2.0, Z: 0.0 })?;
            v.SetOpacity(0.0)?;
            v.SetScale(Vector3 { X: 0.9, Y: 0.9, Z: 1.0 })?;
            kids.InsertAtTop(&v)?;
            b.shown.insert(i, (v, tw));
        }
        // Söylenen satır ortadaki sırada.
        let to = ((b.rows - 1.0) / 2.0 * b.lh - c as f32 * b.lh).round();
        if animate {
            self.motion.animate(&b.strip, h!("Offset.Y"), to, 0.85, 90, 0)?;
        } else {
            b.strip.SetOffset(v3(0.0, to))?;
        }
        for (&i, (v, _)) in &b.shown {
            let d = (i as isize - c).abs();
            let (op, sc) = match d {
                0 => (1.0, 1.0),
                1 if b.rows > 1.0 => (0.4, 0.9),
                _ => (0.0, 0.9),
            };
            if animate {
                self.motion.fade(v, h!("Opacity"), op, 260, 0)?;
                self.motion.scale(v, sc, 0.8, 70, 0)?;
            } else {
                v.SetOpacity(op)?;
                v.SetScale(Vector3 { X: sc, Y: sc, Z: 1.0 })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::stretch_for;

    #[test]
    fn sigan_satirda_hap_uzamaz() {
        assert_eq!(stretch_for(0.0, 240.0, 12.0, 270.0), 0.0);
        assert_eq!(stretch_for(240.0, 240.0, 12.0, 270.0), 0.0);
    }

    #[test]
    fn uzun_satir_sigacak_kadar_uzatir() {
        for text in [241.0f32, 263.0, 264.0, 265.0, 400.0] {
            let more = stretch_for(text, 240.0, 12.0, 270.0);
            assert!(240.0 + more >= text && more - (text - 240.0) < 24.0, "{text}: {more}");
            assert_eq!(more % 24.0, 0.0);
        }
        // Yakın boydaki iki satır aynı genişlikte kalır.
        assert_eq!(stretch_for(250.0, 240.0, 12.0, 270.0), stretch_for(262.0, 240.0, 12.0, 270.0));
    }

    #[test]
    fn uzama_sinirli() {
        assert_eq!(stretch_for(5000.0, 240.0, 12.0, 270.0), 270.0);
        assert_eq!(stretch_for(5000.0, 240.0, 12.0, 0.0), 0.0);
    }
}
