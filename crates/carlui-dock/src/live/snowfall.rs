//! Ekranın tamamına yağan ince kar ve arada alt kenardan geçen kar küreme
//! aracı. Kar tanelerinin hepsi kompozisyon animasyonudur: bir kez kurulur,
//! sonra karelerde hiç işlemci harcamaz.

use super::rng::Rng;
use std::time::Instant;
use carlui_ui::{
    gfx::Gfx,
    glass::{v2, v3},
};
use windows::{
    core::*,
    Foundation::{
        Numerics::{Matrix3x2, Vector3},
        TimeSpan,
    },
    Win32::Graphics::Direct2D::{Common::*, *},
    UI::Composition::*,
};

fn ts(ms: f32) -> TimeSpan {
    TimeSpan { Duration: (ms.max(1.0) * 10_000.0) as i64 }
}

fn col(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

/// Monitör genişliğine ve şiddete göre tane sayısı.
pub fn flake_count(level: f32, w: f32, s: f32) -> usize {
    let per = 70.0 + 190.0 * level.clamp(0.0, 1.0);
    ((per * w / (1920.0 * s.max(0.5))) as usize).clamp(24, 480)
}

/// Yumuşak kenarlı beyaz nokta.
unsafe fn draw_dot(dc: &ID2D1DeviceContext) -> Result<()> {
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: col(255, 255, 255, 1.0) },
        D2D1_GRADIENT_STOP { position: 0.55, color: col(255, 255, 255, 0.85) },
        D2D1_GRADIENT_STOP { position: 1.0, color: col(240, 246, 255, 0.0) },
    ];
    let rt: &ID2D1RenderTarget = dc;
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: pt(8.0, 8.0), gradientOriginOffset: pt(0.0, 0.0), radiusX: 8.0, radiusY: 8.0 };
    let b = dc.CreateRadialGradientBrush(&props, None, &coll)?;
    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(8.0, 8.0), radiusX: 8.0, radiusY: 8.0 }, &b);
    Ok(())
}

/// Birkaç küçük kristalin yapıştığı topak (yakındaki iri, gerçek kar tanesi).
unsafe fn draw_clump(dc: &ID2D1DeviceContext) -> Result<()> {
    let rt: &ID2D1RenderTarget = dc;
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: col(255, 255, 255, 1.0) },
        D2D1_GRADIENT_STOP { position: 0.7, color: col(246, 250, 255, 0.9) },
        D2D1_GRADIENT_STOP { position: 1.0, color: col(230, 238, 250, 0.0) },
    ];
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    for (x, y, r) in [(8.0, 8.5, 5.2), (5.0, 6.5, 3.6), (11.2, 6.2, 3.4), (10.0, 11.4, 3.2), (5.6, 11.0, 2.8)] {
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: pt(x, y), gradientOriginOffset: pt(-0.6, -0.8), radiusX: r, radiusY: r };
        let b = dc.CreateRadialGradientBrush(&props, None, &coll)?;
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(x, y), radiusX: r, radiusY: r }, &b);
    }
    Ok(())
}

/// Altı kollu kar kristali (24×24).
unsafe fn draw_crystal(dc: &ID2D1DeviceContext) -> Result<()> {
    let line = dc.CreateSolidColorBrush(&col(255, 255, 255, 0.95), None)?;
    let glow = dc.CreateSolidColorBrush(&col(235, 244, 255, 0.35), None)?;
    let (cx, cy) = (12.0f32, 12.0f32);
    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 6.0, radiusY: 6.0 }, &glow);
    for k in 0..6 {
        let a = k as f32 * std::f32::consts::PI / 3.0;
        let (dx, dy) = (a.cos(), a.sin());
        dc.DrawLine(pt(cx, cy), pt(cx + dx * 10.5, cy + dy * 10.5), &line, 1.5, None);
        // Kolun ortasında iki küçük dal.
        for side in [-1.0f32, 1.0] {
            let b = a + side * 0.75;
            let (bx, by) = (cx + dx * 6.0, cy + dy * 6.0);
            dc.DrawLine(pt(bx, by), pt(bx + b.cos() * 3.4, by + b.sin() * 3.4), &line, 1.1, None);
        }
    }
    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 1.8, radiusY: 1.8 }, &line);
    Ok(())
}

