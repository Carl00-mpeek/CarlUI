//! Kar ve ıslaklığın Direct2D çizimi.

use super::*;

pub(super) fn col(c: C, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.0 as f32 / 255.0, g: c.1 as f32 / 255.0, b: c.2 as f32 / 255.0, a }
}

pub(super) fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

/// Sabit karışım: aynı sütun her çizimde aynı kararı versin (titreme yok).
pub(super) fn hash(a: u32, b: u32) -> u32 {
    let mut x = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^ (x >> 12)
}

pub(super) unsafe fn linear(dc: &ID2D1DeviceContext, y0: f32, y1: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) -> Result<ID2D1LinearGradientBrush> {
    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: c0 }, D2D1_GRADIENT_STOP { position: 1.0, color: c1 }];
    let rt: &ID2D1RenderTarget = dc;
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, y0), endPoint: pt(0.0, y1) };
    dc.CreateLinearGradientBrush(&props, None, &coll)
}

/// Yağmur ışığının bitmap'i: yatay, yumuşak beyaz parıltı.
pub(super) unsafe fn draw_glint(dc: &ID2D1DeviceContext) -> Result<()> {
    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: col((255, 255, 255), 0.95) }, D2D1_GRADIENT_STOP { position: 1.0, color: col((235, 245, 255), 0.0) }];
    let rt: &ID2D1RenderTarget = dc;
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: pt(32.0, 4.0), gradientOriginOffset: pt(0.0, 0.0), radiusX: 32.0, radiusY: 4.0 };
    let b = dc.CreateRadialGradientBrush(&props, None, &coll)?;
    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(32.0, 4.0), radiusX: 32.0, radiusY: 4.0 }, &b);
    Ok(())
}

/// Öndeki pencerelerin karın üstüne bindiği kısmı siler: kar onların arkasında
/// kalır (kenar görünür kaldıkça kar bütünüyle kaybolmaz).
pub(super) unsafe fn erase(dc: &ID2D1DeviceContext, l: &Ledge, ha: i32) -> Result<()> {
    if l.edge.hide.is_empty() {
        return Ok(());
    }
    let (ox, oy) = (l.edge.x0, l.edge.y - ha);
    let clear = dc.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
    dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
    for &(a, t, b, bt) in &l.edge.hide {
        dc.FillRectangle(&D2D_RECT_F { left: (a - ox) as f32, top: (t - oy) as f32, right: (b - ox) as f32, bottom: (bt - oy) as f32 }, &clear);
    }
    dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
    Ok(())
}

