//! Adanın görünümlerini kurar: saat, tarih, bildirim, medya paneli, ses ve
//! parlaklık göstergesi, indirme, dinleme ve diğer görünümlerin görsel ağacı.

use super::*;

/// Spotify'ın akıllı karıştırma (mix) yeşili.
const SPOTIFY_GREEN: Rgba = Rgba(30, 215, 96, 255);
/// Beğenilen şarkının kalbi.
const LIKE_RED: Rgba = Rgba(255, 56, 86, 255);
/// Beğenince: kırmızının kalbi doldurma süresi, sonra kalbin büyüyüp dönmesi (ms).
const LIKE_FILL_MS: i64 = 260;
const LIKE_BEAT_MS: i64 = 320;
/// Karıştır/döngü yuvasının genişliği ve yüksekliği (DIP).
const EXTRA_SLOT: f32 = 40.0;

impl Island {
    /// Karıştır ya da döngü yuvasını (yeniden) çizer. Kapalıyken soluk;
    /// açıkken simge ve altındaki nokta beyaz; akıllı karıştırmada (mix) ikisi
    /// de Spotify yeşili, arkada yavaşça nefes alan yeşil ışık. Durum `prev`'den
    /// farklıysa simge "pop" yapar, nokta büyüyerek gelir.
    fn fill_extra(&self, gfx: &Gfx, slot: &ContainerVisual, hit: Hit, x: crate::media::Extras, prev: Option<crate::media::Extras>) -> Result<()> {
        use crate::media::Repeat;
        let s = self.s;
        let sw = (EXTRA_SLOT * s).round();
        let kids = slot.Children()?;
        kids.RemoveAll()?;
        if hit == Hit::Like {
            return self.fill_like(gfx, &kids, sw, x, prev);
        }
        let (glyph, on, enabled, changed) = if hit == Hit::Shuffle {
            ('\u{E8B1}', x.shuffle, x.can_shuffle, prev.is_some_and(|p| (p.shuffle, p.smart) != (x.shuffle, x.smart)))
        } else {
            (if x.repeat == Repeat::Track { '\u{E8ED}' } else { '\u{E8EE}' }, x.repeat != Repeat::Off, x.can_repeat, prev.is_some_and(|p| p.repeat != x.repeat))
        };
        let smart = hit == Hit::Shuffle && x.smart && enabled;
        let alpha = match (enabled, on) {
            (false, _) => 0.25,
            (true, true) => 0.95,
            (true, false) => 0.5,
        };
        let g = self.text.glyph(gfx, glyph, (16.0 * s).round(), if smart { 1.0 } else { alpha })?;
        let gy = (sw - g.height) / 2.0 - 2.0 * s;
        let gx = (sw - g.width) / 2.0;
        if smart {
            self.mix_glow(&kids, sw / 2.0, gy + g.height / 2.0, changed)?;
        }
        let icon = if smart { self.tinted(&g.surface, g.width, g.height, gx, gy, SPOTIFY_GREEN)? } else { self.sprite(&g.surface, g.width, g.height, gx, gy)? };
        kids.InsertAtTop(&icon)?;
        if changed && enabled {
            Self::pop(&icon, g.width, g.height, 0.72)?;
            self.motion.scale(&icon, 1.0, 0.45, 60, 0)?;
        }
        if on && enabled {
            let d = (4.0 * s).round();
            let brush = if smart { self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(SPOTIFY_GREEN))?.cast()? } else { self.solid(Rgba(255, 255, 255, 0xF0))? };
            let (dot, _) = self.rrect(d, d, d / 2.0, &brush)?;
            Self::place(&dot, ((sw - d) / 2.0).round(), (gy + g.height + 3.0 * s).round())?;
            kids.InsertAtTop(&dot)?;
            if changed {
                Self::pop(&dot, d, d, 0.0)?;
                self.motion.scale(&dot, 1.0, 0.6, 55, 40)?;
            }
        }
        Ok(())
    }

    /// Beğen yuvası: beğenilmemişken soluk, içi boş kalp; beğenilince kırmızı.
    /// Beğenince kırmızı dolgu kalbin ortasından büyüyerek içini doldurur,
    /// dolunca kalp bir an büyüyüp eski boyutuna döner. Beğeni kalkınca dolgu
    /// ortaya doğru küçülüp kaybolur. Hepsi compositor'de akar.
    fn fill_like(&self, gfx: &Gfx, kids: &VisualCollection, sw: f32, x: crate::media::Extras, prev: Option<crate::media::Extras>) -> Result<()> {
        let Some(on) = x.liked else { return Ok(()) };
        let s = self.s;
        let changed = prev.is_some_and(|p| p.liked.is_some() && p.liked != x.liked);
        let size = (17.0 * s).round();
        let outline = self.text.glyph(gfx, '\u{EB51}', size, if on { 1.0 } else { 0.6 })?;
        let solid = self.text.glyph(gfx, '\u{EB52}', size, 1.0)?;
        let (gw, gh) = (outline.width, outline.height);
        let (gx, gy) = (((sw - gw) / 2.0).round(), ((sw - gh) / 2.0 - 2.0 * s).round());
        // Kalp ve dolgusu tek katmanda: "büyüyüp dönme" ikisini birlikte ölçekler.
        let heart = self.comp.CreateContainerVisual()?;
        heart.SetSize(v2(sw, sw))?;
        heart.SetCenterPoint(Vector3 { X: gx + gw / 2.0, Y: gy + gh / 2.0, Z: 0.0 })?;
        let hk = heart.Children()?;
        let fill = self.tinted(&solid.surface, solid.width, solid.height, gx, gy, LIKE_RED)?;
        fill.SetCenterPoint(Vector3 { X: solid.width / 2.0, Y: solid.height / 2.0, Z: 0.0 })?;
        hk.InsertAtTop(&fill)?;
        let line = if on { self.tinted(&outline.surface, gw, gh, gx, gy, LIKE_RED)? } else { self.sprite(&outline.surface, gw, gh, gx, gy)? };
        hk.InsertAtTop(&line)?;
        kids.InsertAtTop(&heart)?;
        let still = !changed;
        match (on, still) {
            (true, true) => {}
            (false, true) => fill.SetScale(Vector3 { X: 0.0, Y: 0.0, Z: 1.0 })?,
            (true, false) => {
                // Dolgu ortadan dolar, sonra kalp büyüyüp geri döner.
                fill.SetScale(Vector3 { X: 0.0, Y: 0.0, Z: 1.0 })?;
                self.motion.scale_keys(&fill, &[(1.0, 1.0)], LIKE_FILL_MS, 0)?;
                self.motion.scale_keys(&heart, &[(0.45, 1.3), (1.0, 1.0)], LIKE_BEAT_MS, LIKE_FILL_MS - 30)?;
            }
            (false, false) => self.motion.scale_keys(&fill, &[(1.0, 0.0)], 200, 0)?,
        }
        Ok(())
    }

    /// Karıştır/döngü durumu değişince yalnızca iki yuvayı yerinde yeniden
    /// çizer (panel yeniden kurulmaz: takılma olmaz). Panel açık değilse ya da
    /// durum aynıysa bir şey yapmaz.
    pub fn redraw_extras(&mut self, gfx: &Gfx, x: crate::media::Extras) {
        let prev = self.extras_seen.replace(x);
        if prev == Some(x) {
            return;
        }
        for (hit, slot) in self.extra_slots.clone() {
            if let Err(e) = self.fill_extra(gfx, &slot, hit, x, prev) {
                carlui_core::warn!("karıştır/döngü düğmesi çizilemedi: {e}");
            }
        }
    }

    /// Düğmeye basılı tutarken yuva hafifçe küçülür; bırakınca yaylanarak geri gelir.
    pub fn press_extra(&self, hit: Hit, down: bool) {
        let slot = self.extra_slots.iter().find(|(h, _)| *h == hit).map(|(_, v)| v);
        let slot = slot.or_else(|| self.ctl_slots.iter().find(|(h, _, _)| *h == hit).map(|(_, v, _)| v));
        if let Some(slot) = slot {
            let _ = self.motion.scale(slot, if down { 0.84 } else { 1.0 }, if down { 0.9 } else { 0.5 }, if down { 25 } else { 55 }, 0);
        }
    }

    /// Önceki/oynat/sonraki yuvasına simgeyi çizer; `pop`: küçükten büyüyerek gelir.
    fn fill_ctl(&self, gfx: &Gfx, slot: &ContainerVisual, glyph: char, size: f32, enabled: bool, pop: bool) -> Result<()> {
        let kids = slot.Children()?;
        kids.RemoveAll()?;
        let sz = slot.Size()?;
        let g = self.text.glyph(gfx, glyph, (size * self.s).round(), if enabled { 0.95 } else { 0.3 })?;
        let v = self.sprite(&g.surface, g.width, g.height, (sz.X - g.width) / 2.0, (sz.Y - g.height) / 2.0)?;
        kids.InsertAtTop(&v)?;
        if pop {
            Self::pop(&v, g.width, g.height, 0.55)?;
            self.motion.scale(&v, 1.0, 0.5, 60, 0)?;
        }
        Ok(())
    }

    /// Önceki/sonraki: simge basılan yöne doğru kısa bir kayıp yerine döner.
    pub fn kick(&self, hit: Hit) {
        let Some((_, slot, x)) = self.ctl_slots.iter().find(|(h, _, _)| *h == hit) else { return };
        let dx = if hit == Hit::Next { 7.0 } else { -7.0 } * self.s;
        let _ = slot.SetOffset(Vector3 { X: x + dx, ..slot.Offset().unwrap_or_default() });
        let _ = self.motion.animate(slot, h!("Offset.X"), *x, 0.5, 60, 0);
    }

    /// Çalıyor/durdu değişti: oynat simgesi, dalga, ekolayzır ve ilerleme
    /// yerinde güncellenir (panel yeniden kurulmaz: takılma olmaz). Medya
    /// paneli açık değilse `false` döner; o zaman çağıran yeniden çizer.
    pub fn set_playing(&self, gfx: &Gfx, snap: &Snap) -> bool {
        let Some((_, slot, _)) = self.ctl_slots.iter().find(|(h, _, _)| *h == Hit::Play) else { return false };
        let glyph = if snap.playing { '\u{E769}' } else { '\u{E768}' };
        let size = if self.view == View::Osd { 17.0 } else { 24.0 };
        if let Err(e) = self.fill_ctl(gfx, slot, glyph, size, true, true) {
            carlui_core::warn!("oynat düğmesi çizilemedi: {e}");
            return false;
        }
        let _ = self.wave_playing(snap.playing);
        self.eq_playing(snap.playing);
        self.run_progress(snap);
        true
    }

    /// Aynı anda birden çok medya kaynağı varsa (video, şarkı…) ortası `cx`,
    /// alt kenarı `bottom` olan küçük nokta sırası; gösterilen kaynak uzun ve parlak.
    fn source_dots(&self, kids: &VisualCollection, cx: f32, bottom: f32, size: f32) -> Result<()> {
        let (n, cur) = crate::media::sources();
        if n < 2 {
            return Ok(());
        }
        let n = n.min(6);
        let s = self.s;
        let d = (size * s).round().max(2.0);
        let wide = d * 2.5;
        let gap = (4.0 * s).round();
        let total = wide + d * (n - 1) as f32 + gap * (n - 1) as f32;
        let mut x = (cx - total / 2.0).round();
        for i in 0..n {
            let on = i == cur;
            let dw = if on { wide } else { d };
            let (v, _) = self.rrect(dw, d, d / 2.0, &self.solid(Rgba(255, 255, 255, if on { 0xD0 } else { 0x55 }))?)?;
            Self::place(&v, x, bottom - d)?;
            kids.InsertAtTop(&v)?;
            x += dw + gap;
        }
        Ok(())
    }

    /// Ses göstergesinin altındaki şarkı satırı: kapak, ad, sanatçı ve düğmeler.
    /// Dönüş: kartın yüksekliği.
    fn osd_song(&mut self, gfx: &Gfx, kids: &VisualCollection, snap: &Snap, w: f32, pad: f32, top: f32) -> Result<f32> {
        let s = self.s;
        let y = top + (4.0 * s).round();
        let apx = (40.0 * s).round();
        let a = self.art_or_glyph(gfx, snap, apx, 9.0 * s)?;
        Self::place(&a, pad, y)?;
        kids.InsertAtTop(&a)?;
        let sw = (34.0 * s).round();
        let first = w - (8.0 * s).round() - 3.0 * sw;
        let tx = pad + apx + 10.0 * s;
        let tmax = first - tx - 6.0 * s;
        let (t, _, th) = self.label(gfx, &snap.title, 13.0, true, tmax, 0.96)?;
        let artist = if snap.artist.is_empty() { t!("Bilinmeyen sanatçı", "Unknown artist") } else { &snap.artist };
        let (ar, _, ah) = self.label(gfx, artist, 11.5, false, tmax, 0.62)?;
        let ty = (y + (apx - th - ah - 1.0 * s) / 2.0).round();
        Self::place(&t, tx, ty)?;
        Self::place(&ar, tx, ty + th + 1.0 * s)?;
        kids.InsertAtTop(&t)?;
        kids.InsertAtTop(&ar)?;
        let buttons = [
            (Hit::Prev, '\u{E892}', 14.0, snap.can_prev),
            (Hit::Play, if snap.playing { '\u{E769}' } else { '\u{E768}' }, 17.0, true),
            (Hit::Next, '\u{E893}', 14.0, snap.can_next),
        ];
        for (i, (hit, glyph, size, enabled)) in buttons.into_iter().enumerate() {
            let slot = self.comp.CreateContainerVisual()?;
            slot.SetSize(v2(sw, apx))?;
            slot.SetCenterPoint(Vector3 { X: sw / 2.0, Y: apx / 2.0, Z: 0.0 })?;
            let x = (first + sw * i as f32).round();
            Self::place(&slot, x, y)?;
            kids.InsertAtTop(&slot)?;
            self.fill_ctl(gfx, &slot, glyph, size, enabled, false)?;
            self.ctl_slots.push((hit, slot, x));
            if enabled {
                self.hits.push((hit, RECT { left: x as i32, top: y as i32, right: (x + sw) as i32, bottom: (y + apx) as i32 }));
            }
        }
        Ok(y + apx + (10.0 * s).round())
    }

    pub(super) fn build(&mut self, gfx: &Gfx, view: View, m: &Model) -> Result<(ContainerVisual, f32, f32)> {
        let s = self.s;
        let c = self.comp.CreateContainerVisual()?;
        let kids = c.Children()?;
        self.hits.clear();
        self.progress = None;
        self.extra_slots.clear();
        self.ctl_slots.clear();
        self.lyric = None;
        self.eq_bars.borrow_mut().clear();
        *self.wave_parts.borrow_mut() = None;
        self.volume = None;
        self.elapsed = None;
        self.osd_bar = None;
        self.shift_want = 0.0;
        self.wide = 0.0;
        let compact_h = (30.0 * s).round();
        let (_, _, time, date) = now_hm();
        let time = m.timer.clone().unwrap_or(time);
        let (w, h) = match view {
            View::Hidden => (80.0 * s, compact_h),
            View::Clock => {
                // İndirme hapı uzun olabilir (ad, boyut, hız, kalan süre).
                let (t, tw, th) = self.label(gfx, &time, 13.5, true, 560.0 * s, 0.95)?;
                let badge = if m.badge > 0 { Some(self.badge(gfx, &m.badge_apps, m.badge, compact_h)?) } else { None };
                let extra = badge.as_ref().map_or(0.0, |b| b.1 + 8.0 * s);
                let w = (tw + 40.0 * s + extra).max(84.0 * s).round();
                let tx = (w - tw - extra) / 2.0;
                Self::place(&t, tx, self.mid_top(&time, 13.5, true, 560.0 * s, th, compact_h))?;
                kids.InsertAtTop(&t)?;
                if m.timer.is_some() {
                    self.hits.push((Hit::TimerBadge, RECT { left: (tx - 10.0 * s) as i32, top: 0, right: (tx + tw + 4.0 * s) as i32, bottom: compact_h as i32 }));
                }
                if let Some((b, _)) = badge {
                    Self::place(&b, (tx + tw + 8.0 * s).round(), 0.0)?;
                    kids.InsertAtTop(&b)?;
                }
                // İndirme: hap sağa doğru uzar, saat yerinde kalır.
                match &m.dl {
                    Some(d) => {
                        let more = (dlview::CHIP_EXTRA * s).round();
                        self.dl_chip(gfx, &kids, w - 10.0 * s, compact_h, d)?;
                        self.shift_want = more / 2.0;
                        (w + more, compact_h)
                    }
                    None => (w, compact_h),
                }
            }
            View::Date => {
                let (d, dw, _) = self.label(gfx, &date, 13.0, false, 260.0 * s, 0.7)?;
                let (t, tw, th) = self.label(gfx, &time, 13.5, true, 200.0 * s, 0.95)?;
                let gap = 12.0 * s;
                let w = (dw + gap + tw + 40.0 * s).round();
                let x = (w - dw - gap - tw) / 2.0;
                let ty = self.mid_top(&time, 13.5, true, 200.0 * s, th, compact_h);
                Self::place(&d, x, ty + self.baseline_shift((&time, 13.5, true), (&date, 13.0, false)))?;
                Self::place(&t, x + dw + gap, ty)?;
                kids.InsertAtTop(&d)?;
                kids.InsertAtTop(&t)?;
                (w, compact_h)
            }
            View::Media => {
                let Some(snap) = m.media else { return self.build(gfx, View::Clock, m) };
                let (t, tw, th) = self.label(gfx, &time, 13.5, true, 200.0 * s, 0.95)?;
                let badge = if m.badge > 0 { Some(self.badge(gfx, &m.badge_apps, m.badge, compact_h)?) } else { None };
                // Logolar çoğaldıkça hap biraz uzar.
                let grow = badge.as_ref().map_or(0.0, |b| (b.1 - 18.0 * s).max(0.0) * 2.0);
                // Sözler varsa saatin yerinde o anki satır akar; hap sabit genişlikte
                // kalır ki her satırda boyu oynamasın. Yalnızca sığmayan satırda iki
                // yana uzar, satır geçince geri döner (bkz. `lyricview`).
                let lyr = m.lyrics.clone();
                let w = if lyr.is_some() { (320.0 * s + grow).round() } else { ((tw + 130.0 * s).max(196.0 * s) + grow).round() };
                let lyric_mode = lyr.is_some();
                // Kapak sol, rozet/ekolayzır/indirme sağ kenarla birlikte gider.
                let base = w + if m.dl.is_some() { (dlview::CHIP_EXTRA * s).round() } else { 0.0 };
                let (left, right_side) = if lyric_mode { (self.edge_group(&kids, base, -1.0)?, self.edge_group(&kids, base, 1.0)?) } else { (kids.clone(), kids.clone()) };
                let apx = (20.0 * s).round();
                let a = self.art_or_glyph(gfx, snap, apx, 6.0 * s)?;
                Self::place(&a, (6.0 * s).round(), ((compact_h - apx) / 2.0).round())?;
                left.InsertAtTop(&a)?;
                let eq_w = self.eq_width();
                // Rozet: sözlerde ekolayzırın soluna, yoksa saatin sağına.
                let badge_x = match &badge {
                    Some((_, bw)) if lyric_mode => (w - 21.0 * s - eq_w - bw).round(),
                    _ => ((w + tw) / 2.0 + 8.0 * s).round(),
                };
                if let Some(l) = lyr {
                    let x = (6.0 * s + apx + 10.0 * s).round();
                    let right = if badge.is_some() { w - badge_x + 4.0 * s } else { 17.0 * s + eq_w };
                    self.lyric_line(gfx, &kids, base, (x, w - x - right, compact_h), l, snap.position())?;
                } else {
                    Self::place(&t, (w - tw) / 2.0, self.mid_top(&time, 13.5, true, 200.0 * s, th, compact_h))?;
                    kids.InsertAtTop(&t)?;
                    if m.timer.is_some() {
                        self.hits.push((Hit::TimerBadge, RECT { left: ((w - tw) / 2.0 - 10.0 * s) as i32, top: 0, right: ((w + tw) / 2.0 + 4.0 * s) as i32, bottom: compact_h as i32 }));
                    }
                }
                if let Some((b, _)) = badge {
                    Self::place(&b, badge_x, 0.0)?;
                    right_side.InsertAtTop(&b)?;
                }
                self.equalizer(&right_side, (w - 12.0 * s - eq_w).round(), ((compact_h - 13.0 * s) / 2.0).round(), snap.playing)?;
                self.source_dots(&kids, w / 2.0, (compact_h - 4.0 * s).round(), 3.0)?;
                // İndirme: ekolayzırın sağına simge; hap sağa doğru uzar.
                match &m.dl {
                    Some(d) => {
                        let more = (dlview::CHIP_EXTRA * s).round();
                        self.dl_chip(gfx, &right_side, w - 4.0 * s, compact_h, d)?;
                        self.shift_want = more / 2.0;
                        (w + more, compact_h)
                    }
                    None => (w, compact_h),
                }
            }
            View::Osd => match (m.osd, m.media) {
                (Some(Osd::Volume { level, muted }), song) => {
                    let w = (if song.is_some() { 320.0 } else { 250.0 } * s).round();
                    let pad = (14.0 * s).round();
                    let g = self.text.glyph(gfx, if muted { '\u{E74F}' } else { '\u{E767}' }, (15.0 * s).round(), 0.9)?;
                    kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad, ((compact_h - g.height) / 2.0).round())?)?;
                    let text = if muted { t!("Sessiz", "Muted").to_string() } else { level.to_string() };
                    let (t, tw, th) = self.label(gfx, &text, 13.0, true, 56.0 * s, 0.95)?;
                    Self::place(&t, w - pad - tw, self.mid_top(&text, 13.0, true, 56.0 * s, th, compact_h))?;
                    kids.InsertAtTop(&t)?;
                    let bx = pad + 26.0 * s;
                    let value = if muted { 0.0 } else { level as f32 / 100.0 };
                    let bar = self.bar(&kids, bx, ((compact_h - 4.0 * s) / 2.0).round(), w - bx - pad - 62.0 * s, value, false)?;
                    self.osd_bar = Some((bar, t, w - pad));
                    match song {
                        Some(snap) => (w, self.osd_song(gfx, &kids, snap, w, pad, compact_h)?),
                        None => (w, compact_h),
                    }
                }
                (Some(Osd::Track), Some(snap)) => {
                    let h = (56.0 * s).round();
                    let pad = (8.0 * s).round();
                    let apx = (40.0 * s).round();
                    let a = self.art_or_glyph(gfx, snap, apx, 9.0 * s)?;
                    Self::place(&a, pad, pad)?;
                    kids.InsertAtTop(&a)?;
                    let tx = pad + apx + 12.0 * s;
                    // Kart yazıya göre genişler; ancak bundan uzunu kısaltılır.
                    let tmax = 480.0 * s;
                    let (t, tw, th) = self.label(gfx, &snap.title, 13.5, true, tmax, 0.96)?;
                    let artist = if snap.artist.is_empty() { t!("Bilinmeyen sanatçı", "Unknown artist") } else { &snap.artist };
                    let (ar, aw, ah) = self.label(gfx, artist, 12.0, false, tmax, 0.62)?;
                    let y = ((h - th - ah - 2.0 * s) / 2.0).round();
                    Self::place(&t, tx, y)?;
                    Self::place(&ar, tx, y + th + 2.0 * s)?;
                    kids.InsertAtTop(&t)?;
                    kids.InsertAtTop(&ar)?;
                    ((tx + tw.max(aw) + 20.0 * s).max(200.0 * s).round(), h)
                }
                _ => return self.build(gfx, View::Clock, m),
            },
            View::MediaFull => {
                let Some(snap) = m.media else { return self.build(gfx, View::Clock, m) };
                let w = (380.0 * s).round();
                let pad = (16.0 * s).round();
                let apx = (60.0 * s).round();
                let a = self.art_or_glyph(gfx, snap, apx, 12.0 * s)?;
                Self::place(&a, pad, pad)?;
                kids.InsertAtTop(&a)?;
                let tx = pad + apx + 14.0 * s;
                let tmax = w - tx - pad - 13.0 * s - self.eq_width();
                let (t, _, th) = self.label(gfx, &snap.title, 14.5, true, tmax, 0.96)?;
                Self::place(&t, tx, pad + 6.0 * s)?;
                kids.InsertAtTop(&t)?;
                let artist = if snap.artist.is_empty() { t!("Bilinmeyen sanatçı", "Unknown artist") } else { &snap.artist };
                // Sanatçı satırının sağında kompakt ses: simge + kısa çubuk.
                let vbw = (78.0 * s).round();
                let vbx = w - pad - vbw - 4.0 * s;
                let vix = vbx - 22.0 * s;
                let amax = match m.app_volume {
                    Some(_) => (vix - tx - 10.0 * s).max(60.0 * s),
                    None => tmax,
                };
                let ay = pad + 6.0 * s + th + 2.0 * s;
                let (ar, _, ah) = self.label(gfx, artist, 12.5, false, amax, 0.62)?;
                Self::place(&ar, tx, ay)?;
                kids.InsertAtTop(&ar)?;
                if let Some(vol) = m.app_volume {
                    let cy = (ay + ah / 2.0).round();
                    let g = self.text.glyph(gfx, if vol <= 0.0 { '\u{E74F}' } else { '\u{E767}' }, (13.0 * s).round(), 0.75)?;
                    kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, vix, (cy - g.height / 2.0).round())?)?;
                    let b = self.bar(&kids, vbx, (cy - 2.0 * s).round(), vbw, vol, true)?;
                    let half = 12.0 * s;
                    self.hits.push((Hit::Volume, RECT { left: (vbx - 8.0 * s) as i32, top: (cy - half) as i32, right: (vbx + vbw + 8.0 * s) as i32, bottom: (cy + half) as i32 }));
                    self.volume = Some(b);
                }
                self.equalizer(&kids, (w - pad - self.eq_width()).round(), pad + 8.0 * s, snap.playing)?;
                self.hits.push((Hit::Source, RECT { left: pad as i32, top: pad as i32, right: (w - pad) as i32, bottom: (pad + apx) as i32 }));

                // İlerleme: geçen süre | çubuk | toplam süre
                let py = pad + apx + 16.0 * s;
                let lw = 42.0 * s;
                if snap.end > 0.0 {
                    let pos = snap.position();
                    let (el, ew, eh) = self.label(gfx, &fmt_time(pos), 11.0, false, lw, 0.6)?;
                    Self::place(&el, pad, py)?;
                    kids.InsertAtTop(&el)?;
                    let (tot, tw2, _) = self.label(gfx, &fmt_time(snap.end), 11.0, false, lw, 0.6)?;
                    Self::place(&tot, w - pad - tw2, py)?;
                    kids.InsertAtTop(&tot)?;
                    let bx = pad + lw;
                    let bw = w - 2.0 * pad - 2.0 * lw;
                    let by = (py + eh / 2.0 - 2.0 * s).round();
                    let b = self.bar(&kids, bx, by, bw, (pos / snap.end) as f32, false)?;
                    self.wave(gfx, &kids, &b, by, snap.playing)?;
                    if snap.can_seek {
                        self.hits.push((Hit::Seek, RECT { left: bx as i32, top: (by - 9.0 * s) as i32, right: (bx + bw) as i32, bottom: (by + 13.0 * s) as i32 }));
                    }
                    self.progress = Some(b);
                    self.elapsed = Some((el, ew));
                    self.prog_duration = snap.end;
                    self.run_progress(snap);
                }

                // Düğmeler
                let by = py + 20.0 * s;
                let bh = (40.0 * s).round();
                let cx = w / 2.0;
                let buttons = [
                    (Hit::Prev, '\u{E892}', 18.0, snap.can_prev, cx - 64.0 * s),
                    (Hit::Play, if snap.playing { '\u{E769}' } else { '\u{E768}' }, 24.0, true, cx),
                    (Hit::Next, '\u{E893}', 18.0, snap.can_next, cx + 64.0 * s),
                ];
                // Her düğme kendi yuvasında: basınca yuva küçülür, oynat simgesi
                // yerinde değişir (panel yeniden kurulmaz).
                let sw = (48.0 * s).round();
                for (hit, glyph, size, enabled, bx) in buttons {
                    let slot = self.comp.CreateContainerVisual()?;
                    slot.SetSize(v2(sw, bh))?;
                    slot.SetCenterPoint(Vector3 { X: sw / 2.0, Y: bh / 2.0, Z: 0.0 })?;
                    let sx = (bx - sw / 2.0).round();
                    Self::place(&slot, sx, by)?;
                    kids.InsertAtTop(&slot)?;
                    self.fill_ctl(gfx, &slot, glyph, size, enabled, false)?;
                    self.ctl_slots.push((hit, slot, sx));
                    if enabled {
                        let hw = 24.0 * s;
                        self.hits.push((hit, RECT { left: (bx - hw) as i32, top: by as i32, right: (bx + hw) as i32, bottom: (by + bh) as i32 }));
                    }
                }
                // Spotify: solda karıştır, sağda döngü. Her biri kendi katmanında
                // (yuva): durum değişince yalnızca o yuva yerinde yeniden çizilir
                // (`redraw_extras`), panelin geri kalanı yeniden kurulmaz.
                if let Some(x) = snap.extras {
                    let prev = self.extras_seen.replace(x);
                    let sw = (EXTRA_SLOT * s).round();
                    for (hit, bx) in [(Hit::Shuffle, cx - 128.0 * s), (Hit::Repeat, cx + 128.0 * s)] {
                        let slot = self.comp.CreateContainerVisual()?;
                        slot.SetSize(v2(sw, bh))?;
                        slot.SetCenterPoint(Vector3 { X: sw / 2.0, Y: bh / 2.0, Z: 0.0 })?;
                        Self::place(&slot, (bx - sw / 2.0).round(), by)?;
                        kids.InsertAtTop(&slot)?;
                        self.fill_extra(gfx, &slot, hit, x, prev)?;
                        self.extra_slots.push((hit, slot));
                        // Hep tıklanabilir: izin yoksa `toggle_extra` bir şey yapmaz.
                        let hw = 20.0 * s;
                        self.hits.push((hit, RECT { left: (bx - hw) as i32, top: by as i32, right: (bx + hw) as i32, bottom: (by + bh) as i32 }));
                    }
                    // Beğen (kalp): sıranın en sağında, döngünün yanında. Yalnızca
                    // beğeni durumu biliniyorsa (Spotify şarkısı, hesap bağlı).
                    if x.liked.is_some() {
                        let bx = (w - pad - 10.0 * s).round();
                        let slot = self.comp.CreateContainerVisual()?;
                        slot.SetSize(v2(sw, bh))?;
                        slot.SetCenterPoint(Vector3 { X: sw / 2.0, Y: bh / 2.0, Z: 0.0 })?;
                        Self::place(&slot, (bx - sw / 2.0).round(), by)?;
                        kids.InsertAtTop(&slot)?;
                        self.fill_extra(gfx, &slot, Hit::Like, x, prev)?;
                        self.extra_slots.push((Hit::Like, slot));
                        let hw = 16.0 * s;
                        self.hits.push((Hit::Like, RECT { left: (bx - hw) as i32, top: by as i32, right: (bx + hw) as i32, bottom: (by + bh) as i32 }));
                    }
                }

                let mut h = by + bh + 8.0 * s;
                // Şarkı sözleri: düğmelerin altında, şarkıyla birlikte akar.
                if let Some(l) = m.lyrics.clone() {
                    let ly = by + bh + 2.0 * s;
                    h = ly + self.lyric_area(gfx, &kids, w, ly, l, snap.position())? + 12.0 * s;
                }
                // Birden çok kaynak varsa altta küçük noktalar (kaydırınca geçilir).
                self.source_dots(&kids, w / 2.0, (h - 5.0 * s).round(), 4.0)?;
                (w, h.round())
            }
            View::Note => {
                let Some(n) = m.note else { return self.build(gfx, View::Clock, m) };
                let w = (380.0 * s).round();
                let pad = (14.0 * s).round();
                let ipx = (40.0 * s).round();
                let has_body = !n.body.is_empty();
                let base = if has_body { (74.0 * s).round() } else { (62.0 * s).round() };
                let tx = pad + ipx + 12.0 * s;
                let tmax = w - tx - pad;
                // Sığmayan başlık ve içerik alt satırlara iner; kart da o kadar uzar.
                let (an, _, ah) = self.label(gfx, &n.app, 11.0, false, tmax - 50.0 * s, 0.55)?;
                let (nowl, nw, _) = self.label(gfx, t!("şimdi", "now"), 11.0, false, 60.0 * s, 0.45)?;
                let (t, _, th) = self.label_wrap(gfx, &n.title, 13.5, true, tmax, 80.0 * s, 0.96)?;
                let body = if has_body { Some(self.label_wrap(gfx, &n.body, 12.5, false, tmax, 260.0 * s, 0.7)?) } else { None };
                let y0 = if has_body { 10.0 * s } else { 12.0 * s };
                let ty = y0 + ah + 1.0 * s;
                let end = ty + th + body.as_ref().map_or(0.0, |b| 1.0 * s + b.2);
                let head = base.max((end + 8.0 * s).round());
                // Güncelleme bildiriminin düğmeleri hep açık; ekran görüntüsününkiler tıklayınca.
                let open = (m.note_open && n.shot.is_some()) || n.update.is_some();
                let h = if open { head + (34.0 * s).round() } else { head };
                let icon: Visual = match n.logo.as_ref().map(|b| self.art(gfx, b, ipx, 10.0 * s, true)) {
                    Some(Ok(Some(v))) => v.cast()?,
                    _ => {
                        let c = self.comp.CreateContainerVisual()?;
                        let (bg, _) = self.rrect(ipx, ipx, 10.0 * s, &self.accent_brush()?)?;
                        c.Children()?.InsertAtTop(&bg)?;
                        let g = carlui_ui::tone::literal(|| self.text.glyph(gfx, '\u{EA8F}', (ipx * 0.5).round(), 0.95))?;
                        c.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, (ipx - g.width) / 2.0, (ipx - g.height) / 2.0)?)?;
                        c.cast()?
                    }
                };
                Self::place(&icon, pad, ((base - ipx) / 2.0).round())?;
                kids.InsertAtTop(&icon)?;
                Self::place(&an, tx, y0)?;
                Self::place(&nowl, w - pad - nw, y0)?;
                Self::place(&t, tx, ty)?;
                kids.InsertAtTop(&an)?;
                kids.InsertAtTop(&nowl)?;
                kids.InsertAtTop(&t)?;
                if let Some((b, _, _)) = body {
                    Self::place(&b, tx, ty + th + 1.0 * s)?;
                    kids.InsertAtTop(&b)?;
                }
                if open {
                    let py = head - 4.0 * s;
                    let mut px = tx;
                    let buttons: &[(&str, bool)] = if n.update.is_some() {
                        &[(t!("Güncelle", "Update"), false), (t!("Sonra", "Later"), false)]
                    } else {
                        &[(t!("Aç", "Open"), false), (t!("Düzenle", "Edit"), false), (t!("Sil", "Delete"), true)]
                    };
                    for (k, &(label, danger)) in buttons.iter().enumerate() {
                        let pw = self.hub_pill(gfx, &kids, label, px, py, danger)?;
                        self.hits.push((Hit::BannerAct(k as u8), RECT { left: px as i32, top: py as i32, right: (px + pw) as i32, bottom: (py + 24.0 * s) as i32 }));
                        px += pw + 6.0 * s;
                    }
                }
                self.fx_attach(gfx, &c, w, h);
                (w, h)
            }
            View::Search => self.build_search(gfx, &kids, m)?,
            View::Clip => self.build_clip(gfx, &kids, m)?,
            View::Hub => self.build_hub(gfx, &kids, m)?,
            View::Offer => self.build_offer(gfx, &kids, m)?,
            View::Timer if !m.timers.is_empty() => self.build_timer(gfx, &kids, m)?,
            View::Alarm if m.alarm.is_some() => self.build_alarm(gfx, &kids, m)?,
            View::Timer | View::Alarm => return self.build(gfx, View::Clock, m),
            View::Download => match &m.dl {
                Some(d) => self.build_dl(gfx, &kids, d)?,
                None => return self.build(gfx, View::Clock, m),
            },
        };
        Ok((c, w, h))
    }
}