/// Bir rüzgâr katmanı: içindeki taneler birlikte yavaşça yana savrulur,
/// ara sıra esinti gelir. `amp` piksel.
fn wind(comp: &Compositor, parent: &VisualCollection, amp: f32, ms: f32, rng: &mut Rng) -> Result<ContainerVisual> {
    let c = comp.CreateContainerVisual()?;
    let ease = comp.CreateCubicBezierEasingFunction(windows::Foundation::Numerics::Vector2 { X: 0.45, Y: 0.0 }, windows::Foundation::Numerics::Vector2 { X: 0.55, Y: 1.0 })?;
    let a = comp.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrameWithEasingFunction(0.0, 0.0, &ease)?;
    a.InsertKeyFrameWithEasingFunction(0.18, amp * rng.range(0.2, 0.4), &ease)?;
    a.InsertKeyFrameWithEasingFunction(0.32, amp, &ease)?; // esinti
    a.InsertKeyFrameWithEasingFunction(0.55, amp * rng.range(0.1, 0.3), &ease)?;
    a.InsertKeyFrameWithEasingFunction(0.78, -amp * 0.35, &ease)?;
    a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
    a.SetDuration(ts(ms))?;
    a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    c.StartAnimation(h!("Offset.X"), &a)?;
    parent.InsertAtTop(&c)?;
    Ok(c)
}

/// Yağan kar katmanı.
pub struct Snowfall {
    parent: ContainerVisual,
    root: ContainerVisual,
    pub level: f32,
}

