//! Bu modül medya ekolayzırının üç çubuğunu gerçek sese bağlıyor: çubuk
//! boyları kalıcı bir özellik kümesindeki bas/orta/tiz seviyelerini (`B0..B2`)
//! izleyen compositor ifadeleridir; seviyeler `meter` iş parçacığından gelir.
//! Ses dinlenemiyorsa (`Live` = 0) aynı ifade, hiç durmayan bir saatle eski
//! ezbere zıplamayı çizer. Panel yeniden kurulunca çubuklar sıçramaz.

use super::*;

/// Ezbere zıplamanın saati ve her çubuğun bu sürede yaptığı zıplama sayısı
/// (~545, 667, 600 ms'de bir).
const CLOCK_MS: i64 = 6000;
const HOPS: [u32; 3] = [11, 9, 10];
/// Seviye geçişi: iletiler ~33 ms'de bir gelir, arası yumuşar.
const EASE_MS: i64 = 60;

pub(super) fn clock(comp: &Compositor) -> Result<CompositionPropertySet> {
    let set = comp.CreatePropertySet()?;
    set.InsertScalar(h!("Phase"), 0.0)?;
    set.InsertScalar(h!("Live"), 0.0)?;
    for k in ["B0", "B1", "B2"] {
        set.InsertScalar(&HSTRING::from(k), 0.0)?;
    }
    let tick = comp.CreateScalarKeyFrameAnimation()?;
    let lin = comp.CreateLinearEasingFunction()?;
    tick.InsertKeyFrameWithEasingFunction(0.0, 0.0, &lin)?;
    tick.InsertKeyFrameWithEasingFunction(1.0, 1.0, &lin)?;
    tick.SetDuration(ts(CLOCK_MS))?;
    tick.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    set.StartAnimation(h!("Phase"), &tick)?;
    Ok(set)
}

/// `i`. çubuğun boy ifadesi; `lo` sessizdeki boyu.
pub(super) fn bar_expr(i: usize, lo: f32) -> String {
    let span = 1.0 - lo;
    format!(
        "c.Live * ({lo} + {span} * c.B{i}) + (1 - c.Live) * ({lo} + {span} * (0.5 - 0.5 * Cos(c.Phase * {} * 6.2831853)))",
        HOPS[i]
    )
}

impl Island {
    /// Ses ölçerden gelen seviyeler; `live` false ise ezbere animasyona dönülür.
    pub fn eq_levels(&self, v: [f32; 3], live: bool) {
        let go = || -> Result<()> {
            self.eq_fx.InsertScalar(h!("Live"), if live { 1.0 } else { 0.0 })?;
            for (i, x) in v.iter().enumerate() {
                let a = self.comp.CreateScalarKeyFrameAnimation()?;
                a.InsertKeyFrame(1.0, x.clamp(0.0, 1.0))?;
                a.SetDuration(ts(EASE_MS))?;
                self.eq_fx.StartAnimation(&HSTRING::from(format!("B{i}")), &a)?;
            }
            Ok(())
        };
        let _ = go();
    }
}
