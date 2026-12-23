//! Süre ve ses çubukları: akış, sürükleme ve tıklanan yere süzülme.

use super::*;

impl Island {
    /// İlerleme çubuğunu şimdiki konumdan sona doğru doğrusal olarak akıt.
    pub fn run_progress(&self, snap: &Snap) {
        let Some(b) = &self.progress else { return };
        if snap.end <= 0.0 {
            return;
        }
        let pos = snap.position();
        let frac = (pos / snap.end).clamp(0.0, 1.0) as f32;
        let remain = snap.end - pos;
        let moving = snap.playing && remain > 0.2;
        // Tıklama kayması sürüyorsa kesilmez: önce yerine kayar, sonra akar.
        if let Some(g) = self.glide_left(Hit::Seek) {
            let run = || -> Result<()> {
                if !moving {
                    return self.glide_to(b, frac, g);
                }
                let total = g + (remain * 1000.0) as i64;
                // Ekranda görünen yerden başlar (bkz. `Tween`).
                let from = b.tw.get().now();
                b.tw.set(carlui_ui::motion::Tween::new(from, frac, g as f32, true));
                let a = self.comp.CreateVector2KeyFrameAnimation()?;
                a.InsertKeyFrameWithEasingFunction(0.0, v2((b.w * from).max(0.01), b.th), &self.comp.CreateLinearEasingFunction()?)?;
                a.InsertKeyFrameWithEasingFunction(g as f32 / total as f32, v2((b.w * frac).max(0.01), b.th), &self.glide_ease()?)?;
                a.InsertKeyFrameWithEasingFunction(1.0, v2(b.w, b.th), &self.comp.CreateLinearEasingFunction()?)?;
                a.SetDuration(ts(total))?;
                b.geom.StartAnimation(h!("Size"), &a)
            };
            if run().is_ok() {
                return;
            }
        }
        Self::set_bar(b, frac);
        if !moving {
            return;
        }
        let run = || -> Result<()> {
            let a = self.comp.CreateVector2KeyFrameAnimation()?;
            let lin = self.comp.CreateLinearEasingFunction()?;
            a.InsertKeyFrameWithEasingFunction(0.0, v2((b.w * frac).max(0.01), b.th), &lin)?;
            a.InsertKeyFrameWithEasingFunction(1.0, v2(b.w, b.th), &lin)?;
            a.SetDuration(ts((remain * 1000.0) as i64))?;
            b.geom.StartAnimation(h!("Size"), &a)?;
            b.tw.set(carlui_ui::motion::Tween::new(frac, 1.0, (remain * 1000.0) as f32, false));
            Ok(())
        };
        let _ = run();
    }

    /// Geçen süre etiketini yeniler (panel açıkken saniyede bir).
    pub fn tick_elapsed(&mut self, gfx: &Gfx, snap: &Snap) {
        let Some((v, _)) = &self.elapsed else { return };
        let Ok(t) = self.text.render(gfx, &fmt_time(snap.position()), 11.0 * self.s, false, 42.0 * self.s, 0.6) else { return };
        if let Ok(b) = self.comp.CreateSurfaceBrushWithSurface(&t.surface) {
            let _ = b.SetStretch(CompositionStretch::Fill);
            let _ = v.SetBrush(&b);
            let _ = v.SetSize(v2(t.width, t.height));
        }
    }

    /// Ses göstergesi şarkısı ve düğmeleriyle, kart olarak mı açık?
    pub fn osd_card(&self) -> bool {
        self.view == View::Osd && !self.ctl_slots.is_empty()
    }

    /// Açık ses göstergesini yeni değere kaydırır; ada yeniden kurulmaz.
    /// Dönüş: false ise gösterge ekranda değil, görünüm kurulmalı.
    pub fn slide_volume(&self, gfx: &Gfx, level: u8) -> bool {
        let (View::Osd, Some((b, num, right))) = (self.view, &self.osd_bar) else { return false };
        let v = level as f32 / 100.0;
        let slide = || -> Result<()> {
            let text = level.to_string();
            let (s, h) = (self.s, (30.0 * self.s).round());
            let (t, tw, th) = self.label(gfx, &text, 13.0, true, 56.0 * s, 0.95)?;
            num.SetBrush(&t.Brush()?)?;
            num.SetSize(t.Size()?)?;
            Self::place(num, right - tw, self.mid_top(&text, 13.0, true, 56.0 * s, th, h))
        };
        if slide().is_err() {
            return false;
        }
        if self.motion.speed <= 0.0 || self.follow_bar(b, v).is_err() {
            Self::set_bar(b, v);
        }
        true
    }

    /// Ekranda görünen yerden `v`'ye `FOLLOW_CURVE` ile kayar.
    fn follow_bar(&self, b: &Bar, v: f32) -> Result<()> {
        let ms = carlui_ui::motion::FOLLOW_MS;
        let mut tw = b.tw.get();
        let from = tw.follow(v, ms as f32);
        b.tw.set(tw);
        let ((x1, y1), (x2, y2)) = carlui_ui::motion::FOLLOW_CURVE;
        let a = self.comp.CreateVector2KeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(0.0, v2((b.w * from).max(0.01), b.th), &self.comp.CreateLinearEasingFunction()?)?;
        a.InsertKeyFrameWithEasingFunction(1.0, v2((b.w * v).max(0.01), b.th), &self.comp.CreateCubicBezierEasingFunction(v2(x1, y1), v2(x2, y2))?)?;
        a.SetDuration(ts(ms))?;
        b.geom.StartAnimation(h!("Size"), &a)
    }