impl Snowfall {
    /// `w`×`h` alanına `level` şiddetinde kar yağdırır; katman `parent`'ın en altına girer.
    /// Uzaktaki küçük taneler yavaş ve soluk, yakındaki iri topak ve
    /// kristaller hızlı, parlak ve dönerek düşer; katmanlar ara sıra esintiyle savrulur.
    pub fn new(gfx: &Gfx, parent: &ContainerVisual, w: f32, h: f32, s: f32, level: f32, rng: &mut Rng) -> Result<Self> {
        let comp = &gfx.comp;
        let root = comp.CreateContainerVisual()?;
        let brush = |size: f32, f: unsafe fn(&ID2D1DeviceContext) -> Result<()>| -> Result<CompositionSurfaceBrush> {
            let surf = gfx.surface(size, size, |dc| unsafe { f(dc) })?;
            let b = comp.CreateSurfaceBrushWithSurface(&surf)?;
            b.SetStretch(CompositionStretch::Fill)?;
            Ok(b)
        };
        let dot = brush(16.0, draw_dot)?;
        let clump = brush(16.0, draw_clump)?;
        let crystal = brush(24.0, draw_crystal)?;
        let lin = comp.CreateLinearEasingFunction()?;
        let kids = root.Children()?;
        let gust = 26.0 + 40.0 * level.clamp(0.0, 1.0);
        let far = wind(comp, &kids, gust * 0.5 * s, rng.range(16000.0, 22000.0), rng)?;
        let near = wind(comp, &kids, gust * s, rng.range(11000.0, 15000.0), rng)?;
        let (far_kids, near_kids) = (far.Children()?, near.Children()?);
        let top = -14.0 * s;
        let len = h + 28.0 * s;
        for _ in 0..flake_count(level, w, s) {
            // Küçük taneler ağır ve soluk düşer; büyükler daha hızlı ve parlak.
            let big = rng.f();
            let kind = if big > 0.82 && rng.f() < 0.45 {
                2
            } else if big > 0.4 {
                1
            } else {
                0
            };
            let d = match kind {
                2 => (6.5 + 4.0 * big) * s,
                1 => (3.2 + 4.6 * big * big) * s,
                _ => (1.8 + 2.2 * big) * s,
            };
            let speed = (24.0 + 52.0 * big + rng.range(-6.0, 6.0)) * s;
            let dur = len / speed * 1000.0;
            let dx = rng.range(-0.04, 0.12) * len;
            let x0 = rng.range(-0.15 * w, 1.08 * w);
            let p0 = rng.f().clamp(0.002, 0.998);
            let at = |p: f32| Vector3 { X: x0 + dx * p, Y: top + len * p, Z: 0.0 };

            let outer = comp.CreateContainerVisual()?;
            let fall = comp.CreateVector3KeyFrameAnimation()?;
            // Rastgele evreden başla: tabana in, tepeye sıçra, evreye dön.
            fall.InsertKeyFrameWithEasingFunction(0.0, at(p0), &lin)?;
            fall.InsertKeyFrameWithEasingFunction(1.0 - p0, at(1.0), &lin)?;
            fall.InsertKeyFrameWithEasingFunction((1.0 - p0 + 0.0004).min(0.9999), at(0.0), &lin)?;
            fall.InsertKeyFrameWithEasingFunction(1.0, at(p0), &lin)?;
            fall.SetDuration(ts(dur))?;
            fall.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            outer.SetOffset(at(p0))?;
            outer.StartAnimation(h!("Offset"), &fall)?;

            let flake = comp.CreateSpriteVisual()?;
            flake.SetBrush(match kind {
                2 => &crystal,
                1 => &clump,
                _ => &dot,
            })?;
            flake.SetSize(v2(d, d))?;
            let alpha = if kind == 0 { 0.45 + 0.3 * big } else { 0.75 + 0.25 * big };
            flake.SetOpacity((alpha + rng.range(0.0, 0.1)).min(1.0))?;
            // Sağa sola salınım: iri taneler daha geniş ve yavaş salınır.
            let amp = rng.range(3.0, 7.0) * s * (1.0 + big);
            let sway = comp.CreateScalarKeyFrameAnimation()?;
            let ease = comp.CreateCubicBezierEasingFunction(windows::Foundation::Numerics::Vector2 { X: 0.37, Y: 0.0 }, windows::Foundation::Numerics::Vector2 { X: 0.63, Y: 1.0 })?;
            sway.InsertKeyFrame(0.0, -amp)?;
            sway.InsertKeyFrameWithEasingFunction(1.0, amp, &ease)?;
            sway.SetDuration(ts(rng.range(1600.0, 3800.0) * (0.8 + 0.6 * big)))?;
            sway.SetDelayTime(ts(rng.range(0.0, 2000.0)))?;
            sway.SetDirection(AnimationDirection::Alternate)?;
            sway.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            flake.StartAnimation(h!("Offset.X"), &sway)?;
            if kind > 0 {
                // Dönerek düşer.
                flake.SetCenterPoint(Vector3 { X: d / 2.0, Y: d / 2.0, Z: 0.0 })?;
                let spin = comp.CreateScalarKeyFrameAnimation()?;
                let start = rng.range(0.0, 360.0);
                let dir = if rng.f() < 0.5 { -1.0 } else { 1.0 };
                spin.InsertKeyFrame(0.0, start)?;
                spin.InsertKeyFrameWithEasingFunction(1.0, start + dir * 360.0, &lin)?;
                spin.SetDuration(ts(rng.range(3500.0, 9000.0)))?;
                spin.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                flake.StartAnimation(h!("RotationAngleInDegrees"), &spin)?;
            }
            outer.Children()?.InsertAtTop(&flake)?;
            if big < 0.45 {
                far_kids.InsertAtTop(&outer)?;
            } else {
                near_kids.InsertAtTop(&outer)?;
            }
        }
        // Yavaşça belirsin.
        let fade = comp.CreateScalarKeyFrameAnimation()?;
        fade.InsertKeyFrame(0.0, 0.0)?;
        fade.InsertKeyFrame(1.0, 1.0)?;
        fade.SetDuration(ts(2500.0))?;
        root.SetOpacity(1.0)?;
        root.StartAnimation(h!("Opacity"), &fade)?;
        parent.Children()?.InsertAtBottom(&root)?;
        Ok(Self { parent: parent.clone(), root, level })
    }
}

impl Drop for Snowfall {
    fn drop(&mut self) {
        if let Ok(kids) = self.parent.Children() {
            let _ = kids.Remove(&self.root);
        }
    }
}

/// Küreme aracının tasarım boyutu (ölçek 1'de).
pub const PLOW_W: f32 = 100.0;
pub const PLOW_H: f32 = 46.0;
/// Bıçağın ön ucu (araç bitmap'inde x).
pub const PLOW_BLADE: f32 = 24.0;
/// Hız (ölçek 1'de piksel/sn).
const PLOW_SPEED: f32 = 115.0;