/// Bir yüzeyin karını ve ıslaklığını çizer. Kenar `ha` yüksekliğindedir.
pub(super) unsafe fn paint(dc: &ID2D1DeviceContext, l: &Ledge, ha: f32, hb: f32, s: f32, sheen: f32) -> Result<()> {
    let x0 = l.edge.x0 as f32;
    let max = max_height(1.0, s);
    let seed = l.edge.key as u32;
    // Köşe yayı: yuvarlak köşede kar tabanı yaya oturur, yay yüzeyin altına
    // fazla indiği uçta kar hiç çizilmez (saydam köşenin üstünde asılı kalmasın).
    let arc = Corner::new(l.edge.x0 as f32, l.edge.x1 as f32, l.edge.radius as f32);
    let deep = arc.inset((hb - 2.0 * s).clamp(0.0, 5.0 * s));
    let flat = arc.inset(0.5 * s);
    // Islaklık: kenarda ince parlak çizgi, altında sönen ıslak şerit, birkaç boncuk.
    if sheen > 0.0 {
        let line = dc.CreateSolidColorBrush(&col((235, 245, 255), 0.45 * sheen), None)?;
        let wet = linear(dc, ha + 0.8 * s, ha + hb, col((200, 220, 245), 0.18 * sheen), col((200, 220, 245), 0.0))?;
        let bead = dc.CreateSolidColorBrush(&col((225, 238, 255), 0.55 * sheen), None)?;
        let spark = dc.CreateSolidColorBrush(&col((255, 255, 255), 0.8 * sheen), None)?;
        for &(a, b) in &l.edge.spans {
            let Some((a, b)) = arc.clip(a as f32, b as f32, flat) else { continue };
            let (a, b) = (a - x0, b - x0);
            dc.FillRectangle(&D2D_RECT_F { left: a, top: ha - 0.5 * s, right: b, bottom: ha + 0.8 * s }, &line);
            dc.FillRectangle(&D2D_RECT_F { left: a, top: ha + 0.8 * s, right: b, bottom: ha + hb }, &wet);
            let step = 26.0 * s;
            let mut k = (a / step).ceil() as i32;
            while (k as f32) * step < b - 4.0 * s {
                let hsh = hash(seed, k as u32);
                if hsh.is_multiple_of(3) {
                    let x = k as f32 * step + (hsh >> 8) as f32 % step * 0.5;
                    let y = ha + 1.6 * s + ((hsh >> 16) % 3) as f32 * 0.6 * s;
                    let r = (1.0 + ((hsh >> 20) % 3) as f32 * 0.3) * s;
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(x, y), radiusX: r, radiusY: r * 1.15 }, &bead);
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(x - 0.3 * r, y - 0.35 * r), radiusX: 0.35 * r, radiusY: 0.35 * r }, &spark);
                }
                k += 1;
            }
        }
    }
    if l.bare() {
        return Ok(());
    }
    // Kar: sütun tepelerinden geçen dolu şekil, beyazdan buz mavisine.
    let f = dc.GetFactory()?;
    let fill = linear(dc, ha - max, ha, col((247, 250, 254), 0.97), col((216, 226, 241), 0.95))?;
    // Tanecikler: buz mavisi gölgeli ve beyaz noktalar, karı pürüzlü gösterir.
    let grain_dark = dc.CreateSolidColorBrush(&col((190, 205, 228), 0.55), None)?;
    let grain_lite = dc.CreateSolidColorBrush(&col((255, 255, 255), 0.9), None)?;
    let shade = linear(dc, ha, ha + 3.0 * s, col((20, 30, 50), 0.2), col((20, 30, 50), 0.0))?;
    let glitter = dc.CreateSolidColorBrush(&col((255, 255, 255), 1.0), None)?;
    for &(a, b) in &l.edge.spans {
        let Some((sa, sb)) = arc.clip(a as f32, b as f32, deep) else { continue };
        // Kar tabanı: düz kenarda `ha`, köşede yay boyunca aşağı.
        let base = |x: f32| ha + 0.5 * s + arc.drop(x);
        // Aralıkta ortalama kalınlık: altındaki gölge onunla koyulaşır.
        let mut sum = 0.0;
        let mut n = 0.0;
        let g = f.CreatePathGeometry()?;
        let sink = g.Open()?;
        sink.BeginFigure(pt(sa - x0, base(sa)), D2D1_FIGURE_BEGIN_FILLED);
        let mut x = sa;
        loop {
            let h = l.height_at(x);
            sum += h;
            n += 1.0;
            // Tepede küçük topaklar: kar düz değil, pütürlü.
            let bump = if h > 0.3 * s { ((hash(seed ^ 0x9e37, (x / (2.0 * s)) as u32) % 100) as f32 / 100.0 - 0.4) * 1.3 * s * (h / (3.0 * s)).min(1.0) } else { 0.0 };
            sink.AddLine(pt(x - x0, base(x) - (h + bump).max(0.0)));
            if x >= sb {
                break;
            }
            x = (x + l.col_w * 0.5).min(sb);
        }
        // Alt kenar yay boyunca geri döner (düz kısımda tek çizgi yeter).
        sink.AddLine(pt(sb - x0, base(sb)));
        let mut x = sb;
        while x > sa {
            x = (x - l.col_w * 0.5).max(sa);
            if arc.drop(x) > 0.0 || x <= sa {
                sink.AddLine(pt(x - x0, base(x)));
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        let avg = sum / n;
        if avg < 0.05 {
            continue;
        }
        shade.SetOpacity((avg / (3.0 * s)).min(1.0));
        if let Some((fa, fb)) = arc.clip(sa, sb, flat) {
            dc.FillRectangle(&D2D_RECT_F { left: fa - x0, top: ha + 0.5 * s, right: fb - x0, bottom: ha + 3.5 * s }, &shade);
        }
        dc.FillGeometry(&g, &fill, None);
        // Tanecikler ve seyrek ışıltılar.
        for i in 0..l.h.len() {
            let cx = l.col_x(i);
            let hi = l.h[i];
            if cx >= sa && cx <= sb && hi > 1.2 * s {
                for k in 0..3u32 {
                    let r = hash(seed.wrapping_add(k * 7919), i as u32);
                    let gx = cx - x0 + ((r % 100) as f32 / 100.0 - 0.5) * l.col_w;
                    let gy = base(cx) - hi * ((r >> 8) % 100) as f32 / 100.0;
                    let gr = (0.35 + ((r >> 16) % 46) as f32 / 100.0) * s;
                    let b = if (r >> 24).is_multiple_of(3) { &grain_dark } else { &grain_lite };
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(gx, gy.max(base(cx) - hi + gr)), radiusX: gr, radiusY: gr }, b);
                }
            }
            if cx < sa + 2.0 * s || cx > sb - 2.0 * s || hi < 2.0 * s || !hash(seed, i as u32).is_multiple_of(9) {
                continue;
            }
            let y = base(cx) - l.h[i] + 1.2 * s;
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx - x0, y), radiusX: 0.7 * s, radiusY: 0.7 * s }, &glitter);
        }
    }
    Ok(())
}
