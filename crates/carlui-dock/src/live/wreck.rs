//! Yıkılan kardan adam: toplar dağılıp yere çöker, havuç sallanarak düşer,
//! dal kollar savrulup karın içine saplanır. Hepsi bir kez kurulan
//! kompozisyon animasyonudur (karelerde işlemci harcamaz); süre dolunca
//! görseller kaldırılır.

use super::{rng::Rng, snowball::Man};
use carlui_ui::{
    gfx::Gfx,
    glass::{v2, v3},
};
use std::time::{Duration, Instant};
use windows::{
    core::*,
    Foundation::{
        Numerics::Vector3,
        TimeSpan,
    },
    Win32::Graphics::Direct2D::{Common::*, *},
    UI::Composition::*,
};

/// Efektin toplam süresi (sn); her animasyon bu süreye yayılır.
const LIFE: f32 = 4.6;

/// Yay üzerinde `t` (0..1) anındaki nokta: düz çizgi artı `peak` kadar yukarı kavis.
pub fn arc_point(t: f32, a: (f32, f32), b: (f32, f32), peak: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t - 4.0 * peak * t * (1.0 - t))
}

fn ts(sec: f32) -> TimeSpan {
    TimeSpan { Duration: (sec.max(0.001) * 10_000_000.0) as i64 }
}

fn col(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

fn v3f(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

pub struct Wreck {
    parent: ContainerVisual,
    root: ContainerVisual,
    until: Instant,
}

/// Anahtar kareli animasyon kurucusu (doğrusal geçişler, süre `LIFE`).
struct Keys<'a> {
    comp: &'a Compositor,
    lin: LinearEasingFunction,
}

impl Keys<'_> {
    fn vec(&self, v: &Visual, prop: &HSTRING, keys: &[(f32, Vector3)]) -> Result<()> {
        let a = self.comp.CreateVector3KeyFrameAnimation()?;
        for &(t, k) in keys {
            a.InsertKeyFrameWithEasingFunction((t / LIFE).clamp(0.0, 1.0), k, &self.lin)?;
        }
        a.SetDuration(ts(LIFE))?;
        v.StartAnimation(prop, &a)
    }

    fn scalar(&self, v: &Visual, prop: &HSTRING, keys: &[(f32, f32)]) -> Result<()> {
        let a = self.comp.CreateScalarKeyFrameAnimation()?;
        for &(t, k) in keys {
            a.InsertKeyFrameWithEasingFunction((t / LIFE).clamp(0.0, 1.0), k, &self.lin)?;
        }
        a.SetDuration(ts(LIFE))?;
        v.StartAnimation(prop, &a)
    }

    /// `t0..t1` arasında `a`'dan `b`'ye yay çizen konum anahtarları (`off`: sol üst payı).
    fn arc(&self, out: &mut Vec<(f32, Vector3)>, t0: f32, t1: f32, a: (f32, f32), b: (f32, f32), peak: f32, off: (f32, f32)) {
        const N: usize = 12;
        for i in 0..=N {
            let u = i as f32 / N as f32;
            let (x, y) = arc_point(u, a, b, peak);
            out.push((t0 + (t1 - t0) * u, v3f(x - off.0, y - off.1)));
        }
    }

    /// Görünürlük: `t_in`'de belirir (0 ise baştan görünür), `fade..fade+0.6` söner.
    fn fade(&self, v: &Visual, t_in: f32, fade: f32) -> Result<()> {
        let mut k = Vec::with_capacity(5);
        if t_in > 0.02 {
            k.push((0.0, 0.0));
            k.push((t_in - 0.01, 0.0));
        }
        k.push((t_in, 1.0));
        k.push((fade, 1.0));
        k.push((fade + 0.6, 0.0));
        self.scalar(v, h!("Opacity"), &k)
    }
}