/// Sola giden sarı kar küreme aracı; önünde kar yığını.
unsafe fn draw_plow(dc: &ID2D1DeviceContext, s: f32) -> Result<()> {
    let mut m = Matrix3x2::default();
    dc.GetTransform(&mut m);
    dc.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: m.M31, M32: m.M32 });
    let solid = |c: D2D1_COLOR_F| dc.CreateSolidColorBrush(&c, None);
    let rr = |l: f32, t: f32, r: f32, b: f32, k: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b }, radiusX: k, radiusY: k };
    let f = dc.GetFactory()?;

    // Bıçağın önünde itilen kar.
    let pile = f.CreatePathGeometry()?;
    let sink = pile.Open()?;
    sink.BeginFigure(pt(0.0, 46.0), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(6.0, 40.0), point2: pt(10.0, 24.0), point3: pt(17.0, 14.0) });
    sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(20.0, 10.0), point2: pt(24.0, 10.0), point3: pt(26.0, 13.0) });
    sink.AddLine(pt(26.0, 46.0));
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: col(255, 255, 255, 1.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(206, 218, 238, 1.0) }];
    let rt: &ID2D1RenderTarget = dc;
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let snow = dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(8.0, 12.0), endPoint: pt(20.0, 46.0) }, None, &coll)?;

    // Paletler ve tekerler.
    dc.FillRoundedRectangle(&rr(36.0, 33.0, 97.0, 46.0, 6.5), &solid(col(44, 44, 54, 1.0))?);
    let wheel = solid(col(178, 182, 192, 1.0))?;
    let hub = solid(col(60, 62, 72, 1.0))?;
    for x in [45.0, 59.0, 73.0, 87.0] {
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(x, 39.5), radiusX: 4.6, radiusY: 4.6 }, &wheel);
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(x, 39.5), radiusX: 1.6, radiusY: 1.6 }, &hub);
    }
    // Gövde, kabin, cam, tepe lambası.
    let yellow = solid(col(250, 196, 38, 1.0))?;
    let dark_yellow = solid(col(214, 150, 20, 1.0))?;
    dc.FillRoundedRectangle(&rr(36.0, 21.0, 97.0, 34.0, 3.0), &yellow);
    dc.FillRectangle(&D2D_RECT_F { left: 36.0, top: 31.0, right: 97.0, bottom: 34.0 }, &dark_yellow);
    dc.FillRoundedRectangle(&rr(50.0, 4.0, 85.0, 23.0, 3.0), &yellow);
    dc.FillRoundedRectangle(&rr(54.0, 8.0, 81.0, 19.0, 1.5), &solid(col(150, 206, 242, 1.0))?);
    dc.FillRectangle(&D2D_RECT_F { left: 56.0, top: 9.0, right: 62.0, bottom: 11.0 }, &solid(col(230, 246, 255, 0.9))?);
    dc.FillRoundedRectangle(&rr(64.0, 0.5, 71.0, 4.5, 1.5), &solid(col(255, 120, 40, 1.0))?);
    // Kol ve bıçak.
    dc.FillRectangle(&D2D_RECT_F { left: 29.0, top: 27.0, right: 37.0, bottom: 31.0 }, &solid(col(70, 72, 82, 1.0))?);
    dc.FillRoundedRectangle(&rr(24.0, 13.0, 30.0, 44.0, 1.5), &solid(col(150, 156, 168, 1.0))?);
    dc.FillRectangle(&D2D_RECT_F { left: 28.0, top: 14.0, right: 30.0, bottom: 43.0 }, &solid(col(108, 114, 126, 1.0))?);
    dc.FillGeometry(&pile, &snow, None);
    Ok(())
}

/// Alt kenardan geçen küreme aracı.
///
/// Araç kompozisyon animasyonuyla değil, her karede `SetOffset` ile
/// yerleşir: temizlenen kar da aynı karede aynı x'ten hesaplanır ve ikisi aynı
/// commit'te ekrana çıkar. Eskiden araç DWM'nin saatiyle, temizlik ise
/// toplanan (0,25 sn'de kesilen) `dt` ile ilerlerdi; kare döngüsü takılınca ya
/// da animasyon bir commit geç başlayınca kar aracın önünden kaybolur ya da
/// araç karın içinden geçerdi (Win11'de daha sık).
pub struct Plow {
    parent: ContainerVisual,
    vis: SpriteVisual,
    x_from: f32,
    x_to: f32,
    y: f32,
    run: f32,
    /// İlk karenin anı (araç ilk çizildiği karede tam başlangıçtadır).
    start: Option<Instant>,
    /// Önceki karede temizlenen aralığın sağ ucu (atlanan karede boşluk kalmasın).
    rear: f32,
    /// Süre doldu ve yolun kalanı bir kez temizlendi.
    ended: bool,
    /// Önündeki pencerelerin altında kalan kısmı kesen kırpma.
    clip: InsetClip,
    /// Son verilen (sol, sağ) kırpma payı; değişmedikçe yeniden yazılmaz.
    inset: (f32, f32),
    pw: f32,
    s: f32,
}

