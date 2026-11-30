//! Bu modül "fotoğrafı açtığım yerde basitçe düzenleyebileyim" isteğini
//! çözüyor: Photoshop'un sade bir hali. Belge, tuval boyutunda bir yığın
//! katmandan oluşur (alttan üste); her katmanın kendi konumu, görünürlüğü ve
//! opaklığı vardır. Araçlar etkin katmanda çalışır ve seçim varsa yalnızca
//! seçili alanı etkiler.
//!
//! **Geri al:** belge (`Doc`) ucuz kopyalanır: katman pikselleri `Arc` içinde
//! durur, değişen katman yazılırken kopyalanır (copy-on-write). Böylece her
//! geri alma adımı yalnızca o adımda değişen katmanın belleğini tutar.
//!
//! **GPU:** her katman piksel değişince yeni bir `gen` numarası alır; çizim
//! tarafı bitmap'in numarası tutmuyorsa yükler. Fırça darbesinde yalnızca
//! değişen dikdörtgen yüklenir.

pub mod ai;
pub mod ops;
pub mod save;

use ops::{Adjust, Mask, Rect, Sel};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

static GEN: AtomicU64 = AtomicU64::new(1);

pub fn next_gen() -> u64 {
    GEN.fetch_add(1, Ordering::Relaxed)
}

/// Geri alma adımı sınırı.
const UNDO_MAX: usize = 30;

#[derive(Clone)]
pub struct Layer {
    pub id: u64,
    pub gen: u64,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    /// Düz (ön-çarpılmamış) BGRA.
    pub px: Arc<Vec<u8>>,
    pub visible: bool,
    pub opacity: f32,
}

impl Layer {
    pub fn new(name: String, x: i32, y: i32, w: u32, h: u32, px: Vec<u8>) -> Self {
        Self { id: next_gen(), gen: next_gen(), name, x, y, w, h, px: Arc::new(px), visible: true, opacity: 1.0 }
    }

    /// Yazmak için pikseller (gerekirse kopyalanır) ve yeni sürüm numarası.
    pub fn px_mut(&mut self) -> &mut Vec<u8> {
        self.gen = next_gen();
        Arc::make_mut(&mut self.px)
    }

    pub fn sel<'a>(&self, m: Option<&'a Mask>) -> Sel<'a> {
        Sel { mask: m, ox: self.x as i64, oy: self.y as i64 }
    }

    /// Tuval noktası → katman pikseli (katmanın dışındaysa None).
    pub fn local(&self, cx: f32, cy: f32) -> Option<(u32, u32)> {
        let (x, y) = ((cx - self.x as f32).floor(), (cy - self.y as f32).floor());
        (x >= 0.0 && y >= 0.0 && (x as u32) < self.w && (y as u32) < self.h).then_some((x as u32, y as u32))
    }
}

#[derive(Clone)]
pub struct Doc {
    pub cw: u32,
    pub ch: u32,
    /// Alttan üste.
    pub layers: Vec<Layer>,
    pub active: usize,
    pub sel: Option<Arc<Mask>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Move,
    Hand,
    Rect,
    Ellipse,
    Wand,
    Brush,
    Eraser,
    MagicEraser,
    Recolor,
    Picker,
}

impl Tool {
    pub const ALL: [Tool; 10] = [Tool::Move, Tool::Hand, Tool::Rect, Tool::Ellipse, Tool::Wand, Tool::Brush, Tool::Eraser, Tool::MagicEraser, Tool::Recolor, Tool::Picker];

