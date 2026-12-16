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

pub(crate) struct LyricBox {
    strip: ContainerVisual,
    lyr: Arc<Lyrics>,
    shown: HashMap<usize, SpriteVisual>,
    cur: Option<Option<usize>>,
    lh: f32,
    w: f32,
    /// Görünen satır sayısı (panelde 3, küçük adada 1).
    rows: f32,
    pt: f32,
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
        self.lyric = Some(LyricBox { strip, lyr, shown: HashMap::new(), cur: None, lh, w, rows: ROWS, pt: 13.5 });
        // Yeni kurulan alan da çizilemezse boş kalır; yoklama kendini durdurur.
        let _ = self.lyric_step(gfx, pos, false);
        unsafe {
            SetTimer(self.hwnd, TIMER_LYRICS, TICK_MS, None);
        }
        Ok(h)
    }

    /// Adanın küçük hâlinde tek satırlık söz: `(x, 0)`dan `w` genişlik, `h`
    /// yükseklik. Satır değişince eskisi yukarı kayıp söner, yenisi alttan gelir.
    pub(super) fn lyric_line(&mut self, gfx: &Gfx, kids: &VisualCollection, x: f32, w: f32, h: f32, lyr: Arc<Lyrics>, pos: f64) -> Result<()> {
        let area = self.comp.CreateContainerVisual()?;
        area.SetSize(v2(w, h))?;
        area.SetClip(&self.comp.CreateInsetClip()?)?;
        Self::place(&area, x, 0.0)?;
        let strip = self.comp.CreateContainerVisual()?;
        area.Children()?.InsertAtTop(&strip)?;
        kids.InsertAtTop(&area)?;
        self.lyric = Some(LyricBox { strip, lyr, shown: HashMap::new(), cur: None, lh: h.round(), w, rows: 1.0, pt: LINE_PT });
        let _ = self.lyric_step(gfx, pos, false);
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
        Ok(true)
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
                let _ = kids.Remove(&*v);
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
            let (v, tw, th) = self.label(gfx, text, b.pt, true, b.w - 2.0 * pad, 0.97)?;
            Self::place(&v, ((b.w - tw) / 2.0).round(), (i as f32 * b.lh + (b.lh - th) / 2.0).round())?;
            v.SetCenterPoint(Vector3 { X: tw / 2.0, Y: th / 2.0, Z: 0.0 })?;
            v.SetOpacity(0.0)?;
            v.SetScale(Vector3 { X: 0.9, Y: 0.9, Z: 1.0 })?;
            kids.InsertAtTop(&v)?;
            b.shown.insert(i, v);
        }
        // Söylenen satır ortadaki sırada.
        let to = ((b.rows - 1.0) / 2.0 * b.lh - c as f32 * b.lh).round();
        if animate {
            self.motion.animate(&b.strip, h!("Offset.Y"), to, 0.85, 90, 0)?;
        } else {
            b.strip.SetOffset(v3(0.0, to))?;
        }
        for (&i, v) in &b.shown {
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