/// Dal kol görseli: kök (pad, h/2)'de, +x yönünde uzanır.
unsafe fn draw_arm(dc: &ID2D1DeviceContext, len: f32, b: f32, w: f32, pad: f32, h: f32) -> Result<()> {
    let wood = dc.CreateSolidColorBrush(&col(96, 66, 40, 1.0), None)?;
    let y = h / 2.0;
    dc.DrawLine(pt(pad, y), pt(pad + len, y), &wood, w, None);
    let k = pad + 0.72 * len;
    dc.DrawLine(pt(k, y), pt(k + 0.12 * b, y - 0.45 * b), &wood, w * 0.75, None);
    dc.DrawLine(pt(pad + len, y), pt(pad + len + 0.35 * b, y - 0.1 * b), &wood, w * 0.7, None);
    Ok(())
}

/// Havuç: taban solda, uç sağda.
unsafe fn draw_carrot(dc: &ID2D1DeviceContext, len: f32, h: f32, s: f32) -> Result<()> {
    let f = dc.GetFactory()?;
    let g = f.CreatePathGeometry()?;
    let sink = g.Open()?;
    sink.BeginFigure(pt(0.0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLine(pt(len, h / 2.0));
    sink.AddLine(pt(0.0, h));
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    dc.FillGeometry(&g, &dc.CreateSolidColorBrush(&col(240, 128, 36, 1.0), None)?, None);
    // Havucun boğumları.
    let line = dc.CreateSolidColorBrush(&col(196, 92, 20, 0.8), None)?;
    for k in [0.25f32, 0.5] {
        let x = len * k;
        let half = h / 2.0 * (1.0 - k);
        dc.DrawLine(pt(x, h / 2.0 - half * 0.7), pt(x + 0.05 * len, h / 2.0 - half * 0.1), &line, (0.5 * s).max(0.6), None);
    }
    Ok(())
}

impl Wreck {
    /// `m`: yıkılan adam; `sink`: adamın kara gömülme payı; `span`: zeminin x aralığı;
    /// `ground(x)`: o x'te karın yüzeyi. Koordinatlar ekran koordinatıdır.
    #[allow(clippy::too_many_arguments)]
    pub fn new(gfx: &Gfx, parent: &ContainerVisual, ball: &CompositionSurfaceBrush, m: &Man, origin: (f32, f32), sink: f32, span: (f32, f32), ground: &dyn Fn(f32) -> f32, s: f32) -> Result<Self> {
        let comp = &gfx.comp;
        let root = comp.CreateContainerVisual()?;
        root.SetOffset(v3(-origin.0, -origin.1))?;
        parent.Children()?.InsertAtTop(&root)?;
        let w = Self { parent: parent.clone(), root, until: Instant::now() + Duration::from_secs_f32(LIFE + 0.2) };
        let keys = Keys { comp, lin: comp.CreateLinearEasingFunction()? };
        let mut rng = Rng::from_time();
        let cs = m.centers().map(|(x, y)| (x, y + sink));
        let [a, b, c] = m.rs;
        let dir = if rng.f() < 0.5 { -1.0f32 } else { 1.0 };
        let clampx = |x: f32, r: f32| x.clamp(span.0 + r, (span.1 - r).max(span.0 + r));

        // Kollar en altta: toplar üstlerine düşer.
        for side in [-1.0f32, 1.0] {
            w.arm(gfx, &keys, &mut rng, side, cs[1], b, &clampx, ground, s)?;
        }
        // Alt top yerinde çöker.
        w.ball(&keys, &mut rng, ball, cs[0], cs[0], a, 0.0, 0.0, 0.0, 0.0, 2.6, ground)?;
        // Gövde bir yana, baş öbür yana devrilir.
        let to1 = clampx(cs[1].0 + dir * rng.range(1.2, 1.8) * a, b);
        let land1 = (to1, ground(to1) - 0.55 * b);
        let (peak1, spin1) = (b * rng.range(0.4, 0.8), dir * rng.range(60.0, 140.0));
        w.ball(&keys, &mut rng, ball, cs[1], land1, b, peak1, 0.04, 0.55, spin1, 2.9, ground)?;
        let to2 = clampx(cs[2].0 - dir * rng.range(1.6, 2.6) * b, c);
        let land2 = (to2, ground(to2) - 0.6 * c);
        let (peak2, spin2) = (c * rng.range(1.2, 2.0) + 4.0 * s, -dir * rng.range(120.0, 260.0));
        w.ball(&keys, &mut rng, ball, cs[2], land2, c, peak2, 0.08, 0.75, spin2, 3.1, ground)?;
        // Havuç zıplar, sallanır, karın üstüne düşer.
        w.carrot(gfx, &keys, &mut rng, cs[2], c, dir, &clampx, ground, s)?;
        Ok(w)
    }

    pub fn done(&self, now: Instant) -> bool {
        now >= self.until
    }

    /// Düşen top: `from`'dan `to`'ya yay çizer (`t0..t1`), yerde yuvarlanıp yayvanlaşır,
    /// çarptığı yerden kırıntılar saçar; `fade`'de erir.
    #[allow(clippy::too_many_arguments)]
    fn ball(&self, keys: &Keys, rng: &mut Rng, brush: &CompositionSurfaceBrush, from: (f32, f32), to: (f32, f32), r: f32, peak: f32, t0: f32, t1: f32, roll: f32, fade: f32, ground: &dyn Fn(f32) -> f32) -> Result<()> {
        let comp = keys.comp;
        let d = 2.0 * r;
        // Dış kap: konum ve tabandan yayvanlaşma; iç görsel: kendi merkezinde dönme.
        let outer = comp.CreateContainerVisual()?;
        outer.SetSize(v2(d, d))?;
        outer.SetCenterPoint(v3f(r, d))?;
        outer.SetOffset(v3(from.0 - r, from.1 - r))?;
        let sp = comp.CreateSpriteVisual()?;
        sp.SetBrush(brush)?;
        sp.SetSize(v2(d, d))?;
        sp.SetCenterPoint(v3f(r, r))?;
        outer.Children()?.InsertAtTop(&sp)?;
        self.root.Children()?.InsertAtTop(&outer)?;
        let ov: Visual = outer.cast()?;
        let moved = t1 > t0;
        if moved {
            let mut k = vec![(0.0, v3f(from.0 - r, from.1 - r))];
            keys.arc(&mut k, t0, t1, from, to, peak, (r, r));
            let rest = (to.0 + roll.signum() * 0.35 * r, to.1);
            k.push((t1 + 0.4, v3f(rest.0 - r, rest.1 - r)));
            keys.vec(&ov, h!("Offset"), &k)?;
            let sv: Visual = sp.cast()?;
            keys.scalar(&sv, h!("RotationAngleInDegrees"), &[(0.0, 0.0), (t1, roll * 0.8), (t1 + 0.4, roll)])?;
        }
        let one = v3f(1.0, 1.0);
        let mut sc = vec![(0.0, one)];
        if t1 > 0.01 {
            sc.push((t1, one));
        }
        sc.push((t1 + 0.1, v3f(1.25, 0.72)));
        sc.push((t1 + 0.24, v3f(1.06, 0.9)));
        sc.push((fade, v3f(1.1, 0.86)));
        sc.push((fade + 0.6, v3f(1.5, 0.35)));
        keys.vec(&ov, h!("Scale"), &sc)?;
        keys.fade(&ov, 0.0, fade)?;
        // Çarpma kırıntıları.
        let n = if moved { 5 } else { 4 };
        for _ in 0..n {
            let cd = (r * rng.range(0.2, 0.34)).max(2.0);
            let hit = (to.0, to.1 + 0.5 * r);
            let x = hit.0 + rng.range(-2.4, 2.4) * r;
            let end = (x, ground(x) - 0.3 * cd);
            let v = comp.CreateSpriteVisual()?;
            v.SetBrush(brush)?;
            v.SetSize(v2(cd, cd))?;
            v.SetOffset(v3(hit.0 - cd / 2.0, hit.1 - cd / 2.0))?;
            self.root.Children()?.InsertAtTop(&v)?;
            let vv: Visual = v.cast()?;
            let mut k = vec![(0.0, v3f(hit.0 - cd / 2.0, hit.1 - cd / 2.0))];
            keys.arc(&mut k, t1, t1 + rng.range(0.3, 0.5), hit, end, rng.range(0.4, 1.1) * r, (cd / 2.0, cd / 2.0));
            keys.vec(&vv, h!("Offset"), &k)?;
            keys.fade(&vv, t1, (t1 + rng.range(0.7, 1.2)).min(LIFE - 0.7))?;
        }
        Ok(())
    }

    /// Havuç: baştan fırlar, havada sallanır, yere düşüp hafifçe seker.
    #[allow(clippy::too_many_arguments)]
    fn carrot(&self, gfx: &Gfx, keys: &Keys, rng: &mut Rng, head: (f32, f32), c: f32, dir: f32, clampx: &dyn Fn(f32, f32) -> f32, ground: &dyn Fn(f32) -> f32, s: f32) -> Result<()> {
        let comp = keys.comp;
        let len = (1.05 * c).max(4.0 * s);
        let hh = (0.28 * c).max(2.0 * s);
        let surf = gfx.surface(len.ceil(), hh.ceil(), |dc| unsafe { draw_carrot(dc, len, hh, s) })?;
        let brush = comp.CreateSurfaceBrushWithSurface(&surf)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        let v = comp.CreateSpriteVisual()?;
        v.SetBrush(&brush)?;
        v.SetSize(v2(len, hh))?;
        let piv = (len * 0.35, hh / 2.0);
        v.SetCenterPoint(v3f(piv.0, piv.1))?;
        let from = (head.0 + piv.0, head.1);
        v.SetOffset(v3(from.0 - piv.0, from.1 - piv.1))?;
        self.root.Children()?.InsertAtTop(&v)?;
        let vv: Visual = v.cast()?;
        let x = clampx(from.0 + dir * rng.range(2.0, 3.6) * c, len);
        let to = (x, ground(x) - 0.3 * hh);
        let mut k = vec![(0.0, v3f(from.0 - piv.0, from.1 - piv.1))];
        keys.arc(&mut k, 0.05, 0.85, from, to, rng.range(1.6, 2.6) * c + 8.0 * s, piv);
        // Küçük sekme.
        let hop = (to.0 + dir * 0.3 * c, to.1);
        k.push((0.95, v3f(hop.0 - piv.0, hop.1 - 0.3 * c - piv.1)));
        k.push((1.05, v3f(hop.0 + dir * 0.1 * c - piv.0, hop.1 - piv.1)));
        keys.vec(&vv, h!("Offset"), &k)?;
        // Havada sallanır, sonunda ucu hafif kara dönük yatar.
        let rest = if dir > 0.0 { 14.0 } else { 166.0 };
        let spin = dir * 360.0;
        let rot = [(0.0, 0.0), (0.15, 35.0), (0.3, -25.0), (0.45, 40.0 + spin * 0.3), (0.6, -15.0 + spin * 0.6), (0.75, 25.0 + spin * 0.85), (0.85, rest + spin - dir * 18.0), (0.95, rest + spin + dir * 10.0), (1.05, rest + spin)];
        keys.scalar(&vv, h!("RotationAngleInDegrees"), &rot)?;
        keys.fade(&vv, 0.0, 3.7)
    }

    /// Dal kol: omuzdan kopar, döne döne uçar, ucu karın içine saplanır.
    #[allow(clippy::too_many_arguments)]
    fn arm(&self, gfx: &Gfx, keys: &Keys, rng: &mut Rng, side: f32, mid: (f32, f32), b: f32, clampx: &dyn Fn(f32, f32) -> f32, ground: &dyn Fn(f32) -> f32, s: f32) -> Result<()> {
        let comp = keys.comp;
        let len = 1.54 * b;
        let aw = (0.13 * b).clamp(1.2 * s, 2.6 * s);
        let pad = 2.0 * s;
        let (wd, ht) = ((pad * 2.0 + len + 0.4 * b).ceil(), (1.1 * b + 2.0 * pad).ceil());
        let surf = gfx.surface(wd, ht, |dc| unsafe { draw_arm(dc, len, b, aw, pad, ht) })?;
        let brush = comp.CreateSurfaceBrushWithSurface(&surf)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        // Kökten başlar; son hâlde uç aşağıda, %30'u karın içinde.
        let start = (mid.0 + side * 0.6 * b, mid.1 - 0.1 * b);
        let a_end = 70f32.to_radians();
        let bx = clampx(start.0 + side * rng.range(1.0, 2.2) * b, 0.0);
        let tip_x = bx + side * len * a_end.cos();
        let gy = ground(tip_x);
        let end = (bx, gy + 0.3 * len - len * a_end.sin());
        // Kırpma kabı: alt kenarı karın yüzeyi, gömülen kısım görünmez.
        let left = start.0.min(end.0) - 2.0 * len - pad;
        let top = start.1.min(end.1) - 6.0 * b - 40.0 * s;
        let clip = comp.CreateContainerVisual()?;
        clip.SetOffset(v3(left, top))?;
        clip.SetSize(v2((start.0 - end.0).abs() + 4.0 * len + 2.0 * pad, (gy - top).max(1.0)))?;
        clip.SetClip(&comp.CreateInsetClip()?)?;
        self.root.Children()?.InsertAtTop(&clip)?;
        let v = comp.CreateSpriteVisual()?;
        v.SetBrush(&brush)?;
        v.SetSize(v2(wd, ht))?;
        let piv = (pad, ht / 2.0);
        v.SetCenterPoint(v3f(piv.0, piv.1))?;
        if side < 0.0 {
            v.SetScale(v3f(-1.0, 1.0))?;
        }
        let a0 = side * -29.0;
        v.SetRotationAngleInDegrees(a0)?;
        let off = (left + piv.0, top + piv.1);
        v.SetOffset(v3(start.0 - off.0, start.1 - off.1))?;
        clip.Children()?.InsertAtTop(&v)?;
        let vv: Visual = v.cast()?;
        let t1 = rng.range(0.6, 0.8);
        let mut k = vec![(0.0, v3f(start.0 - off.0, start.1 - off.1))];
        keys.arc(&mut k, 0.02, t1, start, end, rng.range(1.5, 3.0) * b, off);
        keys.vec(&vv, h!("Offset"), &k)?;
        let a1 = side * (70.0 + 360.0);
        keys.scalar(&vv, h!("RotationAngleInDegrees"), &[(0.0, a0), (0.02, a0), (t1, a1), (t1 + 0.08, a1 + side * 7.0), (t1 + 0.16, a1 - side * 3.0), (t1 + 0.24, a1)])?;
        keys.fade(&vv, 0.0, 3.9)?;
        // Saplandığı yerde küçük kar sıçraması.
        let tip = (tip_x, gy);
        for _ in 0..3 {
            let cd = (0.22 * b).max(2.0 * s);
            let x = tip.0 + rng.range(-1.2, 1.2) * b;
            let p = comp.CreateSpriteVisual()?;
            p.SetBrush(&comp.CreateColorBrushWithColor(windows::UI::Color { A: 245, R: 244, G: 248, B: 254 })?)?;
            p.SetSize(v2(cd, cd))?;
            p.SetOffset(v3(tip.0 - cd / 2.0, tip.1 - cd / 2.0))?;
            self.root.Children()?.InsertAtTop(&p)?;
            let pv: Visual = p.cast()?;
            let mut k = vec![(0.0, v3f(tip.0 - cd / 2.0, tip.1 - cd / 2.0))];
            keys.arc(&mut k, t1, t1 + 0.35, tip, (x, ground(x) - cd / 2.0), rng.range(0.4, 0.9) * b, (cd / 2.0, cd / 2.0));
            keys.vec(&pv, h!("Offset"), &k)?;
            keys.fade(&pv, t1, t1 + 0.6)?;
        }
        Ok(())
    }
}

impl Drop for Wreck {
    fn drop(&mut self) {
        if let Ok(k) = self.parent.Children() {
            let _ = k.Remove(&self.root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::arc_point;

    #[test]
    fn arc_ends_and_rises() {
        let (a, b) = ((0.0, 100.0), (40.0, 120.0));
        assert_eq!(arc_point(0.0, a, b, 30.0), a);
        assert_eq!(arc_point(1.0, a, b, 30.0), b);
        let (x, y) = arc_point(0.5, a, b, 30.0);
        assert!((x - 20.0).abs() < 1e-4);
        // Ortada düz çizginin (110) `peak` kadar üstünde.
        assert!((y - 80.0).abs() < 1e-4);
    }
}
