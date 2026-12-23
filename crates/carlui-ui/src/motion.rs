//! Spring tabanlı animasyon yardımcıları. Animasyonlar compositor'de çalışır;
//! burada yalnızca bir kez tanımlanıp başlatılırlar.

use carlui_core::theme::Theme;
use windows::{
    core::*,
    Foundation::{IReference, Numerics::Vector2, PropertyValue, TimeSpan},
    UI::Composition::*,
};

pub fn ts(ms: i64) -> TimeSpan {
    TimeSpan { Duration: ms * 10_000 }
}

/// Kaydırıcı kayması: hızlı başlayıp yumuşakça durur (cubic-bezier 0.2, 0, 0, 1).
pub const GLIDE_CURVE: ((f32, f32), (f32, f32)) = ((0.2, 0.0), (0.0, 1.0));

/// `GLIDE_CURVE`'ün `t` (0..1) anındaki ilerlemesi; kompozitörün eğrisiyle aynı.
pub fn glide_curve(t: f32) -> f32 {
    let ((x1, y1), (x2, y2)) = GLIDE_CURVE;
    let t = t.clamp(0.0, 1.0);
    let bez = |a: f32, b: f32, s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * b + s * s * s;
    // x(s) tekdüze artar: ikiye bölerek s bulunur.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if bez(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(y1, y2, (lo + hi) / 2.0)
}

/// Peş peşe yeniden hedeflenen kayma (sürüklenen kaydırıcı, değişen ses): ilk
/// anda en hızlıdır, yavaşlayarak durur. `GLIDE_CURVE` duraktan kalktığı için
/// her hedefte baştan başlayınca yerinde sayardı. Karşılığı 1-(1-t)³.
pub const FOLLOW_CURVE: ((f32, f32), (f32, f32)) = ((1.0 / 3.0, 1.0), (2.0 / 3.0, 1.0));
/// `FOLLOW_CURVE` süresi (ms).
pub const FOLLOW_MS: i64 = 240;

/// Kompozitörde süren bir geçişin UI tarafındaki kopyası. Kompozitör, süren
/// animasyonun anlık değerini UI'ya vermez; yeni animasyon eski sabit değerden
/// başlayıp geri sıçramasın diye anlık değer buradan hesaplanır ve yeni
/// animasyonun ilk karesi (0) olarak açıkça verilir.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: std::time::Instant,
    ms: f32,
    eased: bool,
    follow: bool,
}

impl Tween {
    /// Hareketsiz, `v`'de duran.
    pub fn still(v: f32) -> Self {
        Self { from: v, to: v, start: std::time::Instant::now(), ms: 0.0, eased: false, follow: false }
    }

    /// `from`'dan `to`'ya `ms` içinde (`eased`: `GLIDE_CURVE`, değilse doğrusal).
    pub fn new(from: f32, to: f32, ms: f32, eased: bool) -> Self {
        Self { from, to, start: std::time::Instant::now(), ms, eased, follow: false }
    }

    /// Şu anki değer.
    pub fn now(&self) -> f32 {
        let t = if self.ms <= 0.0 { 1.0 } else { (self.start.elapsed().as_secs_f32() * 1000.0 / self.ms).min(1.0) };
        let e = match (self.eased, self.follow) {
            (true, _) => glide_curve(t),
            (_, true) => 1.0 - (1.0 - t).powi(3),
            _ => t,
        };
        self.from + (self.to - self.from) * e
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// Kalan süre (ms); bittiyse 0.
    pub fn left_ms(&self) -> f32 {
        (self.ms - self.start.elapsed().as_secs_f32() * 1000.0).max(0.0)
    }

    pub fn eased(&self) -> bool {
        self.eased
    }

    /// Şu anki değerden `to`'ya yeni geçiş başlatır; başlangıç değerini döndürür.
    pub fn retarget(&mut self, to: f32, ms: f32, eased: bool) -> f32 {
        let from = self.now();
        *self = Self::new(from, to, ms, eased);
        from
    }

    /// `retarget` gibi, `FOLLOW_CURVE` ile.
    pub fn follow(&mut self, to: f32, ms: f32) -> f32 {
        let from = self.now();
        *self = Self { follow: true, ..Self::new(from, to, ms, false) };
        from
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kayma_egrisi() {
        assert!(glide_curve(0.0).abs() < 1e-3);
        assert!((glide_curve(1.0) - 1.0).abs() < 1e-3);
        // Hızlı başlar: yarı zamanda yolun çoğu gidilmiş olur; geri gitmez.
        assert!(glide_curve(0.5) > 0.8);
        let mut prev = 0.0;
        for i in 0..=20 {
            let v = glide_curve(i as f32 / 20.0);
            assert!(v + 1e-4 >= prev);
            prev = v;
        }
    }

    #[test]
    fn takip_hemen_hareket_eder() {
        let ((x1, y1), (x2, y2)) = FOLLOW_CURVE;
        let bez = |a: f32, b: f32, t: f32| 3.0 * (1.0 - t).powi(2) * t * a + 3.0 * (1.0 - t) * t * t * b + t.powi(3);
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            assert!((bez(x1, x2, t) - t).abs() < 1e-4);
            assert!((bez(y1, y2, t) - (1.0 - (1.0 - t).powi(3))).abs() < 1e-4);
        }
        let mut t = Tween::still(0.2);
        assert!((t.follow(0.9, 0.0) - 0.2).abs() < 1e-6);
        assert!((t.now() - 0.9).abs() < 1e-6 && !t.eased());
    }

    #[test]
    fn tween_yeniden_hedeflenir() {
        let mut t = Tween::still(0.3);
        assert!((t.now() - 0.3).abs() < 1e-6);
        let from = t.retarget(0.8, 0.0, false);
        assert!((from - 0.3).abs() < 1e-6);
        assert!((t.now() - 0.8).abs() < 1e-6);
        assert!((t.target() - 0.8).abs() < 1e-6);
    }
}

#[derive(Clone)]
pub struct Motion {
    pub comp: Compositor,
    /// Temadaki animasyon hızı çarpanı.
    pub speed: f32,
}

impl Motion {
    pub fn new(comp: &Compositor, theme: &Theme) -> Self {
        Self { comp: comp.clone(), speed: theme.anim_scale }
    }

