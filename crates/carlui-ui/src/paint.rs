//! Anlık modlu (immediate-mode) pencere çizimi için ortak yardımcılar
//! (Direct2D + DirectWrite): her karede sayfa baştan çizilir, tıklanabilir her
//! şey çizilirken bir dikdörtgen + eylem (`A`) olarak kaydedilir; tıklama bu
//! listeden bulunur. Görev yöneticisi ve ayarlar penceresi aynı parçaları
//! kullanır. Renkler koyu cam (akrilik) zemine göre seçilmiştir.
use crate::tween;
use std::{cell::RefCell, collections::HashMap};
use windows::{
    core::*,
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
    },
};

thread_local! {
    /// Son karede üstüne gelinip gelinmediği sorulan dikdörtgenler.
    /// Yalnızca `hover_frame` çağıran pencerede tutulur (diğerlerinde birikmez).
    static HOVERS: RefCell<Option<Vec<R>>> = const { RefCell::new(None) };
}

/// Karenin başında çağrılır: vurgu listesi yeni kareyle yeniden dolar.
pub fn hover_frame() {
    HOVERS.with(|h| *h.borrow_mut() = Some(Vec::new()));
}

/// Fare `from`dan `to`ya gidince son karede çizilen bir vurgu (ya da
/// tıklanabilir alan) değişir mi? Değişmiyorsa yeniden çizmeye gerek yok;
/// her fare hareketinde bütün pencereyi çizmek GPU'yu boşuna yorar.
pub fn hover_changed<A>(hits: &[(R, A)], from: (f32, f32), to: (f32, f32)) -> bool {
    let flip = |r: &R| r.contains(from) != r.contains(to);
    hits.iter().any(|(r, _)| flip(r)) || HOVERS.with(|h| h.borrow().iter().flatten().any(flip))
}

/// `hover_changed` gibi, ama değişen bütün vurgu alanlarını kapsayan
/// dikdörtgeni verir (yalnızca o bölgeyi yeniden çizmek için).
pub fn hover_dirty<A>(hits: &[(R, A)], from: (f32, f32), to: (f32, f32)) -> Option<R> {
    let flip = |r: &&R| r.contains(from) != r.contains(to);
    let mut out: Option<R> = None;
    let mut add = |r: &R| {
        out = Some(match out {
            None => *r,
            Some(o) => {
                let (x, y) = (o.x.min(r.x), o.y.min(r.y));
                R::new(x, y, o.right().max(r.right()) - x, o.bottom().max(r.bottom()) - y)
            }
        })
    };
    hits.iter().map(|(r, _)| r).filter(flip).for_each(&mut add);
    HOVERS.with(|h| h.borrow().iter().flatten().filter(flip).for_each(&mut add));
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
    pub fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> R {
        R::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

pub const TEXT: u32 = 0xFFFFFF;
pub const RED: u32 = 0xFF6B6B;
pub const ORANGE: u32 = 0xFFB454;
pub const YELLOW: u32 = 0xFFD43B;
pub const GREEN: u32 = 0x6CCB5F;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn exact(c: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: ((c >> 16) & 0xFF) as f32 / 255.0, g: ((c >> 8) & 0xFF) as f32 / 255.0, b: (c & 0xFF) as f32 / 255.0, a }
}

/// Dolgu ve kenar rengi (açık temada cama çevrilir).
pub fn rgb(c: u32, a: f32) -> D2D1_COLOR_F {
    let (c, a) = crate::tone::fill(c, a);
    exact(c, a)
}

pub struct Fonts {
    dw: IDWriteFactory,
    cache: RefCell<HashMap<(u32, bool, Align, bool), IDWriteTextFormat>>,
    /// Ölçülmüş yazı genişlikleri; kaydırırken aynı satırlar her karede yeniden
    /// ölçülmesin (satıra bölme sözcük sözcük ölçer).
    widths: RefCell<HashMap<u64, f32>>,
}

thread_local! {
    /// Görünen dikey aralık; verilmişse dışında kalan yazılar çizilmez.
    static VIEW: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
}

/// Kırpılmış, kaydırılan içerik çizilirken görünen dikey aralığı bildirir
/// (`None`: sınır yok). Uzun sayfanın görünmeyen yazıları kareye yük olmaz;
/// yerleşim ve tıklama alanları değişmez.
pub fn view(range: Option<(f32, f32)>) {
    VIEW.with(|v| v.set(range));
}

fn unseen(r: R) -> bool {
    // Pay: simge kutusundan taşabilir.
    VIEW.with(|v| v.get()).is_some_and(|(top, bottom)| r.bottom() + 24.0 < top || r.y - 24.0 > bottom)
}

impl Fonts {
    pub fn new() -> Result<Self> {
        Ok(Self { dw: unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? }, cache: RefCell::default(), widths: RefCell::default() })
    }

    fn get(&self, size: f32, bold: bool, align: Align, icon: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, bold, align, icon);
        if let Some(f) = self.cache.borrow().get(&key) {
            return Some(f.clone());
        }
        let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let f = unsafe {
            let fam = if icon { carlui_core::os::icon_font_w() } else { carlui_core::os::ui_font_w() };
            let f = self.dw.CreateTextFormat(fam, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr")).or_else(|_| self.dw.CreateTextFormat(if icon { w!("Segoe MDL2 Assets") } else { w!("Segoe UI") }, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr"))).ok()?;
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            let sign = self.dw.CreateEllipsisTrimmingSign(&f).ok();
            let _ = f.SetTrimming(&trim, sign.as_ref());
            f
        };
        self.cache.borrow_mut().insert(key, f.clone());
        Some(f)
    }

    pub fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        let key = crate::tween::key((s, size.to_bits(), bold));
        if let Some(w) = self.widths.borrow().get(&key) {
            return *w;
        }
        let w = self.measure(s, size, bold);
        let mut known = self.widths.borrow_mut();
        // Değişen yazılar (saat, yüzde) sonsuza dek birikmesin.
        if known.len() >= 4096 {
            known.clear();
        }
        known.insert(key, w);
        w
    }

    fn measure(&self, s: &str, size: f32, bold: bool) -> f32 {
        let Some(f) = self.get(size, bold, Align::Left, false) else { return 0.0 };
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            self.dw
                .CreateTextLayout(&w, &f, 4000.0, 100.0)
                .and_then(|l| {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    l.GetMetrics(&mut m).map(|_| m.widthIncludingTrailingWhitespace)
                })
                .unwrap_or(0.0)
        }
    }
}