    pub fn glyph(self) -> char {
        match self {
            Tool::Move => '\u{E759}',
            Tool::Hand => '\u{E7C9}',
            Tool::Rect => '\u{EF20}',
            Tool::Ellipse => '\u{EA3A}',
            Tool::Wand => '\u{E734}',
            Tool::Brush => '\u{E76D}',
            Tool::Eraser => '\u{E75C}',
            Tool::MagicEraser => '\u{EF1F}',
            Tool::Recolor => '\u{E790}',
            Tool::Picker => '\u{EF3C}',
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Move => t!("Taşı", "Move"),
            Tool::Hand => t!("El (kaydır)", "Hand (pan)"),
            Tool::Rect => t!("Dikdörtgen seçim", "Rectangle select"),
            Tool::Ellipse => t!("Elips seçim", "Ellipse select"),
            Tool::Wand => t!("Sihirli değnek", "Magic wand"),
            Tool::Brush => t!("Fırça", "Brush"),
            Tool::Eraser => t!("Silgi", "Eraser"),
            Tool::MagicEraser => t!("Sihirli silgi", "Magic eraser"),
            Tool::Recolor => t!("Renk değiştirici", "Color replace"),
            Tool::Picker => t!("Damlalık", "Eyedropper"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Tool::Move => t!("Etkin katmanı sürükleyerek taşı.", "Drag to move the active layer."),
            Tool::Hand => t!("Sürükleyerek görüntüyü kaydır (her araçta Boşluk tuşuyla da olur).", "Drag to pan (Space works with any tool)."),
            Tool::Rect | Tool::Ellipse => t!("Sürükleyerek seç. Shift: ekle, Alt: çıkar.", "Drag to select. Shift: add, Alt: subtract."),
            Tool::Wand => t!("Benzer renkli alanı seçer. Shift: ekle, Alt: çıkar.", "Selects similar colors. Shift: add, Alt: subtract."),
            Tool::Brush => t!("Seçili renkle boya. Seçim varsa yalnızca içine.", "Paint with the color; stays inside the selection."),
            Tool::Eraser => t!("Etkin katmanı saydam yap.", "Make the active layer transparent."),
            Tool::MagicEraser => t!("Tıklanan renkteki alanı tek seferde siler; düz arka planlar için.", "Erases the clicked color area in one go; good for plain backgrounds."),
            Tool::Recolor => t!("Tıkladığın rengi seçili renge çevirir; gölgeler korunur.", "Turns the clicked color into the chosen color, keeping shading."),
            Tool::Picker => t!("Resimden renk al.", "Pick a color from the image."),
        }
    }
}

/// Düzenleyicide sürüklenebilen değerler.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum P {
    Size,
    Hardness,
    Opacity,
    Tol,
    Hue,
    Sat,
    Light,
    Contrast,
    Temp,
    LayerOpacity,
}

impl P {
    pub fn range(self) -> (f32, f32) {
        match self {
            P::Size => (1.0, 400.0),
            P::Hardness | P::Opacity | P::LayerOpacity => (0.0, 100.0),
            P::Tol => (0.0, 100.0),
            P::Hue => (-180.0, 180.0),
            P::Sat | P::Light | P::Contrast | P::Temp => (-100.0, 100.0),
        }
    }
}

pub struct Editor {
    pub path: PathBuf,
    pub doc: Doc,
    pub undo: Vec<Doc>,
    pub redo: Vec<Doc>,
    pub modified: bool,
    pub tool: Tool,
    /// Düz RGB (0xRRGGBB).
    pub color: u32,
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub tol: f32,
    pub contiguous: bool,
    pub adj: Adjust,
    /// Ayarlama önizlemesi: (katman id, sürüm, pikseller).
    pub preview: Option<(u64, u64, Vec<u8>)>,
    pub ai: Option<ai::Job>,
    /// Kısa durum iletisi (kaydedildi, hata…) ve zamanı.
    pub toast: Option<(String, std::time::Instant)>,
}

impl Editor {
    /// Düz BGRA pikselli tek katmanlı belge.
    pub fn new(path: PathBuf, w: u32, h: u32, px: Vec<u8>) -> Self {
        let name = t!("Arka plan", "Background").to_string();
        Self {
            path,
            doc: Doc { cw: w, ch: h, layers: vec![Layer::new(name, 0, 0, w, h, px)], active: 0, sel: None },
            undo: Vec::new(),
            redo: Vec::new(),
            modified: false,
            tool: Tool::Brush,
            color: 0xE04848,
            size: 24.0,
            hardness: 80.0,
            opacity: 100.0,
            tol: 25.0,
            contiguous: true,
            adj: Adjust::default(),
            preview: None,
            ai: None,
            toast: None,
        }
    }

    pub fn layer(&self) -> Option<&Layer> {
        self.doc.layers.get(self.doc.active)
    }

    pub fn layer_mut(&mut self) -> Option<&mut Layer> {
        self.doc.layers.get_mut(self.doc.active)
    }

