//! Bu modül düzenleyicinin piksel işlerini çözüyor: seçim maskesi (dikdörtgen,
//! sihirli değnek), fırça/silgi darbeleri, ton-doygunluk-parlaklık
//! ayarlamaları, bölgesel renk değiştirme ve katmanları tek resimde
//! birleştirme. Hepsi pencereden bağımsız, düz (ön-çarpılmamış) BGRA
//! pikseller üzerinde çalışır; böylece birim testleriyle denetlenebilir.

/// Dikdörtgen (x0, y0, x1, y1); x1/y1 dahil değil.
pub type Rect = (u32, u32, u32, u32);

pub fn union(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        None => b,
        Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
    }
}

/// Ön-çarpılmış → düz BGRA (yerinde).
pub fn unpremultiply(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// Düz BGRA'nın bir dikdörtgenini ön-çarpılmış olarak kopyalar (GPU'ya yükleme).
pub fn premultiplied(px: &[u8], w: u32, r: Rect) -> Vec<u8> {
    let (x0, y0, x1, y1) = r;
    let rw = (x1 - x0) as usize;
    let mut out = Vec::with_capacity(rw * (y1 - y0) as usize * 4);
    for y in y0..y1 {
        let row = &px[(y as usize * w as usize + x0 as usize) * 4..][..rw * 4];
        for p in row.chunks_exact(4) {
            let a = p[3] as u32;
            out.extend_from_slice(&[((p[0] as u32 * a + 127) / 255) as u8, ((p[1] as u32 * a + 127) / 255) as u8, ((p[2] as u32 * a + 127) / 255) as u8, a as u8]);
        }
    }
    out
}

/// Resmi saat yönünde 90° döndürür.
pub fn rotate_cw(px: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; px.len()];
    for y in 0..h {
        for x in 0..w {
            // (x, y) → (h-1-y, x); yeni genişlik h.
            let (nx, ny) = (h - 1 - y, x);
            out[(ny * h + nx) * 4..][..4].copy_from_slice(&px[(y * w + x) * 4..][..4]);
        }
    }
    out
}

/// Tuval boyutunda seçim maskesi (0 = seçili değil, 255 = tam seçili).
#[derive(Clone)]
pub struct Mask {
    pub w: u32,
    pub h: u32,
    pub a: Vec<u8>,
}

impl Mask {
    pub fn empty(w: u32, h: u32) -> Self {
        Self { w, h, a: vec![0; w as usize * h as usize] }
    }

    pub fn rect(w: u32, h: u32, r: Rect) -> Self {
        let mut m = Self::empty(w, h);
        for y in r.1..r.3.min(h) {
            m.a[(y * w + r.0) as usize..(y * w + r.2.min(w)) as usize].fill(255);
        }
        m
    }

    pub fn ellipse(w: u32, h: u32, r: Rect) -> Self {
        let mut m = Self::empty(w, h);
        let (cx, cy) = ((r.0 + r.2) as f32 / 2.0, (r.1 + r.3) as f32 / 2.0);
        let (rx, ry) = (((r.2 - r.0) as f32 / 2.0).max(0.5), ((r.3 - r.1) as f32 / 2.0).max(0.5));
        for y in r.1..r.3.min(h) {
            for x in r.0..r.2.min(w) {
                let (dx, dy) = ((x as f32 + 0.5 - cx) / rx, (y as f32 + 0.5 - cy) / ry);
                let d = (dx * dx + dy * dy).sqrt();
                // Kenarda bir piksellik yumuşak geçiş.
                let k = ((1.0 - d) * rx.min(ry) + 0.5).clamp(0.0, 1.0);
                m.a[(y * w + x) as usize] = (k * 255.0) as u8;
            }
        }
        m
    }