/// Metni `max` genişliğe sığan satırlara böler (sözcük sınırından). Tek başına
/// sığmayan uzun sözcük (ör. klasör yolu) harf sınırından bölünür.
pub fn wrap(text: &str, max: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut words: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        if width(w) <= max {
            words.push(w.to_string());
            continue;
        }
        let mut part = String::new();
        for ch in w.chars() {
            part.push(ch);
            if part.chars().count() > 1 && width(&part) > max {
                part.pop();
                words.push(std::mem::take(&mut part));
                part.push(ch);
            }
        }
        if !part.is_empty() {
            words.push(part);
        }
    }
    for w in &words {
        let w = w.as_str();
        let cand = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if cur.is_empty() || width(&cand) <= max {
            cur = cand;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = w.to_string();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// İki rengi `t` oranında karıştırır (0 = a, 1 = b).
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xFF) as f32, ((b >> s) & 0xFF) as f32);
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

pub struct Painter<'a, A> {
    pub rt: &'a ID2D1RenderTarget,
    pub fonts: &'a Fonts,
    pub mouse: (f32, f32),
    pub hits: &'a mut Vec<(R, A)>,
    pub accent: u32,
}

/// Köşeyi boyut kuralına oturtur (bkz. `carlui_core::corner`).
fn soft(r: R, rad: f32) -> f32 {
    carlui_core::corner::fit(r.w, r.h, rad, 1.0, 1.0)
}
impl<A: Clone> Painter<'_, A> {
    fn brush(&self, c: u32, a: f32) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt.CreateSolidColorBrush(&rgb(c, a), None).ok() }
    }

    /// Yazı ve simge fırçası (açık temada okunurluk için koyulaşır).
    fn pen(&self, c: u32, a: f32) -> Option<ID2D1SolidColorBrush> {
        let (c, a) = crate::tone::ink(c, a);
        unsafe { self.rt.CreateSolidColorBrush(&exact(c, a), None).ok() }
    }

    pub fn hover(&self, r: R) -> bool {
        HOVERS.with(|h| { if let Some(v) = h.borrow_mut().as_mut() { v.push(r) } });
        r.contains(self.mouse)
    }

    pub fn hit(&mut self, r: R, a: A) {
        self.hits.push((r, a));
    }

    pub fn fill(&self, r: R, c: u32, a: f32) {
        if let Some(b) = self.brush(c, a) {
            unsafe { self.rt.FillRectangle(&r.d2d(), &b) };
        }
    }

    /// Seçili yazının zemini (bkz. `select`); yazıdan önce çizilir. `w`: yazının eni.
    pub fn marked(&self, r: R, w: f32) {
        self.fill(R::new(r.x, r.y + r.h / 2.0 - 10.0, w.min(r.w).max(1.0), 20.0), self.accent, 0.45);
    }

    /// Yuvarlak köşeli dolgu; köşe CarlUI'nin yumuşak ölçüsüne iner (`soft`).
    pub fn round(&self, r: R, rad: f32, c: u32, a: f32) {
        self.round_exact(r, soft(r, rad), c, a);
    }

    /// `round`; yarıçap olduğu gibi kalır (önizleme, resim gibi çizimler).
    pub fn round_exact(&self, r: R, rad: f32, c: u32, a: f32) {
        if let Some(b) = self.brush(c, a) {
            unsafe { self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: rad, radiusY: rad }, &b) };
        }
    }

    pub fn outline(&self, r: R, rad: f32, c: u32, a: f32) {
        self.outline_exact(r, soft(r, rad), c, a);
    }

    pub fn outline_exact(&self, r: R, rad: f32, c: u32, a: f32) {
        if let Some(b) = self.brush(c, a) {
            let r = r.inset(0.5);
            unsafe { self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: rad, radiusY: rad }, &b, 1.0, None) };
        }
    }

    /// Cam kart: hafif açık zemin + ince kenar.
    pub fn card(&self, r: R) {
        self.round(r, 6.0, 0xFFFFFF, 0.045);
        self.outline(r, 6.0, 0xFFFFFF, if crate::tone::light() { 0.12 } else { 0.09 });
    }

    /// Pencerenin zemini (bkz. `tone::base`).
    pub fn base(&self, r: R) {
        let (c, a) = crate::tone::base();
        crate::tone::literal(|| self.fill(r, c, a));
    }

    /// Kenar çubuğunun zemini; `base`in üstüne çizilir.
    pub fn side(&self, r: R) {
        let (c, a) = crate::tone::side();
        crate::tone::literal(|| self.fill(r, c, a));
    }

    /// Üstünde durulan ya da seçili satır: vurgunun hafif tonu. `k` 0..1
    /// arasında belirme payıdır.
    pub fn row(&self, r: R, k: f32) {
        self.round(r, 4.0, self.accent, if crate::tone::light() { 0.20 } else { 0.30 } * k);
    }

    pub fn text(&self, s: &str, r: R, size: f32, bold: bool, c: u32, a: f32, align: Align) {
        if unseen(r) {
            return;
        }
        let (Some(f), Some(b)) = (self.fonts.get(size, bold, align, false), self.pen(c, a)) else { return };
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.rt.DrawText(&w, &f, &r.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) };
    }

    pub fn glyph(&self, g: char, r: R, size: f32, c: u32, a: f32) {
        if unseen(r) {
            return;
        }
        let (Some(f), Some(b)) = (self.fonts.get(size, false, Align::Center, true), self.pen(c, a)) else { return };
        let w: Vec<u16> = carlui_core::os::glyph(g).to_string().encode_utf16().collect();
        unsafe { self.rt.DrawText(&w, &f, &r.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) };
    }

    /// Glifi merkezi etrafında `deg` derece döndürerek çizer (açılır ok).
    pub fn glyph_rot(&self, g: char, r: R, size: f32, c: u32, a: f32, deg: f32) {
        unsafe {
            let mut old = windows::Foundation::Numerics::Matrix3x2::default();
            self.rt.GetTransform(&mut old);
            let rot = windows::Foundation::Numerics::Matrix3x2::rotation(deg, r.x + r.w / 2.0, r.y + r.h / 2.0);
            self.rt.SetTransform(&(rot * old));
            self.glyph(g, r, size, c, a);
            self.rt.SetTransform(&old);
        }
    }

    /// Belge sayfası: her temada beyaz kâğıt. Açık temada beyaz camdan yumuşak
    /// gölge ve ince kenarla ayrılır.
    pub fn paper(&self, r: R) {
        let light = crate::tone::light();
        // Koyu kâğıtta sayfa koyu gri olur; gölge yine siyah kalır.
        let page = if crate::tone::is_night() { crate::tone::night_color(0xFFFFFF) } else { 0xFFFFFF };
        crate::tone::night(false, || {
            self.fill(R::new(r.x + 2.0, r.y + 3.0, r.w, r.h), 0x000000, if light { 0.10 } else { 0.35 });
            self.fill(r, page, 1.0);
            if light {
                self.outline(r, 0.0, 0x141826, 0.12);
            }
        });
    }

    /// Kaydırıcı topuzu: her temada beyaz; açık temada ince kenarla seçilir.
    pub fn knob(&self, x: f32, y: f32, k: f32) {
        let r = R::new(x - k, y - k, k * 2.0, k * 2.0);
        crate::tone::literal(|| {
            self.round(r, k, 0xFFFFFF, 0.95);
            if crate::tone::light() {
                self.outline(r, k, 0x141826, 0.28);
            }
        });
    }

    /// Satır içi küçük anahtar (etiketsiz). Kapalıyken soluk. Topuz kayar,
    /// renk yumuşakça dolar; üstüne gelince topuz hafifçe büyür.
    pub fn switch(&mut self, x: f32, y: f32, on: bool, enabled: bool, act: A) {
        let sw = R::new(x, y, 34.0, 18.0);
        let k = if enabled { 1.0 } else { 0.35 };
        let hover = enabled && self.hover(sw.inset(-4.0));
        let id = tween::at("sw", x, y);
        let t = tween::to(id, if on { 1.0 } else { 0.0 }, 16.0);
        let hv = tween::to(id ^ 1, if hover { 1.0 } else { 0.0 }, 20.0);
        // Kapalı zemin → vurgu rengi geçişi.
        self.round(sw, 9.0, 0xFFFFFF, (0.05 + 0.09 * hv) * (1.0 - t) * k);
        self.outline(sw, 9.0, 0xFFFFFF, 0.35 * (1.0 - t) * k);
        if t > 0.0 {
            self.round(sw, 9.0, self.accent, (1.0 - 0.15 * hv) * t * k);
        }
        let ks = 10.0 + 2.0 * hv;
        let kx = sw.x + 4.0 + 16.0 * t - (ks - 10.0) / 2.0;
        let kc = mix(TEXT, 0x000000, t);
        self.round(R::new(kx, sw.y + 9.0 - ks / 2.0, ks, ks), ks / 2.0, kc, (0.6 + 0.25 * t) * k.max(t));
        if enabled {
            self.hit(sw.inset(-4.0), act);
        }
    }

    /// 0..100 değerlerden alan grafiği (sağ uç = şimdi), ızgara çizgileriyle.
    /// `cap`: grafiğin tam genişliğinde gösterilecek örnek sayısı.
    pub fn graph(&self, cap: usize, r: R, values: &std::collections::VecDeque<f32>, color: u32) {
        self.round(r, 6.0, 0x000000, 0.18);
        for i in 1..4 {
            let y = r.y + r.h * i as f32 / 4.0;
            self.fill(R::new(r.x, y, r.w, 1.0), 0xFFFFFF, 0.05);
        }
        self.outline(r, 6.0, 0xFFFFFF, 0.07);
        if values.len() < 2 {
            return;
        }
        let n = cap.max(2) as f32 - 1.0;
        let pt = |i: usize, v: f32| D2D_POINT_2F { x: r.x + r.w - (values.len() - 1 - i) as f32 / n * r.w, y: r.y + r.h - v.clamp(0.0, 100.0) / 100.0 * (r.h - 2.0) - 1.0 };
        unsafe {
            let Ok(factory) = self.rt.GetFactory() else { return };
            let (Ok(area), Ok(line)) = (factory.CreatePathGeometry(), factory.CreatePathGeometry()) else { return };
            for (geo, closed) in [(&area, true), (&line, false)] {
                let Ok(sink) = geo.Open() else { continue };
                let first = pt(0, values[0]);
                sink.BeginFigure(if closed { D2D_POINT_2F { x: first.x, y: r.bottom() } } else { first }, if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                if closed {
                    sink.AddLine(first);
                }
                for (i, v) in values.iter().enumerate().skip(1) {
                    sink.AddLine(pt(i, *v));
                }
                if closed {
                    sink.AddLine(D2D_POINT_2F { x: r.right(), y: r.bottom() });
                }
                sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                let _ = sink.Close();
            }
            self.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let color = crate::tone::mark(color);
            if let Some(b) = self.brush(color, 0.22) {
                self.rt.FillGeometry(&area, &b, None);
            }
            if let Some(b) = self.brush(color, 0.95) {
                self.rt.DrawGeometry(&line, &b, 1.6, None);
            }
            self.rt.PopAxisAlignedClip();
        }
    }

    /// Çokgen / çoklu çizgi: `fill` (renk, saydamlık), `stroke` (renk, saydamlık, kalınlık).
    pub fn poly(&self, pts: &[(f32, f32)], closed: bool, fill: Option<(u32, f32)>, stroke: Option<(u32, f32, f32)>) {
        if pts.len() < 2 {
            return;
        }
        unsafe {
            let Ok(factory) = self.rt.GetFactory() else { return };
            let Ok(geo) = factory.CreatePathGeometry() else { return };
            let Ok(sink) = geo.Open() else { return };
            let p = |(x, y): (f32, f32)| D2D_POINT_2F { x, y };
            sink.BeginFigure(p(pts[0]), if fill.is_some() { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            for q in &pts[1..] {
                sink.AddLine(p(*q));
            }
            sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            if sink.Close().is_err() {
                return;
            }
            if let Some((c, a)) = fill {
                if let Some(b) = self.brush(c, a) {
                    self.rt.FillGeometry(&geo, &b, None);
                }
            }
            if let Some((c, a, w)) = stroke {
                if let Some(b) = self.brush(c, a) {
                    self.rt.DrawGeometry(&geo, &b, w, None);
                }
            }
        }
    }

    /// Yatay doluluk çubuğu (0..1).
    pub fn bar(&self, r: R, frac: f32, color: u32) {
        self.round(r, r.h / 2.0, 0xFFFFFF, 0.08);
        let w = (r.w * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { r.h } else { 0.0 });
        if w > 0.0 {
            self.round(R::new(r.x, r.y, w, r.h), r.h / 2.0, crate::tone::mark(color), 0.9);
        }
    }

    /// Düğme; `danger` kırmızı yazı.
    pub fn button(&mut self, r: R, glyph: Option<char>, label: &str, act: A, enabled: bool, danger: bool) {
        let h = tween::to(tween::at("btn", r.x, r.y), if enabled && self.hover(r) { 1.0 } else { 0.0 }, 18.0);
        self.round(r, 6.0, 0xFFFFFF, 0.06);
        if h > 0.0 {
            self.round(r, 6.0, self.accent, 0.22 * h);
        }
        self.outline(r, 6.0, if h > 0.0 { mix(0xFFFFFF, self.accent, h) } else { 0xFFFFFF }, 0.08 + 0.25 * h);
        let a = if enabled { 0.92 } else { 0.35 };
        let c = if danger && enabled { RED } else { TEXT };
        let tw = self.fonts.width(label, 13.0, false);
        let gw = if glyph.is_some() { 22.0 } else { 0.0 };
        let x = r.x + (r.w - tw - gw) / 2.0;
        if let Some(g) = glyph {
            self.glyph(g, R::new(x, r.y, 18.0, r.h), 13.0, c, a);
        }
        self.text(label, R::new(x + gw, r.y, tw + 4.0, r.h), 13.0, false, c, a, Align::Left);
        if enabled {
            self.hit(r, act);
        }
    }

    /// Anahtar (switch) + etiket; tıklanabilir alan ikisini de kapsar.
    pub fn toggle(&mut self, x: f32, y: f32, label: &str, on: bool, act: A) -> f32 {
        let sw = R::new(x, y + 4.0, 36.0, 18.0);
        let tw = self.fonts.width(label, 13.0, false);
        let all = R::new(x, y, 36.0 + 10.0 + tw, 26.0);
        if on {
            self.round(sw, 9.0, self.accent, 1.0);
        } else {
            self.round(sw, 9.0, 0xFFFFFF, if self.hover(all) { 0.16 } else { 0.08 });
            self.outline(sw, 9.0, 0xFFFFFF, 0.45);
        }
        let k = if on { sw.x + 21.0 } else { sw.x + 4.0 };
        self.round(R::new(k, sw.y + 4.0, 10.0, 10.0), 5.0, if on { 0x000000 } else { TEXT }, if on { 0.85 } else { 0.8 });
        self.text(label, R::new(x + 46.0, y, tw + 4.0, 26.0), 13.0, false, TEXT, 0.9, Align::Left);
        self.hit(all, act);
        all.w
    }

    /// Bölümlü seçici; seçili olan vurgu renginde. Vurgu seçenekler arasında
    /// kayar, üstüne gelinen hücre yumuşakça aydınlanır.
    pub fn segments(&mut self, r: R, items: &[(&str, A)], selected: usize) {
        self.segments_lead(r, items, selected, &[], &|_, _, _| {});
    }

    /// `segments`; her hücrenin yazısının soluna `lead_w[i]` genişliğinde bir
    /// simge alanı ayrılır (0 ya da eksik: yok) ve `draw(painter, i, alan)`
    /// o alana çizer. Simge + yazı hücrede birlikte ortalanır.
    pub fn segments_lead(&mut self, r: R, items: &[(&str, A)], selected: usize, lead_w: &[f32], draw: &dyn Fn(&Self, usize, R)) {
        self.round(r, 6.0, 0xFFFFFF, 0.06);
        self.outline(r, 6.0, 0xFFFFFF, 0.08);
        let w = r.w / items.len() as f32;
        let id = tween::at("seg", r.x, r.y);
        let has = selected < items.len();
        let pos = tween::to(id, if has { selected as f32 } else { -1.0 }, 15.0);
        let vis = tween::to(id ^ 1, if has { 1.0 } else { 0.0 }, 15.0);
        for (i, _) in items.iter().enumerate() {
            let cell = R::new(r.x + w * i as f32, r.y, w, r.h).inset(3.0);
            let hv = tween::to(id ^ (i as u64 + 7) << 8, if self.hover(cell) && i != selected { 1.0 } else { 0.0 }, 20.0);
            if hv > 0.0 {
                self.row(cell, 0.7 * hv);
            }
        }
        if vis > 0.0 && pos >= 0.0 {
            let pill = R::new(r.x + w * pos, r.y, w, r.h).inset(3.0);
            self.round(pill, 4.0, self.accent, 0.9 * vis);
        }
        for (i, (label, act)) in items.iter().enumerate() {
            let cell = R::new(r.x + w * i as f32, r.y, w, r.h).inset(3.0);
            // Yazı rengi vurgu altına girdikçe koyulaşır.
            let under = (1.0 - (pos - i as f32).abs()).clamp(0.0, 1.0) * vis;
            let lead = lead_w.get(i).copied().unwrap_or(0.0);
            if lead > 0.0 {
                const GAP: f32 = 6.0;
                // Hep kalın ölçülür: seçim değişince grup kaymasın.
                let group = lead + GAP + self.fonts.width(label, 13.0, true);
                let x0 = cell.x + ((cell.w - group) / 2.0).max(0.0);
                draw(self, i, R::new(x0, cell.y, lead, cell.h));
                let tr = R::new(x0 + lead + GAP, cell.y, (cell.right() - x0 - lead - GAP).max(0.0), cell.h);
                self.text(label, tr, 13.0, i == selected, mix(TEXT, 0x000000, under), 0.9, Align::Left);
            } else {
                self.text(label, cell, 13.0, i == selected, mix(TEXT, 0x000000, under), 0.9, Align::Center);
            }
            self.hit(cell, act.clone());
        }
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::wrap;

    #[test]
    fn wraps_words_and_breaks_long_ones() {
        let w = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap("aa bb cc dd", 5.0, w), vec!["aa bb", "cc dd"]);
        assert_eq!(wrap("C:/uzun/yol x", 4.0, w), vec!["C:/u", "zun/", "yol", "x"]);
        assert!(wrap("   ", 10.0, w).is_empty());
    }
}
