//! Bu modül medya ekolayzırının yedi çubuğunu gerçek sese bağlıyor: çubuk
//! boyları kalıcı bir özellik kümesindeki bant seviyelerini izleyen compositor
//! ifadeleridir; seviyeler `meter` iş parçacığından gelir. Yedi seviye iki
//! `Vector4` özelliğinde (`Lo` = bant 0-3, `Hi` = bant 4-6) tutulur: her iletide
//! yedi değil iki animasyon kurulur.
//! Ses dinlenemiyorsa (`Live` = 0) aynı ifade, hiç durmayan bir saatle eski
//! ezbere zıplamayı çizer. Panel yeniden kurulunca çubuklar sıçramaz.

use super::*;
use crate::meter::BANDS;
use windows::Foundation::Numerics::Vector4;

/// Ezbere zıplamanın saati ve her çubuğun bu sürede yaptığı zıplama sayısı.
const CLOCK_MS: i64 = 6000;
const HOPS: [u32; BANDS] = [10, 8, 11, 9, 12, 13, 15];
/// Seviye geçişi: iletiler her ekran karesinde gelir; kaçan bir kare
/// sıçrama yapmasın diye geçiş biraz daha uzun ve doğrusal.
const EASE_MS: i64 = 20;
/// Bandın özelliği ve bileşeni.
const SLOT: [&str; BANDS] = ["Lo.X", "Lo.Y", "Lo.Z", "Lo.W", "Hi.X", "Hi.Y", "Hi.Z"];

fn v4(x: f32, y: f32, z: f32, w: f32) -> Vector4 {
    Vector4 { X: x, Y: y, Z: z, W: w }
}

pub(super) fn clock(comp: &Compositor) -> Result<CompositionPropertySet> {
    let set = comp.CreatePropertySet()?;
    set.InsertScalar(h!("Phase"), 0.0)?;
    set.InsertScalar(h!("Live"), 0.0)?;
    set.InsertVector4(h!("Lo"), v4(0.0, 0.0, 0.0, 0.0))?;
    set.InsertVector4(h!("Hi"), v4(0.0, 0.0, 0.0, 0.0))?;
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
        "c.Live * ({lo} + {span} * c.{}) + (1 - c.Live) * ({lo} + {span} * (0.5 - 0.5 * Cos(c.Phase * {} * 6.2831853)))",
        SLOT[i], HOPS[i]
    )
}

impl Island {
    /// Ses ölçerden gelen seviyeler; `live` false ise ezbere animasyona dönülür.
    pub fn eq_levels(&self, v: [f32; BANDS], live: bool) {
        let go = || -> Result<()> {
            self.eq_fx.InsertScalar(h!("Live"), if live { 1.0 } else { 0.0 })?;
            let v = v.map(|x| x.clamp(0.0, 1.0));
            let lin = self.comp.CreateLinearEasingFunction()?;
            for (name, to) in [(h!("Lo"), v4(v[0], v[1], v[2], v[3])), (h!("Hi"), v4(v[4], v[5], v[6], 0.0))] {
                let a = self.comp.CreateVector4KeyFrameAnimation()?;
                a.InsertKeyFrameWithEasingFunction(1.0, to, &lin)?;
                a.SetDuration(ts(EASE_MS))?;
                self.eq_fx.StartAnimation(name, &a)?;
            }
            Ok(())
        };
        let _ = go();
    }
}