    pub fn get(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            0
        } else {
            self.a[y as usize * self.w as usize + x as usize]
        }
    }

    pub fn invert(&mut self) {
        for v in &mut self.a {
            *v = 255 - *v;
        }
    }

    /// `add`: birleşim; değilse fark (`o`'yu çıkar).
    pub fn combine(&mut self, o: &Mask, add: bool) {
        for (a, b) in self.a.iter_mut().zip(&o.a) {
            *a = if add { (*a).max(*b) } else { (*a as u32 * (255 - *b as u32) / 255) as u8 };
        }
    }

    pub fn is_empty(&self) -> bool {
        self.a.iter().all(|&v| v == 0)
    }

    /// Seçili alanın sınırları.
    pub fn bbox(&self) -> Option<Rect> {
        let (w, h) = (self.w as usize, self.h as usize);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for y in 0..h {
            let row = &self.a[y * w..(y + 1) * w];
            if let Some(f) = row.iter().position(|&v| v > 0) {
                let l = row.iter().rposition(|&v| v > 0).unwrap_or(f);
                x0 = x0.min(f);
                x1 = x1.max(l + 1);
                y0 = y0.min(y);
                y1 = y + 1;
            }
        }
        (x1 > x0).then_some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
    }

    /// Kenarları `r` piksel yumuşatır (iki geçişli kutu bulanıklığı).
    pub fn feather(&mut self, r: u32) {
        if r == 0 {
            return;
        }
        let (w, h) = (self.w as usize, self.h as usize);
        let r = r as usize;
        let mut tmp = vec![0u8; self.a.len()];
        let pass = |src: &[u8], dst: &mut [u8], len: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
            for l in 0..lines {
                let mut sum: u32 = 0;
                let n = (2 * r + 1) as u32;
                for i in 0..=r {
                    sum += src[at(l, i.min(len - 1))] as u32;
                }
                sum += src[at(l, 0)] as u32 * r as u32;
                for i in 0..len {
                    dst[at(l, i)] = (sum / n) as u8;
                    let add = src[at(l, (i + r + 1).min(len - 1))] as u32;
                    let sub = src[at(l, i.saturating_sub(r))] as u32;
                    sum = sum + add - sub;
                }
            }
        };
        pass(&self.a, &mut tmp, w, h, &|l, i| l * w + i);
        pass(&tmp, &mut self.a, h, w, &|l, i| i * w + l);
    }
}

/// İki pikselin renk uzaklığı (0..1; saydamlık da sayılır).
pub fn dist(a: &[u8], b: &[u8]) -> f32 {
    let d = |i: usize| (a[i] as f32 - b[i] as f32).abs();
    let rgb = ((d(0) * d(0) + d(1) * d(1) + d(2) * d(2)) / 3.0).sqrt();
    rgb.max(d(3)) / 255.0
}