    pub(super) fn bar_at(&self, which: Hit, x: i32) -> Option<(&Bar, f32)> {
        let b = match which {
            Hit::Seek => self.progress.as_ref()?,
            Hit::Volume => self.volume.as_ref()?,
            _ => return None,
        };
        Some((b, ((x as f32 - self.ox() - b.x0) / b.w).clamp(0.0, 1.0)))
    }

    /// Sürüklerken çubuk imleci kısa bir yumuşatmayla izler (her harekette
    /// kaldığı yerden yeniden hedeflenir); 0..1 değeri döndürür. Tıklama
    /// kayması sürüyorsa o kesilmez, kalan süresiyle yeni hedefe döner.
    pub fn drag_bar(&self, which: Hit, x: i32) -> Option<f32> {
        let (b, v) = self.bar_at(which, x)?;
        // Tıklama kayması sürerken farenin bir iki piksel oynaması onu kesmez.
        if let (Some(ms), Some((_, _, to))) = (self.glide_left(which), self.glide.get()) {
            if ms > FOLLOW_MS && (v - to).abs() < 0.015 {
                return Some(to);
            }
        }
        // Doğrusal, kısa takip: her harekette kaldığı yerden yeniden hedeflenir;
        // hız sıfırlanmadığı için takılmadan, akarak izler.
        if self.motion.speed <= 0.0 || self.move_bar(b, v, FOLLOW_MS, false).is_err() {
            Self::set_bar(b, v);
            return Some(v);
        }
        // Bırakınca ilerleme akışı bu yumuşatmanın sonundan başlar (bkz. `run_progress`).
        self.glide.set(Some((which, std::time::Instant::now() + std::time::Duration::from_millis(FOLLOW_MS as u64), v)));
        Some(v)
    }

    /// Çubuğa tıklandı: dolu kısım (ve tutamaç) tıklanan yere kayarak gider.
    pub fn press_bar(&self, which: Hit, x: i32) -> Option<f32> {
        let (b, v) = self.bar_at(which, x)?;
        if self.motion.speed <= 0.0 || self.glide_to(b, v, GLIDE_MS).is_err() {
            Self::set_bar(b, v);
            return Some(v);
        }
        self.glide.set(Some((which, std::time::Instant::now() + std::time::Duration::from_millis(GLIDE_MS as u64), v)));
        Some(v)
    }

    /// Bu çubukta süren tıklama kaymasının kalan süresi (ms).
    pub(super) fn glide_left(&self, which: Hit) -> Option<i64> {
        let (h, until, _) = self.glide.get()?;
        let left = until.checked_duration_since(std::time::Instant::now())?.as_millis() as i64;
        (h == which && left > 0).then_some(left)
    }

    /// Dolu kısmı `v`'ye yavaşlayarak kaydırır.
    pub(super) fn glide_to(&self, b: &Bar, v: f32, ms: i64) -> Result<()> {
        self.move_bar(b, v, ms, true)
    }

    /// `ease`: yavaşlayarak durur (tıklama); kapalıyken doğrusal (sürükleme).
    pub(super) fn move_bar(&self, b: &Bar, v: f32, ms: i64, ease: bool) -> Result<()> {
        let v = v.clamp(0.0, 1.0);
        // Kompozitör süren animasyonun anlık değerini vermez: yeni animasyon
        // eski sabit değerden başlayıp geri sıçramasın diye ilk kare (0)
        // ekranda şu an görünen değer olarak açıkça verilir.
        let mut tw = b.tw.get();
        let from = tw.retarget(v, ms as f32, ease);
        b.tw.set(tw);
        let fw = (b.w * v).max(0.01);
        let f0 = (b.w * from).max(0.01);
        let lin = self.comp.CreateLinearEasingFunction()?;
        let ease: CompositionEasingFunction = if ease { self.glide_ease()?.cast()? } else { lin.cast()? };
        let a = self.comp.CreateVector2KeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(0.0, v2(f0, b.th), &lin)?;
        a.InsertKeyFrameWithEasingFunction(1.0, v2(fw, b.th), &ease)?;
        a.SetDuration(ts(ms))?;
        b.geom.StartAnimation(h!("Size"), &a)?;
        if let Some((k, r, _)) = &b.knob {
            let a = self.comp.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(0.0, b.x0 + f0 - r, &lin)?;
            a.InsertKeyFrameWithEasingFunction(1.0, b.x0 + fw - r, &ease)?;
            a.SetDuration(ts(ms))?;
            k.StartAnimation(h!("Offset.X"), &a)?;
        }
        Ok(())
    }

    /// Hızlı başlayıp yumuşakça duran eğri.
    pub(super) fn glide_ease(&self) -> Result<CubicBezierEasingFunction> {
        let ((x1, y1), (x2, y2)) = carlui_ui::motion::GLIDE_CURVE;
        self.comp.CreateCubicBezierEasingFunction(v2(x1, y1), v2(x2, y2))
    }
}