/// `[x0, x1]` aralığından örtülen parçalar çıkınca kalan en uzun görünür
/// parça. Araç tek sprite olduğundan yalnız bir parçası gösterilebilir.
pub fn visible_part(x0: f32, x1: f32, covers: &[(f32, f32)]) -> Option<(f32, f32)> {
    let mut parts = vec![(x0, x1)];
    for &(c0, c1) in covers {
        if c1 <= c0 {
            continue;
        }
        parts = parts
            .into_iter()
            .flat_map(|(a, b)| {
                if c1 <= a || c0 >= b {
                    vec![(a, b)]
                } else {
                    [(a, c0.min(b)), (c1.max(a), b)].into_iter().filter(|p| p.1 > p.0).collect()
                }
            })
            .collect();
    }
    parts
        .into_iter()
        .filter(|p| p.1 - p.0 > 0.5)
        .max_by(|p, q| (p.1 - p.0).total_cmp(&(q.1 - q.0)))
}

/// Küreme aracının `t` saniyedeki x'i (tek saat: araç ve temizlik aynı değerden).
fn plow_x(x_from: f32, x_to: f32, run: f32, t: f32) -> f32 {
    x_from + (x_to - x_from) * (t / run).clamp(0.0, 1.0)
}

impl Plow {
    /// Sağdan girip sola çıkar; `w`, `h` katmanın boyutu.
    pub fn new(gfx: &Gfx, parent: &ContainerVisual, w: f32, h: f32, s: f32) -> Result<Self> {
        let (pw, ph) = ((PLOW_W * s).ceil(), (PLOW_H * s).ceil());
        let surf = gfx.surface(pw, ph, |dc| unsafe { draw_plow(dc, s) })?;
        let brush = gfx.comp.CreateSurfaceBrushWithSurface(&surf)?;
        let vis = gfx.comp.CreateSpriteVisual()?;
        vis.SetBrush(&brush)?;
        vis.SetSize(v2(pw, ph))?;
        let (x_from, x_to) = (w + 8.0 * s, -pw - 8.0 * s);
        let y = h - ph;
        let run = (x_from - x_to) / (PLOW_SPEED * s);
        vis.SetOffset(v3(x_from, y))?;
        let clip = gfx.comp.CreateInsetClip()?;
        vis.SetClip(&clip)?;
        parent.Children()?.InsertAtTop(&vis)?;
        Ok(Self {
            parent: parent.clone(),
            vis,
            x_from,
            x_to,
            y,
            run,
            start: None,
            rear: f32::MIN,
            ended: false,
            clip,
            inset: (0.0, 0.0),
            pw,
            s,
        })
    }

    /// Yolun henüz temizlenmemiş kısmı (katman-x): ekranın solundan bıçağın
    /// en son geçtiği yerin arkasına dek. Araç hiç yürümediyse yolun tamamı.
    pub fn rest(&self) -> (f32, f32) {
        let to = if self.rear == f32::MIN { self.x_from + (PLOW_W + 30.0) * self.s } else { self.rear };
        (self.x_to, to)
    }

    /// Aracı `now` anındaki yerine koyar; bıçağın arkasında temizlenmesi
    /// gereken katman-x aralığını verir. Bitti ise `None`.
    ///
    /// Kareler bir süre gelmezse (dock duraklayınca, takılınca) süre araç
    /// yoldayken dolabilir: o zaman son kare yolun kalanını birden temizler,
    /// birikinti yarıda kesik kalmaz.
    ///
    /// `covers` katman-x cinsinden önündeki pencerelerin kapladığı aralıklar:
    /// aracın o kısmı kırpılır, araç pencerelerin arkasından geçiyormuş gibi
    /// görünür (tam ekran bir yayının ya da Discord'un üstünde çıkmaz).
    pub fn advance(&mut self, now: Instant, covers: &[(f32, f32)]) -> Result<Option<(f32, f32)>> {
        let start = *self.start.get_or_insert(now);
        let t = now.saturating_duration_since(start).as_secs_f32();
        if t >= self.run {
            if std::mem::replace(&mut self.ended, true) {
                return Ok(None);
            }
            self.vis.SetOffset(v3(self.x_to, self.y))?;
            return Ok(Some(self.rest()));
        }
        let x = plow_x(self.x_from, self.x_to, self.run, t);
        self.vis.SetOffset(v3(x, self.y))?;
        self.clip_to(x, covers)?;
        let blade = x + PLOW_BLADE * self.s;
        let rear = blade + (PLOW_W - PLOW_BLADE + 30.0) * self.s;
        let to = rear.max(self.rear);
        self.rear = rear;
        Ok(Some((blade, to)))
    }