/// Sihirli değnek: (x, y)'deki renge `tol` (0..1) kadar benzeyen pikseller.
/// `contiguous`: yalnızca tıklanan yere bitişik olanlar (taşma dolgusu).
/// Maske katman boyutundadır.
pub fn wand(px: &[u8], w: u32, h: u32, x: u32, y: u32, tol: f32, contiguous: bool) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut m = vec![0u8; w * h];
    if x as usize >= w || y as usize >= h {
        return m;
    }
    let seed: [u8; 4] = px[(y as usize * w + x as usize) * 4..][..4].try_into().unwrap_or([0; 4]);
    let ok = |i: usize| dist(&px[i * 4..i * 4 + 4], &seed) <= tol + 1e-4;
    if !contiguous {
        for (i, v) in m.iter_mut().enumerate() {
            if ok(i) {
                *v = 255;
            }
        }
        return m;
    }
    // Satır taramalı taşma dolgusu.
    let mut stack = vec![(x as usize, y as usize)];
    while let Some((sx, sy)) = stack.pop() {
        let row = sy * w;
        if m[row + sx] != 0 || !ok(row + sx) {
            continue;
        }
        let mut l = sx;
        while l > 0 && m[row + l - 1] == 0 && ok(row + l - 1) {
            l -= 1;
        }
        let mut r = sx;
        while r + 1 < w && m[row + r + 1] == 0 && ok(row + r + 1) {
            r += 1;
        }
        m[row + l..=row + r].fill(255);
        for ny in [sy.wrapping_sub(1), sy + 1] {
            if ny >= h {
                continue;
            }
            let nrow = ny * w;
            let mut i = l;
            while i <= r {
                if m[nrow + i] == 0 && ok(nrow + i) {
                    stack.push((i, ny));
                    // Aynı bölmeyi tekrar itme.
                    while i <= r && m[nrow + i] == 0 && ok(nrow + i) {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
    m
}

/// Katman pikseli → tuval maskesi değeri; maske yoksa her yer seçili.
pub struct Sel<'a> {
    pub mask: Option<&'a Mask>,
    /// Katmanın tuvaldeki konumu.
    pub ox: i64,
    pub oy: i64,
}

impl Sel<'_> {
    #[cfg(test)]
    pub fn all() -> Sel<'static> {
        Sel { mask: None, ox: 0, oy: 0 }
    }
    #[inline]
    pub fn at(&self, x: usize, y: usize) -> f32 {
        match self.mask {
            None => 1.0,
            Some(m) => m.get(self.ox + x as i64, self.oy + y as i64) as f32 / 255.0,
        }
    }
    /// Seçimin katmana düşen kısmı (katman koordinatı); seçim katmanın dışındaysa None.
    pub fn bounds(&self, w: u32, h: u32) -> Option<Rect> {
        let Some(m) = self.mask else { return Some((0, 0, w, h)) };
        let (x0, y0, x1, y1) = m.bbox()?;
        let cl = |v: i64, hi: u32| v.clamp(0, hi as i64) as u32;
        let r = (cl(x0 as i64 - self.ox, w), cl(y0 as i64 - self.oy, h), cl(x1 as i64 - self.ox, w), cl(y1 as i64 - self.oy, h));
        (r.2 > r.0 && r.3 > r.1).then_some(r)
    }
}

pub fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let l = (mx + mn) / 2.0;
    if mx - mn < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let h = h.rem_euclid(360.0) / 360.0;
    let f = |t: f32| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

/// Ayarlamalar (hepsi 0 = değişiklik yok).
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Adjust {
    /// Ton kaydırma, derece (-180..180).
    pub hue: f32,
    /// -100..100
    pub sat: f32,
    pub light: f32,
    pub contrast: f32,
    /// Sıcaklık: -100 (mavi) .. 100 (sarı).
    pub temp: f32,
}

impl Adjust {
    pub fn is_zero(&self) -> bool {
        *self == Adjust::default()
    }
}

fn to8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Ayarlamaları uygular; seçim dışı pikseller aynen kalır.
pub fn adjust(src: &[u8], w: u32, h: u32, a: &Adjust, sel: &Sel) -> Vec<u8> {
    let mut out = src.to_vec();
    let Some((x0, y0, x1, y1)) = sel.bounds(w, h) else { return out };
    let c = (a.contrast / 100.0 + 1.0).max(0.0);
    let c = if a.contrast > 0.0 { 1.0 + (c - 1.0) * 2.0 } else { c };
    let sat = a.sat / 100.0;
    let light = a.light / 100.0;
    let temp = a.temp / 100.0 * 0.12;
    let hsl = a.hue != 0.0 || sat != 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let k = sel.at(x as usize, y as usize);
            if k <= 0.0 {
                continue;
            }
            let i = (y as usize * w as usize + x as usize) * 4;
            let p = &src[i..i + 4];
            let (mut r, mut g, mut b) = (p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0);
            if hsl {
                let (hh, ss, ll) = rgb_to_hsl(r, g, b);
                let ss = if sat >= 0.0 { ss + (1.0 - ss) * sat * ss.sqrt() } else { ss * (1.0 + sat) };
                (r, g, b) = hsl_to_rgb(hh + a.hue, ss.clamp(0.0, 1.0), ll);
            }
            if light != 0.0 {
                let f = |v: f32| if light > 0.0 { v + (1.0 - v) * light } else { v * (1.0 + light) };
                (r, g, b) = (f(r), f(g), f(b));
            }
            if c != 1.0 {
                let f = |v: f32| (v - 0.5) * c + 0.5;
                (r, g, b) = (f(r), f(g), f(b));
            }
            if temp != 0.0 {
                r += temp;
                b -= temp;
            }
            let o = &mut out[i..i + 4];
            let mix = |orig: u8, v: f32| to8(orig as f32 / 255.0 * (1.0 - k) + v.clamp(0.0, 1.0) * k);
            o[0] = mix(p[0], b);
            o[1] = mix(p[1], g);
            o[2] = mix(p[2], r);
        }
    }
    out
}