    fn scaled(&self, ms: i64) -> i64 {
        ((ms as f32) * self.speed).round().max(1.0) as i64
    }

    /// Skaler spring. Vektör özellikler alt kanallardan ("Scale.X" gibi) sürülür,
    /// çünkü windows-rs vektör `IReference` üretmiyor.
    pub fn spring(&self, target: f32, damping: f32, period_ms: i64, delay_ms: i64) -> Result<SpringScalarNaturalMotionAnimation> {
        let a = self.comp.CreateSpringScalarAnimation()?;
        a.SetFinalValue(&PropertyValue::CreateSingle(target)?.cast::<IReference<f32>>()?)?;
        a.SetDampingRatio(damping)?;
        a.SetPeriod(ts(self.scaled(period_ms)))?;
        if delay_ms > 0 {
            a.SetDelayTime(ts(self.scaled(delay_ms)))?;
            a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        }
        Ok(a)
    }

    /// Hareket azaltılmışken (hız 0) spring yerine anında biten geçiş: 1 ms'lik
    /// periyotlu spring compositor'da kararsızlaşıp görseli bozabiliyor.
    fn motion(&self, target: f32, damping: f32, period_ms: i64, delay_ms: i64) -> Result<CompositionAnimation> {
        if self.speed <= 0.0 {
            let a = self.comp.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(1.0, target)?;
            a.SetDuration(ts(1))?;
            return a.cast();
        }
        self.spring(target, damping, period_ms, delay_ms)?.cast()
    }

    pub fn scale(&self, v: &impl Interface, scale: f32, damping: f32, period_ms: i64, delay_ms: i64) -> Result<()> {
        let obj: CompositionObject = v.cast()?;
        let a = self.motion(scale, damping, period_ms, delay_ms)?;
        obj.StartAnimation(h!("Scale.X"), &a)?;
        obj.StartAnimation(h!("Scale.Y"), &a)?;
        Ok(())
    }

    pub fn animate(&self, v: &impl Interface, prop: &HSTRING, target: f32, damping: f32, period_ms: i64, delay_ms: i64) -> Result<()> {
        let obj: CompositionObject = v.cast()?;
        obj.StartAnimation(prop, &self.motion(target, damping, period_ms, delay_ms)?)
    }

    /// Ölçeği anahtar karelerle iki eksende birlikte sürer: `frames` (0–1 arası
    /// an, değer). Yumuşak hızlanıp yavaşlar; süreler temadaki hızla çarpılır.
    /// Hareket azaltılmışken (hız 0) son değere hemen geçer.
    pub fn scale_keys(&self, v: &impl Interface, frames: &[(f32, f32)], ms: i64, delay_ms: i64) -> Result<()> {
        let obj: CompositionObject = v.cast()?;
        let a = self.comp.CreateScalarKeyFrameAnimation()?;
        if self.speed <= 0.0 {
            a.InsertKeyFrame(1.0, frames.last().map_or(1.0, |f| f.1))?;
            a.SetDuration(ts(1))?;
        } else {
            let ease = self.comp.CreateCubicBezierEasingFunction(Vector2 { X: 0.3, Y: 0.0 }, Vector2 { X: 0.2, Y: 1.0 })?;
            for &(at, val) in frames {
                a.InsertKeyFrameWithEasingFunction(at, val, &ease)?;
            }
            a.SetDuration(ts(self.scaled(ms)))?;
            if delay_ms > 0 {
                a.SetDelayTime(ts(self.scaled(delay_ms)))?;
            }
        }
        obj.StartAnimation(h!("Scale.X"), &a)?;
        obj.StartAnimation(h!("Scale.Y"), &a)
    }

    /// Doğrusal-yumuşak geçiş (opaklık gibi spring'in fazla olduğu yerler için).
    pub fn fade(&self, v: &impl Interface, prop: &HSTRING, to: f32, ms: i64, delay_ms: i64) -> Result<()> {
        let obj: CompositionObject = v.cast()?;
        let a = self.comp.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(ts(self.scaled(ms)))?;
        if delay_ms > 0 {
            a.SetDelayTime(ts(self.scaled(delay_ms)))?;
        }
        obj.StartAnimation(prop, &a)
    }
}