    /// `x`'teki aracın pencerelerin altında kalan kısmını kırpar.
    fn clip_to(&mut self, x: f32, covers: &[(f32, f32)]) -> Result<()> {
        let inset = match visible_part(x, x + self.pw, covers) {
            Some((a, b)) => ((a - x).max(0.0), (x + self.pw - b).max(0.0)),
            None => (self.pw, 0.0),
        };
        if inset != self.inset {
            self.inset = inset;
            self.clip.SetLeftInset(inset.0)?;
            self.clip.SetRightInset(inset.1)?;
        }
        Ok(())
    }

    /// Aracı en üste alır: sonradan kurulan kar katmanları onu örtmesin.
    pub fn raise(&self) -> Result<()> {
        let kids = self.parent.Children()?;
        kids.Remove(&self.vis)?;
        kids.InsertAtTop(&self.vis)
    }
}

impl Drop for Plow {
    fn drop(&mut self) {
        if let Ok(kids) = self.parent.Children() {
            let _ = kids.Remove(&self.vis);
        }
    }
}

/// Taşınan pencereden dökülen kar: kısa ömürlü, kompozisyonla düşen parçacıklar.
pub struct Spill {
    parent: ContainerVisual,
    brush: Option<CompositionSurfaceBrush>,
    bursts: Vec<(ContainerVisual, std::time::Instant)>,
}

/// Parçacığın en uzun ömrü (ms).
const SPILL_MS: f32 = 1700.0;
/// Dökülmenin (aşağı akış) en uzun ömrü (ms).
const POUR_MS: f32 = 1700.0;
/// Yerçekimi (ölçek 1'de px/s²): tane hızlanarak düşer.
const GRAVITY: f32 = 2400.0;

/// `dist` piksel düşüşün süresi (ms): durgun başlayan, yerçekimiyle hızlanan tane.
pub fn fall_ms(dist: f32, s: f32) -> f32 {
    ((2.0 * dist.max(0.0) / (GRAVITY * s.max(0.5))).sqrt() * 1000.0).clamp(180.0, POUR_MS - 300.0)
}

/// Serbest düşüş eğrisi (y = t², ease-in quad yaklaşımı).
fn gravity_ease(comp: &Compositor) -> Result<CubicBezierEasingFunction> {
    comp.CreateCubicBezierEasingFunction(windows::Foundation::Numerics::Vector2 { X: 0.11, Y: 0.0 }, windows::Foundation::Numerics::Vector2 { X: 0.5, Y: 0.0 })
}

impl Spill {
    pub fn new(parent: &ContainerVisual) -> Self {
        Self { parent: parent.clone(), brush: None, bursts: Vec::new() }
    }