/// Bölgesel renk değiştirme: `sample` rengine `tol` kadar benzeyen pikselleri
/// `target` rengine çevirir; gölge ve ışık (açıklık farkları) korunur.
pub fn replace_color(px: &mut [u8], w: u32, h: u32, sample: [u8; 3], target: [u8; 3], tol: f32, sel: &Sel) -> Option<Rect> {
    let (x0, y0, x1, y1) = sel.bounds(w, h)?;
    let n = |c: [u8; 3]| (c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0);
    let (sr, sg, sb) = n(sample);
    let (_, ss, sl) = rgb_to_hsl(sr, sg, sb);
    let (tr, tg, tb) = n(target);
    let (th, ts, tl) = rgb_to_hsl(tr, tg, tb);
    let probe = [sample[0], sample[1], sample[2], 255];
    let tol = tol.max(0.01);
    let mut dirty: Option<Rect> = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y as usize * w as usize + x as usize) * 4;
            let p = [px[i], px[i + 1], px[i + 2], 255];
            let d = dist(&p, &probe);
            if d > tol {
                continue;
            }
            // İç kısım tam, kenara doğru yumuşak geçiş.
            let t = ((tol - d) / (tol * 0.5)).clamp(0.0, 1.0);
            let k = t * t * (3.0 - 2.0 * t) * sel.at(x as usize, y as usize);
            if k <= 0.0 {
                continue;
            }
            let (r, g, b) = (p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0);
            let (_, s, l) = rgb_to_hsl(r, g, b);
            let s2 = (s + (ts - ss)).clamp(0.0, 1.0);
            let l2 = (l + (tl - sl)).clamp(0.0, 1.0);
            let (nr, ng, nb) = hsl_to_rgb(th, s2, l2);
            let mix = |o: u8, v: f32| to8(o as f32 / 255.0 * (1.0 - k) + v * k);
            px[i] = mix(px[i], nb);
            px[i + 1] = mix(px[i + 1], ng);
            px[i + 2] = mix(px[i + 2], nr);
            dirty = Some(union(dirty, (x, y, x + 1, y + 1)));
        }
    }
    dirty
}

/// Seçili pikselleri siler (saydam yapar).
pub fn erase_sel(px: &mut [u8], w: u32, h: u32, sel: &Sel) -> Option<Rect> {
    let r = sel.bounds(w, h)?;
    for y in r.1..r.3 {
        for x in r.0..r.2 {
            let k = sel.at(x as usize, y as usize);
            let i = (y as usize * w as usize + x as usize) * 4 + 3;
            px[i] = (px[i] as f32 * (1.0 - k) + 0.5) as u8;
        }
    }
    Some(r)
}

/// Seçimin dışını saydam yapar (seçimden yeni katman için).
pub fn keep_sel(px: &mut [u8], w: u32, h: u32, sel: &Sel) {
    for y in 0..h as usize {
        for x in 0..w as usize {
            let k = sel.at(x, y);
            let i = (y * w as usize + x) * 4 + 3;
            px[i] = (px[i] as f32 * k + 0.5) as u8;
        }
    }
}

/// Bir fırça darbesi: `base` darbe başındaki pikseller, `cov` darbenin
/// şimdiye dek kapladığı alan (0..255). Aynı yerden iki kez geçmek rengi
/// koyulaştırmaz; Photoshop'taki gibi darbe opaklığı sabit kalır.
pub struct Stroke {
    pub base: std::sync::Arc<Vec<u8>>,
    pub cov: Vec<u8>,
    pub last: Option<(f32, f32)>,
}

