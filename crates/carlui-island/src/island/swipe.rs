//! Adayı kaydırarak kapatma hareketi.

use super::*;

impl Island {
    /// Buraya basılınca medya kartı kaydırılabilir mi? Küçük ve büyük medya
    /// kartında her yer; hub'da (üstüne gelince açılan büyük ada) yalnızca
    /// medya paneli, bildirim satırları kaymaz.
    pub fn swipe_zone(&self, x: i32, y: i32) -> bool {
        match self.view {
            View::Media | View::MediaFull => true,
            View::Hub => self.hub_media.is_some_and(|(top, bottom)| {
                let ly = y - self.top as i32;
                let lx = x - self.ox() as i32;
                lx >= 0 && lx < self.size.0 as i32 && ly >= top && ly < bottom
            }),
            _ => false,
        }
    }

    /// Medya kartı kaydırılırken içerik parmağı çekildiği eksende izler;
    /// uzaklaştıkça direnir, hafifçe küçülür ve solar. `(dx, dy)`: basılan
    /// yerden uzaklık (piksel); yalnızca baskın eksen kullanılır.
    pub fn swipe_drag(&self, dx: f32, dy: f32) {
        let max = 70.0 * self.s;
        let d = if dx.abs() >= dy.abs() { dx } else { dy };
        let off = d.signum() * max * (1.0 - (-d.abs() / max).exp());
        let frac = off.abs() / max;
        if dx.abs() >= dy.abs() {
            self.swipe_set(off, 0.0);
        } else {
            self.swipe_set(0.0, off);
        }
        self.center_content();
        let _ = self.glass.content.StopAnimation(h!("Opacity"));
        let _ = self.glass.content.SetOpacity(1.0 - 0.35 * frac);
        let _ = self.glass.content.StopAnimation(h!("Scale"));
        let k = 1.0 - 0.06 * frac;
        let _ = self.glass.content.SetScale(Vector3 { X: k, Y: k, Z: 1.0 });
    }

    /// Bırakıldı, kaynak değişiyor: kart çekildiği yöne (`dir`: x, y; biri
    /// ±1) kayarak küçülür ve söner. Yeni kart gelince (`set_view`) aynı
    /// taraftan yükselerek girer; gelmezse yerine döner.
    pub fn swipe_out(&mut self, dir: (f32, f32)) {
        self.swipe_in = dir;
        let (w, h) = self.size;
        let ease_in = (0.5, 0.0, 0.9, 0.6);
        let _ = self.swipe_key("Dx", dir.0 * w * 0.45, 200, ease_in);
        let _ = self.swipe_key("Dy", dir.1 * h * 0.6, 200, ease_in);
        self.center_content();
        let _ = self.content_scale(0.86, 200, ease_in);
        let _ = self.motion.fade(&self.glass.content, h!("Opacity"), 0.0, 170, 20);
        unsafe {
            SetTimer(self.hwnd, TIMER_SWIPE, 800, None);
        }
    }

    /// Kart yerine döner (kısa sürükleme, tek kaynak ya da yeni kart gelmedi).
    pub fn swipe_back(&mut self) {
        self.swipe_in = (0.0, 0.0);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_SWIPE);
        }
        let back = (0.2, 0.0, 0.0, 1.0);
        let _ = self.swipe_key("Dx", 0.0, 300, back);
        let _ = self.swipe_key("Dy", 0.0, 300, back);
        let _ = self.content_scale(1.0, 300, back);
        let _ = self.motion.fade(&self.glass.content, h!("Opacity"), 1.0, 160, 0);
    }

    /// Yeni kaynağın kartı kurulduysa: eskinin gittiği taraftan yükselerek,
    /// küçükten büyüyerek gelir (biraz esneyerek yerine oturur).
    pub(super) fn swipe_land(&mut self) {
        if self.swipe_in == (0.0, 0.0) {
            return;
        }
        let dir = std::mem::replace(&mut self.swipe_in, (0.0, 0.0));
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_SWIPE);
        }
        let (w, h) = self.size;
        self.swipe_set(dir.0 * w * 0.35, dir.1 * h * 0.5);
        self.center_content();
        let _ = self.glass.content.StopAnimation(h!("Scale"));
        let _ = self.glass.content.SetScale(Vector3 { X: 0.9, Y: 0.9, Z: 1.0 });
        let _ = self.glass.content.StopAnimation(h!("Opacity"));
        let _ = self.glass.content.SetOpacity(0.0);
        // Hafif taşıp geri oturan bir eğri: yay gibi yerine yerleşir.
        let settle = (0.25, 1.0, 0.35, 1.08);
        let _ = self.swipe_key("Dx", 0.0, 380, settle);
        let _ = self.swipe_key("Dy", 0.0, 380, settle);
        let _ = self.content_scale(1.0, 380, settle);
        let _ = self.motion.fade(&self.glass.content, h!("Opacity"), 1.0, 220, 30);
    }

    /// Kaymayı animasyonsuz ayarlar (sürerken durdurur).
    pub(super) fn swipe_set(&self, dx: f32, dy: f32) {
        let _ = self.swipe.StopAnimation(h!("Dx"));
        let _ = self.swipe.StopAnimation(h!("Dy"));
        let _ = self.swipe.InsertScalar(h!("Dx"), dx);
        let _ = self.swipe.InsertScalar(h!("Dy"), dy);
    }

    /// Küçülme kartın ortasına göre olsun (çentikte taşan kısım hariç).
    pub(super) fn center_content(&self) {
        let (w, h) = self.size;
        let gw = self.glass.root.Size().map(|s| s.X).unwrap_or(w);
        let _ = self.glass.content.SetCenterPoint(Vector3 { X: gw / 2.0, Y: self.lift + h / 2.0, Z: 0.0 });
    }

    /// Kaydırma kaymasını verilen eğriyle `to`ya götürür.
    pub(super) fn swipe_key(&self, prop: &str, to: f32, ms: i64, e: (f32, f32, f32, f32)) -> Result<()> {
        let a = self.comp.CreateScalarKeyFrameAnimation()?;
        let ease = self.comp.CreateCubicBezierEasingFunction(v2(e.0, e.1), v2(e.2, e.3))?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
        a.SetDuration(ts(ms.max(1)))?;
        self.swipe.StartAnimation(&HSTRING::from(prop), &a)
    }

    /// Kart içeriğinin ölçeğini verilen eğriyle `k`ya götürür.
    pub(super) fn content_scale(&self, k: f32, ms: i64, e: (f32, f32, f32, f32)) -> Result<()> {
        let a = self.comp.CreateVector3KeyFrameAnimation()?;
        let ease = self.comp.CreateCubicBezierEasingFunction(v2(e.0, e.1), v2(e.2, e.3))?;
        a.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: k, Y: k, Z: 1.0 }, &ease)?;
        a.SetDuration(ts(ms.max(1)))?;
        self.glass.content.StartAnimation(h!("Scale"), &a)
    }
}
