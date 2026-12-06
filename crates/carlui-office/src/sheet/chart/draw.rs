//! Bu modül "grafiği çizelim: başlık, açıklama, eksenler, çubuklar, pasta"
//! sorununu çözüyor.

use super::*;

// ---------------------------------------------------------------- çizim

/// Okunaklı eksen adımı: (alt, üst, adım).
pub(super) fn ticks(lo: f64, hi: f64) -> (f64, f64, f64) {
    let (lo, hi) = (lo.min(0.0), hi.max(0.0));
    let (lo, hi) = if hi - lo < 1e-12 { (lo, lo + 1.0) } else { (lo, hi) };
    let raw = (hi - lo) / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let step = mag * if n <= 1.0 { 1.0 } else if n <= 2.0 { 2.0 } else if n <= 5.0 { 5.0 } else { 10.0 };
    ((lo / step + 1e-9).floor() * step, (hi / step - 1e-9).ceil() * step, step)
}

const INK: u32 = 0x595959;
const GRID: u32 = 0xD9D9D9;

pub fn paint<A: Clone>(p: &mut Painter<A>, box_: R, book: &Book, here: usize, ch: &Chart, zoom: f32) {
    let d = data(book, here, ch);
    p.round(box_, 3.0 * zoom, 0xFFFFFF, 1.0);
    p.outline(box_, 3.0 * zoom, GRID, 1.0);
    let z = zoom;
    let inner = R::new(box_.x + 10.0 * z, box_.y + 8.0 * z, box_.w - 20.0 * z, box_.h - 16.0 * z);
    if inner.w < 30.0 || inner.h < 30.0 {
        return;
    }
    unsafe {
        p.rt.PushAxisAlignedClip(&box_.d2d(), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let mut area = inner;
    // Başlık.
    let title = match &ch.title {
        Some(t) => t.clone(),
        None if d.series.len() == 1 => d.series[0].0.clone(),
        None => String::new(),
    };
    if !title.is_empty() {
        let h = 24.0 * z;
        p.text(&title, R::new(area.x, area.y, area.w, h), 14.0 * z, false, INK, 1.0, Align::Center);
        area.y += h + 4.0 * z;
        area.h -= h + 4.0 * z;
    }
    // Gösterge.
    let items: Vec<(String, u32)> = if ch.kind == Kind::Pie {
        d.cats.iter().enumerate().map(|(i, c)| (c.clone(), PALETTE[i % PALETTE.len()])).collect()
    } else if d.series.len() > 1 {
        d.series.iter().map(|s| (s.0.clone(), s.2)).collect()
    } else {
        Vec::new()
    };
    if !items.is_empty() {
        let fs = 11.0 * z;
        let lh = 18.0 * z;
        let widths: Vec<f32> = items.iter().map(|(s, _)| 14.0 * z + p.fonts.width(s, fs, false) + 12.0 * z).collect();
        let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
        let mut w = 0.0;
        for (i, iw) in widths.iter().enumerate() {
            if w + iw > area.w && !lines.last().unwrap().is_empty() {
                lines.push(Vec::new());
                w = 0.0;
            }
            lines.last_mut().unwrap().push(i);
            w += iw;
        }
        let lines: Vec<_> = lines.into_iter().take(3).collect();
        let total = lines.len() as f32 * lh;
        let mut y = area.bottom() - total;
        for line in &lines {
            let lw: f32 = line.iter().map(|i| widths[*i]).sum::<f32>() - 12.0 * z;
            let mut x = area.x + (area.w - lw).max(0.0) / 2.0;
            for i in line {
                let (s, c) = &items[*i];
                let sq = 8.0 * z;
                if ch.kind == Kind::Line {
                    p.fill(R::new(x, y + lh / 2.0 - 1.0 * z, sq + 2.0 * z, 2.2 * z), *c, 1.0);
                } else {
                    p.fill(R::new(x, y + (lh - sq) / 2.0, sq, sq), *c, 1.0);
                }
                p.text(s, R::new(x + 14.0 * z, y, widths[*i] - 14.0 * z, lh), fs, false, INK, 1.0, Align::Left);
                x += widths[*i];
            }
            y += lh;
        }
        area.h -= total + 6.0 * z;
    }
    if area.h > 20.0 && area.w > 20.0 {
        match ch.kind {
            Kind::Pie => paint_pie(p, area, &d, z),
            _ => paint_axes(p, area, &d, ch.kind, book, z),
        }
    }
    unsafe {
        p.rt.PopAxisAlignedClip();
    }
}

fn paint_pie<A: Clone>(p: &mut Painter<A>, area: R, d: &Data, z: f32) {
    let Some((_, vals, _)) = d.series.first() else { return };
    let vals: Vec<f64> = vals.iter().map(|v| v.unwrap_or(0.0).max(0.0)).collect();
    let sum: f64 = vals.iter().sum();
    if sum <= 0.0 {
        return;
    }
    let rad = (area.w.min(area.h) / 2.0 - 4.0 * z).max(4.0);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let mut a0 = -std::f64::consts::FRAC_PI_2;
    for (i, v) in vals.iter().enumerate() {
        if *v <= 0.0 {
            continue;
        }
        let sweep = v / sum * std::f64::consts::TAU;
        let steps = ((sweep / 0.04).ceil() as usize).max(2);
        let mut pts = vec![(cx, cy)];
        for k in 0..=steps {
            let a = a0 + sweep * k as f64 / steps as f64;
            pts.push((cx + rad * a.cos() as f32, cy + rad * a.sin() as f32));
        }
        p.poly(&pts, true, Some((PALETTE[i % PALETTE.len()], 1.0)), Some((0xFFFFFF, 1.0, 1.5 * z)));
        let pct = v / sum;
        if pct >= 0.04 && rad > 40.0 {
            let m = a0 + sweep / 2.0;
            let (lx, ly) = (cx + rad * 0.66 * m.cos() as f32, cy + rad * 0.66 * m.sin() as f32);
            let s = format!("{:.0}", pct * 100.0);
            let s = if carlui_core::lang::is_tr() { format!("%{s}") } else { format!("{s}%") };
            // Koyu kâğıtta renkler ters çevrilir: siyah orada beyaz görünür.
            let ink = if crate::paper::dark() { 0x000000 } else { 0xFFFFFF };
            p.text(&s, R::new(lx - 30.0 * z, ly - 9.0 * z, 60.0 * z, 18.0 * z), 11.0 * z, true, ink, 1.0, Align::Center);
        }
        a0 += sweep;
    }
}

fn paint_axes<A: Clone>(p: &mut Painter<A>, area: R, d: &Data, kind: Kind, book: &Book, z: f32) {
    let all: Vec<f64> = d.series.iter().flat_map(|s| s.1.iter().flatten().copied()).collect();
    if all.is_empty() || d.cats.is_empty() {
        return;
    }
    let lo = all.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = all.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (vmin, vmax, step) = ticks(lo, hi);
    let fs = 10.5 * z;
    let fmt = |v: f64| crate::sheet::numfmt::format(if v.abs() < step * 1e-6 { 0.0 } else { v }, &d.fmt, book.date1904);
    let n_ticks = ((vmax - vmin) / step).round() as usize;
    let labels: Vec<(f64, String)> = (0..=n_ticks).map(|i| vmin + step * i as f64).map(|v| (v, fmt(v))).collect();
    let lab_w = labels.iter().map(|(_, s)| p.fonts.width(s, fs, false)).fold(0.0, f32::max) + 6.0 * z;
    let ncat = d.cats.len();
    let nser = d.series.len().max(1);
    let horizontal = kind == Kind::Bar;
    if !horizontal {
        // Değer ekseni solda, kategoriler altta.
        let plot = R::new(area.x + lab_w, area.y + 6.0 * z, (area.w - lab_w).max(1.0), (area.h - 6.0 * z - 20.0 * z).max(1.0));
        let y_of = |v: f64| plot.bottom() - ((v - vmin) / (vmax - vmin)) as f32 * plot.h;
        for (v, s) in &labels {
            let y = y_of(*v);
            p.fill(R::new(plot.x, y.round() - 0.5, plot.w, 1.0), GRID, 1.0);
            p.text(s, R::new(area.x, y - 9.0 * z, lab_w - 6.0 * z, 18.0 * z), fs, false, INK, 1.0, Align::Right);
        }
        let slot = plot.w / ncat as f32;
        let every = cat_every(p, &d.cats, fs, slot);
        for (i, c) in d.cats.iter().enumerate() {
            if i % every == 0 {
                p.text(c, R::new(plot.x + slot * i as f32 - slot * (every as f32 - 1.0) / 2.0, plot.bottom() + 2.0 * z, slot * every as f32, 18.0 * z), fs, false, INK, 1.0, Align::Center);
            }
        }
        let zero = y_of(0.0f64.clamp(vmin, vmax));
        if kind == Kind::Column {
            let bw = slot / (nser as f32 + 1.5);
            for (k, (_, vals, color)) in d.series.iter().enumerate() {
                for (i, v) in vals.iter().enumerate() {
                    let Some(v) = v else { continue };
                    let x = plot.x + slot * i as f32 + bw * 0.75 + bw * k as f32;
                    let y = y_of(*v);
                    p.fill(R::new(x, y.min(zero), bw.max(1.0), (y - zero).abs()), *color, 1.0);
                }
            }
        } else {
            for (_, vals, color) in &d.series {
                let mut run: Vec<(f32, f32)> = Vec::new();
                let mut runs = Vec::new();
                for (i, v) in vals.iter().enumerate() {
                    match v {
                        Some(v) => run.push((plot.x + slot * (i as f32 + 0.5), y_of(*v))),
                        None => runs.push(std::mem::take(&mut run)),
                    }
                }
                runs.push(run);
                for r in runs.iter().filter(|r| r.len() > 1) {
                    p.poly(r, false, None, Some((*color, 1.0, 2.25 * z)));
                }
                for (x, y) in runs.iter().flatten() {
                    let m = 3.0 * z;
                    p.round(R::new(x - m, y - m, m * 2.0, m * 2.0), m, *color, 1.0);
                }
            }
        }
        p.fill(R::new(plot.x, zero.round() - 0.5, plot.w, 1.0), 0xBFBFBF, 1.0);
    } else {
        // Çubuk: kategoriler solda (ilki altta), değerler altta.
        let cat_w = d.cats.iter().map(|c| p.fonts.width(c, fs, false)).fold(0.0, f32::max).min(area.w * 0.35) + 8.0 * z;
        let plot = R::new(area.x + cat_w, area.y + 4.0 * z, (area.w - cat_w - lab_w / 2.0).max(1.0), (area.h - 4.0 * z - 20.0 * z).max(1.0));
        let x_of = |v: f64| plot.x + ((v - vmin) / (vmax - vmin)) as f32 * plot.w;
        for (v, s) in &labels {
            let x = x_of(*v);
            p.fill(R::new(x.round() - 0.5, plot.y, 1.0, plot.h), GRID, 1.0);
            p.text(s, R::new(x - 40.0 * z, plot.bottom() + 2.0 * z, 80.0 * z, 18.0 * z), fs, false, INK, 1.0, Align::Center);
        }
        let slot = plot.h / ncat as f32;
        let every = ((14.0 * z / slot).ceil() as usize).max(1);
        for (i, c) in d.cats.iter().enumerate() {
            if i % every == 0 {
                let y = plot.bottom() - slot * (i as f32 + 0.5);
                p.text(c, R::new(area.x, y - 9.0 * z, cat_w - 6.0 * z, 18.0 * z), fs, false, INK, 1.0, Align::Right);
            }
        }
        let zero = x_of(0.0f64.clamp(vmin, vmax));
        let bh = slot / (nser as f32 + 1.5);
        for (k, (_, vals, color)) in d.series.iter().enumerate() {
            for (i, v) in vals.iter().enumerate() {
                let Some(v) = v else { continue };
                let y = plot.bottom() - slot * (i as f32 + 1.0) + bh * 0.75 + bh * (nser - 1 - k) as f32;
                let x = x_of(*v);
                p.fill(R::new(x.min(zero), y, (x - zero).abs(), bh.max(1.0)), *color, 1.0);
            }
        }
        p.fill(R::new(zero.round() - 0.5, plot.y, 1.0, plot.h), 0xBFBFBF, 1.0);
    }
}

/// Sığmayan kategori adlarında kaçta bir yazılacağı.
fn cat_every<A: Clone>(p: &Painter<A>, cats: &[String], fs: f32, slot: f32) -> usize {
    let w = cats.iter().map(|c| p.fonts.width(c, fs, false)).fold(0.0, f32::max) + 6.0;
    ((w / slot.max(1.0)).ceil() as usize).max(1)
}