pub struct Brush {
    pub radius: f32,
    /// 0..1 (1 = keskin kenar)
    pub hardness: f32,
    pub opacity: f32,
    /// Düz BGR
    pub color: [u8; 3],
    pub erase: bool,
}

/// (x, y)'ye kadar çizer (katman koordinatı); değişen dikdörtgeni döner.
pub fn stroke_to(px: &mut [u8], w: u32, h: u32, st: &mut Stroke, b: &Brush, x: f32, y: f32, sel: &Sel) -> Option<Rect> {
    let (fx, fy) = st.last.unwrap_or((x, y));
    st.last = Some((x, y));
    let r = b.radius.max(0.5);
    let (lx, ly) = ((fx.min(x) - r - 1.0).floor(), (fy.min(y) - r - 1.0).floor());
    let (hx, hy) = ((fx.max(x) + r + 1.0).ceil(), (fy.max(y) + r + 1.0).ceil());
    let rect = (lx.max(0.0) as u32, ly.max(0.0) as u32, (hx.max(0.0) as u32).min(w), (hy.max(0.0) as u32).min(h));
    if rect.2 <= rect.0 || rect.3 <= rect.1 {
        return None;
    }
    let (dx, dy) = (x - fx, y - fy);
    let len2 = dx * dx + dy * dy;
    let hard = b.hardness.clamp(0.0, 1.0);
    let inner = r * hard;
    for py in rect.1..rect.3 {
        for qx in rect.0..rect.2 {
            let (cx, cy) = (qx as f32 + 0.5, py as f32 + 0.5);
            // Doğru parçasına uzaklık: darbe boşluksuz olur.
            let t = if len2 > 0.0 { (((cx - fx) * dx + (cy - fy) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let (ex, ey) = (cx - (fx + dx * t), cy - (fy + dy * t));
            let d = (ex * ex + ey * ey).sqrt();
            if d >= r + 0.5 {
                continue;
            }
            let c = if d <= inner { 1.0 } else if r - inner < 0.5 { (r + 0.5 - d).clamp(0.0, 1.0) } else { let u = 1.0 - (d - inner) / (r - inner); (u * u * (3.0 - 2.0 * u)).clamp(0.0, 1.0) };
            let i = py as usize * w as usize + qx as usize;
            let nc = (c * 255.0) as u8;
            if nc <= st.cov[i] {
                continue;
            }
            st.cov[i] = nc;
            let k = nc as f32 / 255.0 * b.opacity * sel.at(qx as usize, py as usize);
            let s = &st.base[i * 4..i * 4 + 4];
            let o = &mut px[i * 4..i * 4 + 4];
            if b.erase {
                o.copy_from_slice(s);
                o[3] = (s[3] as f32 * (1.0 - k) + 0.5) as u8;
            } else {
                let da = s[3] as f32 / 255.0;
                let oa = k + da * (1.0 - k);
                if oa <= 0.0 {
                    o.copy_from_slice(s);
                    continue;
                }
                for ch in 0..3 {
                    o[ch] = ((b.color[ch] as f32 * k + s[ch] as f32 * da * (1.0 - k)) / oa + 0.5).min(255.0) as u8;
                }
                o[3] = (oa * 255.0 + 0.5) as u8;
            }
        }
    }
    Some(rect)
}

/// Birleştirmeye giren katman.
pub struct Part<'a> {
    pub px: &'a [u8],
    pub w: u32,
    pub h: u32,
    pub x: i32,
    pub y: i32,
    pub opacity: f32,
}

/// Katmanları alttan üste tuval boyutunda düz BGRA'da birleştirir.
pub fn flatten(cw: u32, ch: u32, parts: &[Part]) -> Vec<u8> {
    let mut out = vec![0u8; cw as usize * ch as usize * 4];
    for p in parts {
        let x0 = p.x.max(0);
        let y0 = p.y.max(0);
        let x1 = (p.x + p.w as i32).min(cw as i32);
        let y1 = (p.y + p.h as i32).min(ch as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                let si = (((y - p.y) as usize) * p.w as usize + (x - p.x) as usize) * 4;
                let di = (y as usize * cw as usize + x as usize) * 4;
                let sa = p.px[si + 3] as f32 / 255.0 * p.opacity;
                if sa <= 0.0 {
                    continue;
                }
                let da = out[di + 3] as f32 / 255.0;
                let oa = sa + da * (1.0 - sa);
                for c in 0..3 {
                    out[di + c] = ((p.px[si + c] as f32 * sa + out[di + c] as f32 * da * (1.0 - sa)) / oa + 0.5).min(255.0) as u8;
                }
                out[di + 3] = (oa * 255.0 + 0.5) as u8;
            }
        }
    }
    out
}

/// Alan ortalamalı küçültme (içe aktarılan büyük resim tuvale sığsın).
/// Saydam piksellerin rengi kenarlara sızmasın diye alfa ağırlıklıdır.
pub fn resize(px: &[u8], w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    let (w, h, nw, nh) = (w as usize, h as usize, nw.max(1) as usize, nh.max(1) as usize);
    let mut out = vec![0u8; nw * nh * 4];
    for oy in 0..nh {
        let y0 = oy * h / nh;
        let y1 = ((oy + 1) * h).div_ceil(nh).clamp(y0 + 1, h);
        for ox in 0..nw {
            let x0 = ox * w / nw;
            let x1 = ((ox + 1) * w).div_ceil(nw).clamp(x0 + 1, w);
            let (mut c, mut a, mut n) = ([0u64; 3], 0u64, 0u64);
            for y in y0..y1 {
                for p in px[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact(4) {
                    let pa = p[3] as u64;
                    for k in 0..3 {
                        c[k] += p[k] as u64 * pa;
                    }
                    a += pa;
                    n += 1;
                }
            }
            let o = &mut out[(oy * nw + ox) * 4..][..4];
            if let Some(nz) = std::num::NonZeroU64::new(a) {
                for k in 0..3 {
                    o[k] = ((c[k] + nz.get() / 2) / nz) as u8;
                }
            }
            o[3] = ((a + n / 2) / n.max(1)) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_averages_with_alpha() {
        let px = [[0u8, 0, 200, 255], [0, 0, 100, 255], [0, 0, 0, 0], [0, 0, 0, 0]].concat();
        assert_eq!(resize(&px, 2, 2, 1, 1), vec![0, 0, 150, 128]);
    }

    fn solid(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
        c.iter().copied().cycle().take((w * h * 4) as usize).collect()
    }

    #[test]
    fn hsl_roundtrip() {
        for &(r, g, b) in &[(1.0, 0.0, 0.0), (0.2, 0.6, 0.3), (0.5, 0.5, 0.5), (0.9, 0.8, 0.1)] {
            let (h, s, l) = rgb_to_hsl(r, g, b);
            let (r2, g2, b2) = hsl_to_rgb(h, s, l);
            assert!((r - r2).abs() < 1e-4 && (g - g2).abs() < 1e-4 && (b - b2).abs() < 1e-4, "{r} {g} {b}");
        }
    }

    #[test]
    fn wand_contiguous_stops_at_border() {
        // 6x1: kırmızı kırmızı mavi kırmızı kırmızı kırmızı
        let mut px = solid(6, 1, [0, 0, 255, 255]);
        px[8..12].copy_from_slice(&[255, 0, 0, 255]);
        let m = wand(&px, 6, 1, 0, 0, 0.1, true);
        assert_eq!(m, vec![255, 255, 0, 0, 0, 0]);
        let m = wand(&px, 6, 1, 0, 0, 0.1, false);
        assert_eq!(m, vec![255, 255, 0, 255, 255, 255]);
    }

    #[test]
    fn wand_fills_2d_region() {
        let px = solid(20, 20, [10, 20, 30, 255]);
        let m = wand(&px, 20, 20, 5, 5, 0.0, true);
        assert!(m.iter().all(|&v| v == 255));
    }

    #[test]
    fn mask_bbox_and_invert() {
        let mut m = Mask::rect(10, 10, (2, 3, 5, 7));
        assert_eq!(m.bbox(), Some((2, 3, 5, 7)));
        m.invert();
        assert_eq!(m.bbox(), Some((0, 0, 10, 10)));
        assert!(Mask::empty(4, 4).bbox().is_none());
    }

    #[test]
    fn feather_softens_edge() {
        let mut m = Mask::rect(20, 20, (5, 5, 15, 15));
        m.feather(2);
        assert_eq!(m.get(10, 10), 255);
        let e = m.get(5, 10);
        assert!(e > 0 && e < 255, "{e}");
        assert_eq!(m.get(0, 0), 0);
    }

    #[test]
    fn adjust_respects_selection() {
        let px = solid(4, 1, [0, 0, 255, 255]);
        let mask = Mask::rect(4, 1, (0, 0, 2, 1));
        let sel = Sel { mask: Some(&mask), ox: 0, oy: 0 };
        let out = adjust(&px, 4, 1, &Adjust { hue: 120.0, ..Default::default() }, &sel);
        // Kırmızı + 120° = yeşil (BGR: 0,255,0).
        assert_eq!(&out[0..4], &[0, 255, 0, 255]);
        assert_eq!(&out[8..12], &[0, 0, 255, 255]);
    }

    #[test]
    fn replace_color_keeps_other_colors() {
        let mut px = solid(2, 1, [0, 0, 200, 255]);
        px[4..8].copy_from_slice(&[200, 0, 0, 255]);
        replace_color(&mut px, 2, 1, [0, 0, 200], [0, 200, 0], 0.2, &Sel::all());
        assert!(px[1] > 150 && px[2] < 50, "{:?}", &px[0..4]);
        assert_eq!(&px[4..8], &[200, 0, 0, 255]);
    }

    #[test]
    fn stroke_does_not_accumulate() {
        let base = std::sync::Arc::new(vec![0u8; 10 * 10 * 4]);
        let mut px = (*base).clone();
        let mut st = Stroke { base, cov: vec![0; 100], last: None };
        let b = Brush { radius: 3.0, hardness: 1.0, opacity: 0.5, color: [0, 0, 255], erase: false };
        stroke_to(&mut px, 10, 10, &mut st, &b, 5.0, 5.0, &Sel::all());
        let a1 = px[(5 * 10 + 5) * 4 + 3];
        stroke_to(&mut px, 10, 10, &mut st, &b, 5.0, 5.0, &Sel::all());
        assert_eq!(px[(5 * 10 + 5) * 4 + 3], a1);
        assert!((a1 as i32 - 128).abs() <= 1, "{a1}");
        assert_eq!(px[(5 * 10 + 5) * 4 + 2], 255);
    }

    #[test]
    fn flatten_over() {
        let a = solid(2, 2, [0, 0, 255, 255]);
        let b = solid(1, 1, [255, 0, 0, 255]);
        let out = flatten(2, 2, &[Part { px: &a, w: 2, h: 2, x: 0, y: 0, opacity: 1.0 }, Part { px: &b, w: 1, h: 1, x: 1, y: 1, opacity: 0.5 }]);
        assert_eq!(&out[0..4], &[0, 0, 255, 255]);
        let p = &out[12..16];
        assert!((p[0] as i32 - 128).abs() <= 1 && (p[2] as i32 - 127).abs() <= 1 && p[3] == 255, "{p:?}");
    }

    #[test]
    fn rotate_and_premultiply() {
        // 2x1 → 1x2
        let px = vec![1, 1, 1, 255, 2, 2, 2, 255];
        assert_eq!(rotate_cw(&px, 2, 1), px);
        let pm = premultiplied(&[200, 100, 50, 128], 1, (0, 0, 1, 1));
        assert_eq!(pm, vec![100, 50, 25, 128]);
        let mut back = pm.clone();
        unpremultiply(&mut back);
        assert!((back[0] as i32 - 200).abs() <= 2);
    }
}