    /// Değişiklikten önce çağrılır: geri alma adımı.
    pub fn checkpoint(&mut self) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.modified = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(d) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.doc, d));
        self.preview = None;
        self.modified = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(d) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.doc, d));
        self.preview = None;
        self.modified = true;
        true
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), std::time::Instant::now()));
    }

    pub fn bgr(&self) -> [u8; 3] {
        [(self.color & 0xFF) as u8, (self.color >> 8 & 0xFF) as u8, (self.color >> 16 & 0xFF) as u8]
    }

    pub fn get(&self, p: P) -> f32 {
        match p {
            P::Size => self.size,
            P::Hardness => self.hardness,
            P::Opacity => self.opacity,
            P::Tol => self.tol,
            P::Hue => self.adj.hue,
            P::Sat => self.adj.sat,
            P::Light => self.adj.light,
            P::Contrast => self.adj.contrast,
            P::Temp => self.adj.temp,
            P::LayerOpacity => self.layer().map(|l| l.opacity * 100.0).unwrap_or(100.0),
        }
    }

    pub fn set(&mut self, p: P, v: f32) {
        let (lo, hi) = p.range();
        let v = v.clamp(lo, hi).round();
        match p {
            P::Size => self.size = v,
            P::Hardness => self.hardness = v,
            P::Opacity => self.opacity = v,
            P::Tol => self.tol = v,
            P::Hue => self.adj.hue = v,
            P::Sat => self.adj.sat = v,
            P::Light => self.adj.light = v,
            P::Contrast => self.adj.contrast = v,
            P::Temp => self.adj.temp = v,
            P::LayerOpacity => {
                if let Some(l) = self.layer_mut() {
                    l.opacity = v / 100.0;
                }
            }
        }
    }

    /// Ayarlama önizlemesini günceller (değerler değiştiyse).
    pub fn refresh_preview(&mut self) {
        if self.adj.is_zero() {
            self.preview = None;
            return;
        }
        let Some(l) = self.layer() else { return };
        let out = ops::adjust(&l.px, l.w, l.h, &self.adj, &l.sel(self.doc.sel.as_deref()));
        self.preview = Some((l.id, next_gen(), out));
    }

    pub fn apply_adjust(&mut self) {
        if self.adj.is_zero() {
            return;
        }
        self.refresh_preview();
        let Some((id, _, px)) = self.preview.take() else { return };
        self.checkpoint();
        if let Some(l) = self.doc.layers.iter_mut().find(|l| l.id == id) {
            *l.px_mut() = px;
        }
        self.adj = Adjust::default();
    }

    pub fn reset_adjust(&mut self) {
        self.adj = Adjust::default();
        self.preview = None;
    }

    // --- Seçim ---

    pub fn select(&mut self, m: Mask, add: bool, sub: bool) {
        self.checkpoint();
        let m = match (&self.doc.sel, add, sub) {
            (Some(old), true, _) | (Some(old), _, true) => {
                let mut o = (**old).clone();
                o.combine(&m, add);
                o
            }
            _ => m,
        };
        self.doc.sel = if m.is_empty() { None } else { Some(Arc::new(m)) };
        self.preview = None;
    }

    pub fn select_all(&mut self) {
        let m = Mask::rect(self.doc.cw, self.doc.ch, (0, 0, self.doc.cw, self.doc.ch));
        self.select(m, false, false);
    }

    pub fn deselect(&mut self) {
        if self.doc.sel.is_some() {
            self.checkpoint();
            self.doc.sel = None;
            self.preview = None;
        }
    }

    pub fn invert_sel(&mut self) {
        let mut m = self.doc.sel.as_deref().cloned().unwrap_or_else(|| Mask::empty(self.doc.cw, self.doc.ch));
        m.invert();
        self.checkpoint();
        self.doc.sel = if m.is_empty() { None } else { Some(Arc::new(m)) };
        self.preview = None;
    }

    pub fn feather_sel(&mut self, r: u32) {
        let Some(m) = self.doc.sel.as_deref().cloned() else { return };
        let mut m = m;
        m.feather(r);
        self.checkpoint();
        self.doc.sel = Some(Arc::new(m));
    }

    /// Sihirli değnek: etkin katmanda (cx, cy) tuval noktası.
    pub fn wand(&mut self, cx: f32, cy: f32, add: bool, sub: bool) {
        let Some(l) = self.layer() else { return };
        let Some((x, y)) = l.local(cx, cy) else { return };
        let lm = ops::wand(&l.px, l.w, l.h, x, y, self.tol / 100.0, self.contiguous);
        let mut m = Mask::empty(self.doc.cw, self.doc.ch);
        // Katman maskesini tuvale yerleştir.
        for ly in 0..l.h as i64 {
            let cy = ly + l.y as i64;
            if cy < 0 || cy >= self.doc.ch as i64 {
                continue;
            }
            for lx in 0..l.w as i64 {
                let cx = lx + l.x as i64;
                if cx >= 0 && cx < self.doc.cw as i64 {
                    m.a[(cy * self.doc.cw as i64 + cx) as usize] = lm[(ly * l.w as i64 + lx) as usize];
                }
            }
        }
        self.select(m, add, sub);
    }

    /// Seçili alanı etkin katmandan siler; seçim yoksa hiçbir şey yapmaz.
    pub fn delete_sel(&mut self) -> bool {
        let Some(m) = self.doc.sel.clone() else { return false };
        self.checkpoint();
        let Some(l) = self.layer_mut() else { return false };
        let (w, h) = (l.w, l.h);
        let sel = l.sel(Some(&m));
        let mut px = (*l.px).clone();
        ops::erase_sel(&mut px, w, h, &sel);
        *l.px_mut() = px;
        true
    }

    /// Tıklanan renkteki alanı siler (yumuşak kenarlı).
    pub fn magic_erase(&mut self, cx: f32, cy: f32) {
        let Some(l) = self.layer() else { return };
        let Some((x, y)) = l.local(cx, cy) else { return };
        let lm = ops::wand(&l.px, l.w, l.h, x, y, self.tol / 100.0, self.contiguous);
        let mut m = Mask { w: l.w, h: l.h, a: lm };
        m.feather(1);
        // Var olan seçim de sınırlasın.
        let outer = self.doc.sel.clone();
        let (lxo, lyo) = (l.x as i64, l.y as i64);
        if let Some(o) = &outer {
            for yy in 0..m.h as i64 {
                for xx in 0..m.w as i64 {
                    let i = (yy * m.w as i64 + xx) as usize;
                    m.a[i] = (m.a[i] as u32 * o.get(xx + lxo, yy + lyo) as u32 / 255) as u8;
                }
            }
        }
        self.checkpoint();
        let Some(l) = self.layer_mut() else { return };
        let (w, h) = (l.w, l.h);
        let mut px = (*l.px).clone();
        ops::erase_sel(&mut px, w, h, &Sel { mask: Some(&m), ox: 0, oy: 0 });
        *l.px_mut() = px;
    }

    /// Renk değiştirici: tıklanan rengi seçili renge çevirir.
    pub fn recolor(&mut self, cx: f32, cy: f32) {
        let Some(l) = self.layer() else { return };
        let Some((x, y)) = l.local(cx, cy) else { return };
        let i = (y as usize * l.w as usize + x as usize) * 4;
        let sample = [l.px[i], l.px[i + 1], l.px[i + 2]];
        let target = self.bgr();
        let (w, h, tol) = (l.w, l.h, self.tol / 100.0);
        let m = self.doc.sel.clone();
        let mut px = (*l.px).clone();
        let sel = l.sel(m.as_deref());
        if ops::replace_color(&mut px, w, h, sample, target, tol, &sel).is_some() {
            self.checkpoint();
            if let Some(l) = self.layer_mut() {
                *l.px_mut() = px;
            }
        }
    }

    /// Görünen katmanların (cx, cy)'deki birleşik rengi.
    pub fn pick(&mut self, cx: f32, cy: f32) {
        let (x, y) = (cx.floor() as i32, cy.floor() as i32);
        if x < 0 || y < 0 || x >= self.doc.cw as i32 || y >= self.doc.ch as i32 {
            return;
        }
        let parts: Vec<ops::Part> = self
            .doc
            .layers
            .iter()
            .filter(|l| l.visible)
            .filter_map(|l| {
                let (lx, ly) = (x - l.x, y - l.y);
                (lx >= 0 && ly >= 0 && (lx as u32) < l.w && (ly as u32) < l.h).then(|| ops::Part { px: &l.px[(ly as usize * l.w as usize + lx as usize) * 4..][..4], w: 1, h: 1, x: 0, y: 0, opacity: l.opacity })
            })
            .collect();
        let p = ops::flatten(1, 1, &parts);
        if p[3] > 0 {
            self.color = (p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32;
        }
    }

    // --- Katmanlar ---

    pub fn add_layer(&mut self, l: Layer) {
        self.checkpoint();
        let i = (self.doc.active + 1).min(self.doc.layers.len());
        self.doc.layers.insert(i, l);
        self.doc.active = i;
        self.preview = None;
    }

    pub fn new_layer(&mut self) {
        let n = self.doc.layers.len() + 1;
        let (w, h) = (self.doc.cw, self.doc.ch);
        self.add_layer(Layer::new(t!(format!("Katman {n}"), format!("Layer {n}")), 0, 0, w, h, vec![0; w as usize * h as usize * 4]));
    }

    pub fn duplicate(&mut self) {
        let Some(l) = self.layer() else { return };
        let mut c = Layer::new(format!("{} {}", l.name, t!("kopya", "copy")), l.x, l.y, l.w, l.h, Vec::new());
        c.px = l.px.clone();
        c.opacity = l.opacity;
        self.add_layer(c);
    }

    /// Seçili alanı yeni katmana kopyalar (Ctrl+J).
    pub fn sel_to_layer(&mut self) {
        let Some(l) = self.layer() else { return };
        let Some(m) = self.doc.sel.clone() else { return self.duplicate() };
        let mut px = (*l.px).clone();
        ops::keep_sel(&mut px, l.w, l.h, &l.sel(Some(&m)));
        let c = Layer::new(format!("{} {}", l.name, t!("seçim", "selection")), l.x, l.y, l.w, l.h, px);
        self.add_layer(c);
        self.doc.sel = None;
    }

    pub fn delete_layer(&mut self) {
        if self.doc.layers.len() <= 1 {
            return;
        }
        self.checkpoint();
        self.doc.layers.remove(self.doc.active);
        self.doc.active = self.doc.active.min(self.doc.layers.len() - 1);
        self.preview = None;
    }

    /// `up`: bir üste (öne) taşı.
    pub fn move_layer(&mut self, up: bool) {
        let i = self.doc.active;
        let j = if up { i + 1 } else { i.wrapping_sub(1) };
        if j >= self.doc.layers.len() {
            return;
        }
        self.checkpoint();
        self.doc.layers.swap(i, j);
        self.doc.active = j;
    }

    /// Etkin katmanı altındakiyle birleştirir.
    pub fn merge_down(&mut self) {
        let i = self.doc.active;
        if i == 0 || i >= self.doc.layers.len() {
            return;
        }
        let (a, b) = (&self.doc.layers[i - 1], &self.doc.layers[i]);
        // İki katmanı kapsayan dikdörtgen.
        let x0 = a.x.min(b.x);
        let y0 = a.y.min(b.y);
        let x1 = (a.x + a.w as i32).max(b.x + b.w as i32);
        let y1 = (a.y + a.h as i32).max(b.y + b.h as i32);
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        fn part<'a>(l: &'a Layer, op: f32, x0: i32, y0: i32) -> ops::Part<'a> { ops::Part { px: &l.px, w: l.w, h: l.h, x: l.x - x0, y: l.y - y0, opacity: if l.visible { op } else { 0.0 } } }
        let px = ops::flatten(w, h, &[part(a, a.opacity, x0, y0), part(b, b.opacity, x0, y0)]);
        let mut m = Layer::new(a.name.clone(), x0, y0, w, h, px);
        m.visible = a.visible || b.visible;
        self.checkpoint();
        self.doc.layers.splice(i - 1..=i, [m]);
        self.doc.active = i - 1;
        self.preview = None;
    }

    pub fn toggle_visible(&mut self, i: usize) {
        if i < self.doc.layers.len() {
            self.checkpoint();
            let l = &mut self.doc.layers[i];
            l.visible = !l.visible;
        }
    }

    /// Tuvali seçimin sınırlarına kırpar.
    pub fn crop_to_sel(&mut self) {
        let Some(r) = self.doc.sel.as_ref().and_then(|m| m.bbox()) else { return };
        self.crop(r);
    }

    pub fn crop(&mut self, r: Rect) {
        self.checkpoint();
        for l in &mut self.doc.layers {
            l.x -= r.0 as i32;
            l.y -= r.1 as i32;
        }
        self.doc.cw = r.2 - r.0;
        self.doc.ch = r.3 - r.1;
        self.doc.sel = None;
        self.preview = None;
    }

    /// Bütün belgeyi 90° saat yönünde döndürür.
    pub fn rotate(&mut self) {
        self.checkpoint();
        let ch = self.doc.ch as i32;
        for l in &mut self.doc.layers {
            let px = ops::rotate_cw(&l.px, l.w, l.h);
            // Katmanın sol üstü: (x, y) → (ch - y - h, x)
            let (nx, ny) = (ch - l.y - l.h as i32, l.x);
            (l.w, l.h) = (l.h, l.w);
            (l.x, l.y) = (nx, ny);
            *l.px_mut() = px;
        }
        (self.doc.cw, self.doc.ch) = (self.doc.ch, self.doc.cw);
        self.doc.sel = None;
        self.preview = None;
    }

    /// Görünen katmanların birleşimi (tuval boyutunda, düz BGRA).
    pub fn flatten(&self) -> Vec<u8> {
        let parts: Vec<ops::Part> = self.doc.layers.iter().filter(|l| l.visible).map(|l| ops::Part { px: &l.px, w: l.w, h: l.h, x: l.x, y: l.y, opacity: l.opacity }).collect();
        ops::flatten(self.doc.cw, self.doc.ch, &parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed() -> Editor {
        Editor::new(PathBuf::from("x.png"), 4, 2, [0u8, 0, 255, 255].repeat(8))
    }

    #[test]
    fn undo_redo_layers() {
        let mut e = ed();
        e.new_layer();
        assert_eq!(e.doc.layers.len(), 2);
        assert_eq!(e.doc.active, 1);
        assert!(e.undo());
        assert_eq!(e.doc.layers.len(), 1);
        assert!(e.redo());
        assert_eq!(e.doc.layers.len(), 2);
        e.move_layer(false);
        assert_eq!(e.doc.active, 0);
        assert_eq!(e.doc.layers[1].name, t!("Arka plan", "Background"));
    }

    #[test]
    fn copy_on_write_shares_pixels() {
        let mut e = ed();
        e.duplicate();
        assert!(Arc::ptr_eq(&e.doc.layers[0].px, &e.doc.layers[1].px));
        e.doc.layers[1].px_mut()[0] = 9;
        assert_eq!(e.doc.layers[0].px[0], 0);
    }

    #[test]
    fn select_delete_and_crop() {
        let mut e = ed();
        e.select(Mask::rect(4, 2, (0, 0, 2, 2)), false, false);
        assert!(e.delete_sel());
        assert_eq!(e.doc.layers[0].px[3], 0);
        assert_eq!(e.doc.layers[0].px[(2 * 4) + 3], 255);
        e.select(Mask::rect(4, 2, (2, 0, 4, 2)), false, false);
        e.crop_to_sel();
        assert_eq!((e.doc.cw, e.doc.ch), (2, 2));
        assert_eq!(e.doc.layers[0].x, -2);
        let f = e.flatten();
        assert_eq!(&f[0..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn merge_down_flattens_pair() {
        let mut e = ed();
        e.new_layer();
        e.doc.layers[1].px_mut()[0..4].copy_from_slice(&[255, 0, 0, 255]);
        e.merge_down();
        assert_eq!(e.doc.layers.len(), 1);
        assert_eq!(&e.doc.layers[0].px[0..4], &[255, 0, 0, 255]);
        assert_eq!(&e.doc.layers[0].px[4..8], &[0, 0, 255, 255]);
    }

    #[test]
    fn rotate_swaps_canvas() {
        let mut e = ed();
        e.rotate();
        assert_eq!((e.doc.cw, e.doc.ch), (2, 4));
        assert_eq!((e.doc.layers[0].w, e.doc.layers[0].h), (2, 4));
        assert_eq!((e.doc.layers[0].x, e.doc.layers[0].y), (0, 0));
    }

    #[test]
    fn magic_erase_removes_region() {
        let mut e = ed();
        e.magic_erase(0.5, 0.5);
        assert!(e.doc.layers[0].px.chunks_exact(4).all(|p| p[3] < 255));
    }
}