    /// `[x0, x1]` aralığında, `y` kenarından (`h`: kar kalınlığı) `frac` oranında
    /// kar döker; `dx`: pencerenin gittiği yön (parçalar geride kalır).
    /// `floor(x)`: taneler o x'te, altlarındaki yüzeyin karının üstüne iner.
    #[allow(clippy::too_many_arguments)]
    pub fn burst(&mut self, gfx: &Gfx, x0: f32, x1: f32, y: f32, h: f32, frac: f32, dx: f32, s: f32, rng: &mut Rng, floor: &dyn Fn(f32) -> f32) -> Result<()> {
        let w = (x1 - x0).max(0.0);
        let n = ((w / (9.0 * s)) * frac.clamp(0.0, 1.0) * 2.2).clamp(3.0, 70.0) as usize;
        if w < 4.0 || h < 0.5 {
            return Ok(());
        }
        let comp = &gfx.comp;
        if self.brush.is_none() {
            let dot = gfx.surface(16.0, 16.0, |dc| unsafe { draw_dot(dc) })?;
            let b = comp.CreateSurfaceBrushWithSurface(&dot)?;
            b.SetStretch(CompositionStretch::Fill)?;
            self.brush = Some(b);
        }
        let brush = self.brush.clone().unwrap();
        let root = comp.CreateContainerVisual()?;
        let fall = gravity_ease(comp)?;
        let lin = comp.CreateLinearEasingFunction()?;
        // Pencere hızla giderse parçalar geride kalır (ters yöne savrulur).
        let back = -(dx.clamp(-80.0, 80.0)) * 0.6;
        let kids = root.Children()?;
        let mut longest = 0.0f32;
        for _ in 0..n {
            let x = rng.range(x0, x1);
            let y0 = y - rng.range(0.0, h.max(1.0));
            let d = rng.range(2.2, 5.5) * s;
            let x_end = x + back * s + rng.range(-14.0, 14.0) * s;
            // Altındaki yüzeye kadar düşer; hava direnci biraz yavaşlatır.
            let y_end = floor(x_end) - rng.range(0.0, 3.0 * s);
            let drop = (y_end - y0).max(6.0 * s);
            let ms = (fall_ms(drop, s) * rng.range(1.0, 1.25)).min(SPILL_MS);
            longest = longest.max(ms);
            let v = comp.CreateSpriteVisual()?;
            v.SetBrush(&brush)?;
            v.SetSize(v2(d, d))?;
            v.SetOffset(v3(x - d / 2.0, y0 - d / 2.0))?;
            let mv = comp.CreateVector3KeyFrameAnimation()?;
            mv.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: x_end - d / 2.0, Y: y0 + drop - d / 2.0, Z: 0.0 }, &fall)?;
            mv.SetDuration(ts(ms))?;
            v.StartAnimation(h!("Offset"), &mv)?;
            // Düşerken görünür, yüzeye değince karışır.
            let op = comp.CreateScalarKeyFrameAnimation()?;
            op.InsertKeyFrameWithEasingFunction(0.0, 0.95, &lin)?;
            op.InsertKeyFrameWithEasingFunction(0.88, 0.9, &lin)?;
            op.InsertKeyFrameWithEasingFunction(1.0, 0.0, &lin)?;
            op.SetDuration(ts(ms))?;
            v.StartAnimation(h!("Opacity"), &op)?;
            kids.InsertAtTop(&v)?;
        }
        self.parent.Children()?.InsertAtTop(&root)?;
        self.bursts.push((root, std::time::Instant::now() + std::time::Duration::from_millis(longest as u64 + 50)));
        Ok(())
    }

    /// Küçültülen/kapanan pencerenin karı dümdüz aşağı, `floor(x)` ile verilen
    /// alttaki yüzeyin karının üstüne dökülür: yerçekimiyle hızlanan taneler.
    #[allow(clippy::too_many_arguments)]
    pub fn pour(&mut self, gfx: &Gfx, x0: f32, x1: f32, y: f32, amount: f32, s: f32, rng: &mut Rng, floor: &dyn Fn(f32) -> f32) -> Result<()> {
        let w = (x1 - x0).max(0.0);
        if w < 4.0 {
            return Ok(());
        }
        let n = (amount.sqrt() * 0.9).clamp(12.0, 90.0) as usize;
        let comp = &gfx.comp;
        if self.brush.is_none() {
            let dot = gfx.surface(16.0, 16.0, |dc| unsafe { draw_dot(dc) })?;
            let b = comp.CreateSurfaceBrushWithSurface(&dot)?;
            b.SetStretch(CompositionStretch::Fill)?;
            self.brush = Some(b);
        }
        let brush = self.brush.clone().unwrap();
        let root = comp.CreateContainerVisual()?;
        let fall = gravity_ease(comp)?;
        let lin = comp.CreateLinearEasingFunction()?;
        let kids = root.Children()?;
        let mut longest = 0.0f32;
        for _ in 0..n {
            let x = rng.range(x0, x1);
            let y0 = y - rng.range(0.0, 6.0 * s);
            let d = rng.range(2.0, 6.0) * s;
            // Dümdüz düşer; yalnızca hafifçe savrulur.
            let x_end = x + rng.range(-8.0, 8.0) * s;
            let y_end = floor(x_end) - rng.range(0.0, 4.0 * s);
            let dist = (y_end - y0).max(6.0 * s);
            let ms = (fall_ms(dist, s) * rng.range(1.0, 1.2)).min(POUR_MS);
            let delay = rng.range(0.0, 260.0);
            longest = longest.max(ms + delay);
            let v = comp.CreateSpriteVisual()?;
            v.SetBrush(&brush)?;
            v.SetSize(v2(d, d))?;
            v.SetOffset(v3(x - d / 2.0, y0 - d / 2.0))?;
            v.SetOpacity(0.0)?;
            let mv = comp.CreateVector3KeyFrameAnimation()?;
            mv.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: x_end - d / 2.0, Y: y0 + dist - d / 2.0, Z: 0.0 }, &fall)?;
            mv.SetDuration(ts(ms))?;
            mv.SetDelayTime(ts(delay))?;
            mv.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            v.StartAnimation(h!("Offset"), &mv)?;
            let op = comp.CreateScalarKeyFrameAnimation()?;
            op.InsertKeyFrameWithEasingFunction(0.0, 0.95, &lin)?;
            op.InsertKeyFrameWithEasingFunction(0.85, 0.9, &lin)?;
            op.InsertKeyFrameWithEasingFunction(1.0, 0.0, &lin)?;
            op.SetDuration(ts(ms))?;
            op.SetDelayTime(ts(delay))?;
            v.StartAnimation(h!("Opacity"), &op)?;
            kids.InsertAtTop(&v)?;
        }
        self.parent.Children()?.InsertAtTop(&root)?;
        self.bursts.push((root, std::time::Instant::now() + std::time::Duration::from_millis(longest as u64)));
        Ok(())
    }

    /// Ömrü dolan parçacıkları kaldırır.
    pub fn sweep(&mut self) {
        let parent = &self.parent;
        self.bursts.retain(|(r, t)| {
            let alive = std::time::Instant::now() < *t + std::time::Duration::from_millis(100);
            if !alive {
                if let Ok(k) = parent.Children() {
                    let _ = k.Remove(r);
                }
            }
            alive
        });
    }

    pub fn busy(&self) -> bool {
        !self.bursts.is_empty()
    }
}

impl Drop for Spill {
    fn drop(&mut self) {
        if let Ok(k) = self.parent.Children() {
            for (r, _) in &self.bursts {
                let _ = k.Remove(r);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arac_pencerenin_arkasinda_kalir() {
        assert_eq!(visible_part(0.0, 100.0, &[]), Some((0.0, 100.0)));
        // Sağ yarısı örtülü.
        assert_eq!(visible_part(0.0, 100.0, &[(50.0, 300.0)]), Some((0.0, 50.0)));
        // Tamamı örtülü (tam ekran pencere).
        assert_eq!(visible_part(0.0, 100.0, &[(-10.0, 2000.0)]), None);
        // Ortası örtülü: uzun olan parça.
        assert_eq!(visible_part(0.0, 100.0, &[(20.0, 40.0)]), Some((40.0, 100.0)));
        // Değmeyen ve boş örtüler bir şey değiştirmez.
        assert_eq!(visible_part(0.0, 100.0, &[(200.0, 300.0), (60.0, 60.0)]), Some((0.0, 100.0)));
    }

    #[test]
    fn tane_sayisi_sinirli() {
        assert!(flake_count(0.15, 1920.0, 1.0) < flake_count(1.0, 1920.0, 1.0));
        assert_eq!(flake_count(1.0, 100_000.0, 1.0), 480);
        assert_eq!(flake_count(0.0, 10.0, 2.0), 24);
        assert!(flake_count(f32::NAN, 1920.0, 1.0) >= 24);
        // 1920 genişlikte, 0.8 şiddette ekran dolusu kar.
        assert!(flake_count(0.8, 1920.0, 1.0) >= 200);
    }

    #[test]
    fn kureme_araci_gercek_zamanla_ilerler() {
        // Araç ve temizlik aynı fonksiyondan: uçlarda sınırlı, ortada doğrusal.
        assert_eq!(plow_x(1000.0, 0.0, 10.0, 0.0), 1000.0);
        assert_eq!(plow_x(1000.0, 0.0, 10.0, 5.0), 500.0);
        assert_eq!(plow_x(1000.0, 0.0, 10.0, 99.0), 0.0);
        assert_eq!(plow_x(1000.0, 0.0, 10.0, -1.0), 1000.0);
    }
}
