//! Görüntüleyicinin düzenleme kipi: soldaki araç çubuğu, ortada katmanlı
//! tuval, sağda araç ayarları / seçim / ayarlamalar / yapay zekâ / katmanlar
//! paneli. Belge ve piksel işleri `crate::editor`'da; burada yalnızca çizim,
//! fare-klavye ve GPU eşitlemesi var.
//!
//! **GPU eşitlemesi:** her katmanın bir bitmap'i olur; katmanın sürüm
//! numarası (`gen`) değişince yeniden yüklenir. Fırça darbesinde yalnızca
//! değişen dikdörtgen kopyalanır, böylece büyük fotoğrafta da boyama akıcıdır.
//!
//! Dosyalar:
//! - `input`: Düzenleyicide fare ve klavye olayları
//! - `draw`: Düzenleyicinin çizimi: tuval, araçlar ve sağdaki panel
//! - `dialogs`: Dosya, renk ve model pencereleri; resim okuma (WIC)

use super::*;
use crate::editor::{
    ai,
    ops::{self, Brush, Mask, Rect, Sel, Stroke},
    save, Editor, Layer, Tool, P,
};
use carlui_ui::paint::rgb;
use std::sync::Arc;
use windows::Win32::{Graphics::Imaging::*, System::Com::*};

mod dialogs;
mod draw;
mod input;
use dialogs::*;

const TOOLS_W: f32 = 52.0;
const PANEL_W: f32 = 292.0;
const EBOTTOM: f32 = 40.0;
/// Seçim kaplamasının en uzun kenarı (büyük resimde GPU belleği şişmesin).
const SEL_MAX: f32 = 1024.0;

const SWATCHES: [u32; 10] = [0xFFFFFF, 0x000000, 0xE04848, 0xF08C2E, 0xF5D33D, 0x4CB963, 0x38A9E0, 0x3B5BDB, 0x9C4FD6, 0xE85A9F];

#[derive(Clone, Debug, PartialEq)]
pub enum EdA {
    Canvas,
    Exit,
    Save,
    Undo,
    Redo,
    Rotate,
    Tool(Tool),
    Color,
    Swatch(u32),
    Slider(P),
    Contig,
    SelAll,
    Deselect,
    Invert,
    DelSel,
    SelLayer,
    Crop,
    Feather,
    Apply,
    Reset,
    Ai,
    Layer(usize),
    Vis(usize),
    New,
    Dup,
    DelLayer,
    Up,
    Down,
    Merge,
    Import,
    Fit,
    Actual,
    ZoomIn,
    ZoomOut,
}

struct GLayer {
    bmp: ID2D1Bitmap,
    gen: u64,
    w: u32,
    h: u32,
}

enum Op {
    Stroke { id: u64, st: Stroke },
    Move { id: u64, start: (f32, f32), orig: (i32, i32), was_modified: bool },
    Marquee { start: (f32, f32), cur: (f32, f32), ellipse: bool, add: bool, sub: bool },
    Slider(P),
}

/// Önizlemenin hangi duruma göre hesaplandığı: değişince yeniden hesaplanır.
type PrevKey = (u64, u64, usize, [i32; 5]);

pub(super) struct Ed {
    e: Editor,
    gpu: HashMap<u64, GLayer>,
    prev: Option<(u64, ID2D1Bitmap)>,
    prev_key: Option<PrevKey>,
    prev_at: Option<Instant>,
    sel_bmp: Option<(usize, u32, u32, ID2D1Bitmap)>,
    checker: Option<ID2D1BitmapBrush>,
    rt_id: usize,
    dirty: Option<(u64, Rect)>,
    op: Option<Op>,
    sliders: Vec<(P, R)>,
    scroll: f32,
    content_h: f32,
    panel: R,
    dims: (u32, u32),
    saved: Option<PathBuf>,
}

impl Ed {
    fn new(e: Editor) -> Self {
        Self {
            e,
            gpu: HashMap::new(),
            prev: None,
            prev_key: None,
            prev_at: None,
            sel_bmp: None,
            checker: None,
            rt_id: 0,
            dirty: None,
            op: None,
            sliders: Vec::new(),
            scroll: 0.0,
            content_h: 0.0,
            panel: R::new(0.0, 0.0, 0.0, 0.0),
            dims: (0, 0),
            saved: None,
        }
    }

    pub(super) fn canvas(&self) -> (u32, u32) {
        (self.e.doc.cw, self.e.doc.ch)
    }

    pub(super) fn modified(&self) -> bool {
        self.e.modified
    }

    pub(super) fn cancel_ai(&self) {
        if let Some(j) = &self.e.ai {
            j.cancel();
        }
    }

    pub(super) fn animating(&self) -> bool {
        self.e.toast.as_ref().is_some_and(|t| t.1.elapsed().as_secs_f32() < 3.2)
    }
}

fn bitmap(rt: &ID2D1RenderTarget, w: u32, h: u32, data: &[u8]) -> Option<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(data.as_ptr() as _), w * 4, &props) }.ok()
}

fn empty(r: Rect) -> bool {
    r.2 <= r.0 || r.3 <= r.1
}

fn grow(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        Some(a) if !empty(a) => {
            if empty(b) {
                a
            } else {
                ops::union(Some(a), b)
            }
        }
        _ => b,
    }
}

/// Seçim kaplaması: içi vurgu renginde hafif boyalı, kenarı beyaz.
fn sel_overlay(m: &Mask, accent: u32) -> (u32, u32, Vec<u8>) {
    let k = (SEL_MAX / m.w.max(m.h) as f32).min(1.0);
    let (ow, oh) = (((m.w as f32 * k).ceil() as u32).max(1), ((m.h as f32 * k).ceil() as u32).max(1));
    let at = |x: i64, y: i64| -> u8 {
        if x < 0 || y < 0 || x >= ow as i64 || y >= oh as i64 {
            return 0;
        }
        let (sx, sy) = ((x as u64 * m.w as u64 / ow as u64) as usize, (y as u64 * m.h as u64 / oh as u64) as usize);
        m.a[sy * m.w as usize + sx]
    };
    let (r, g, b) = (accent >> 16 & 0xFF, accent >> 8 & 0xFF, accent & 0xFF);
    let mut out = vec![0u8; ow as usize * oh as usize * 4];
    for y in 0..oh as i64 {
        for x in 0..ow as i64 {
            let v = at(x, y);
            if v == 0 {
                continue;
            }
            let o = &mut out[(y as usize * ow as usize + x as usize) * 4..][..4];
            let inside = v >= 128;
            let edge = inside && (at(x - 1, y) < 128 || at(x + 1, y) < 128 || at(x, y - 1) < 128 || at(x, y + 1) < 128);
            if edge {
                o.copy_from_slice(&[235, 235, 235, 235]);
            } else {
                let a = v as u32 * 70 / 255;
                o.copy_from_slice(&[(b * a / 255) as u8, (g * a / 255) as u8, (r * a / 255) as u8, a as u8]);
            }
        }
    }
    (ow, oh, out)
}

/// Kaydırıcı konumu (0..1). Boyut karekök ölçekli: küçük fırçalar ince ayarlanabilsin.
fn slider_t(prm: P, v: f32) -> f32 {
    let (lo, hi) = prm.range();
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    if prm == P::Size {
        t.sqrt()
    } else {
        t
    }
}

fn slider_v(prm: P, t: f32) -> f32 {
    let (lo, hi) = prm.range();
    let t = t.clamp(0.0, 1.0);
    lo + (hi - lo) * if prm == P::Size { t * t } else { t }
}

fn centered(prm: P) -> bool {
    matches!(prm, P::Hue | P::Sat | P::Light | P::Contrast | P::Temp)
}

impl Viewer {
    pub(super) fn editing(&self) -> bool {
        self.ed.is_some()
    }

    pub(super) fn can_edit(&self) -> bool {
        !self.items.is_empty() && !self.is_vid() && !self.failed() && self.raw_dims().is_some()
    }

    pub(super) fn enter_edit(&mut self) {
        if !self.can_edit() || self.editing() {
            return;
        }
        let Some(path) = self.path().cloned() else { return };
        let (mut w, mut h, mut data) = match load_straight(&path) {
            Ok(v) => v,
            Err(e) => {
                carlui_core::warn!("photos: düzenlemek için açılamadı: {e}");
                return;
            }
        };
        // Görüntüleyicide döndürülmüşse düzenleyici de öyle başlar.
        for _ in 0..self.quarter.rem_euclid(4) {
            data = ops::rotate_cw(&data, w, h);
            (w, h) = (h, w);
        }
        carlui_core::info!("photos: düzenleyici {} ({w}×{h})", path.display());
        self.quarter = 0;
        self.cur.a = 0.0;
        self.tgt.a = 0.0;
        self.info_on = false;
        self.drag = None;
        self.leaving = None;
        self.ed = Some(Box::new(Ed::new(Editor::new(path, w, h, data))));
        self.fresh = true;
    }

    /// Düzenleyiciden çıkar; kaydedilmemiş değişiklik varsa sorar. `true` = çıkıldı.
    pub(super) fn leave_edit(&mut self) -> bool {
        let Some(ed) = &self.ed else { return true };
        if ed.e.modified && !self.ask_unsaved() {
            return false;
        }
        let Some(ed) = self.ed.take() else { return true };
        if let Some(j) = &ed.e.ai {
            j.cancel();
        }
        self.drag = None;
        self.fresh = true;
        self.fit = true;
        match ed.saved {
            Some(p) => {
                // Kaydedilen dosya (yeni ya da üzerine yazılmış) listede görünsün.
                self.full.remove(&p);
                self.thumbs.remove(&p);
                let (items, idx) = folder(&p);
                self.items = items;
                self.strip_x = f32::NAN;
                self.idx = usize::MAX;
                self.go(idx, false);
            }
            None => self.request(),
        }
        true
    }

    /// Kaydedilmemiş değişiklik sorusu; `true` = devam edilebilir (kaydedildi ya da atıldı).
    pub(super) fn ask_unsaved(&mut self) -> bool {
        let rows = vec![
            Row::Label(t!("Kaydedilmemiş değişiklikler var", "You have unsaved changes").into(), Icon::Glyph('\u{E7BA}', Some(0xFFB454))),
            Row::Item { id: 1, text: t!("Kaydet…", "Save…").into(), icon: Icon::Glyph('\u{E74E}', None) },
            Row::Item { id: 2, text: t!("Kaydetmeden çık", "Discard changes").into(), icon: Icon::Glyph('\u{E74D}', None) },
            Row::Item { id: 3, text: t!("Vazgeç", "Cancel").into(), icon: Icon::Glyph('\u{E711}', None) },
        ];
        match glassmenu::run(self.hwnd, rows, None, cursor_pos()) {
            Some(1) => self.ed_save(),
            Some(2) => true,
            _ => false,
        }
    }

    fn ed_save(&mut self) -> bool {
        let hwnd = self.hwnd;
        let Some(ed) = self.ed.as_deref_mut() else { return false };
        if ed.op.is_some() {
            return false;
        }
        let src = ed.saved.clone().unwrap_or_else(|| {
            let stem = ed.e.path.file_stem().unwrap_or_default().to_string_lossy().to_string();
            ed.e.path.with_file_name(format!("{stem} - {}.png", t!("düzenlenmiş", "edited")))
        });
        let Some(path) = save_dialog(hwnd, &src) else { return false };
        ed.e.apply_adjust();
        let px = ed.e.flatten();
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        match save::save(&path, ed.e.doc.cw, ed.e.doc.ch, &px) {
            Ok(()) => {
                carlui_core::info!("photos: kaydedildi {}", path.display());
                ed.e.modified = false;
                ed.e.toast(format!("{}: {name}", t!("Kaydedildi", "Saved")));
                ed.saved = Some(path.clone());
                self.full.remove(&path);
                self.thumbs.remove(&path);
                true
            }
            Err(e) => {
                carlui_core::warn!("photos: kaydedilemedi: {e}");
                ed.e.toast(e);
                false
            }
        }
    }

    fn ed_import(&mut self) {
        let Some(p) = open_image_dialog(self.hwnd) else { return };
        let Some(ed) = self.ed.as_deref_mut() else { return };
        let (mut w, mut h, mut px) = match load_straight(&p) {
            Ok(v) => v,
            Err(e) => return ed.e.toast(e),
        };
        let (cw, ch) = ed.canvas();
        if w > cw || h > ch {
            let k = (cw as f32 / w as f32).min(ch as f32 / h as f32);
            let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
            px = ops::resize(&px, w, h, nw, nh);
            (w, h) = (nw, nh);
        }
        let name = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
        ed.e.add_layer(Layer::new(name, (cw as i32 - w as i32) / 2, (ch as i32 - h as i32) / 2, w, h, px));
        ed.e.tool = Tool::Move;
    }

    fn ed_ai(&mut self) {
        let hwnd = self.hwnd;
        let Some(ed) = self.ed.as_deref_mut() else { return };
        if let Some(j) = ed.e.ai.take() {
            j.cancel();
            return;
        }
        let m = ai::model();
        if (!ai::ready(m) || !carlui_ai::store::accepted(m)) && !ask_model(hwnd, m, ai::missing_bytes(m)) {
            return;
        }
        let Some(ed) = self.ed.as_deref_mut() else { return };
        let Some(l) = ed.e.layer() else { return };
        carlui_core::info!("photos: arka plan siliniyor ({}×{})", l.w, l.h);
        ed.e.ai = Some(ai::Job::start(hwnd, l.id, l.w, l.h, l.px.clone()));
    }

    pub(super) fn ed_tick(&mut self) {
        let Some(ed) = self.ed.as_deref_mut() else { return };
        let res = ed.e.ai.as_ref().and_then(|j| j.state.lock().ok().and_then(|mut s| s.result.take()));
        let Some(res) = res else { return };
        let Some(job) = ed.e.ai.take() else { return };
        match res {
            Ok(px) => {
                if ed.e.doc.layers.iter().any(|l| l.id == job.layer && l.w == job.w && l.h == job.h) {
                    ed.e.checkpoint();
                    if let Some(l) = ed.e.doc.layers.iter_mut().find(|l| l.id == job.layer) {
                        *l.px_mut() = px;
                    }
                    ed.e.toast(t!("Arka plan silindi", "Background removed"));
                }
            }
            Err(e) => {
                if !job.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    carlui_core::warn!("photos: arka plan silinemedi: {e}");
                    ed.e.toast(e);
                }
            }
        }
    }

    /// Tuval → ekran dönüşümü: (sol üst x, sol üst y, ölçek DIP/piksel).
    fn ed_xf(&self) -> (f32, f32, f32) {
        let (cw, ch) = self.ed.as_ref().map(|e| e.canvas()).unwrap_or((1, 1));
        let k = self.cur.z / self.s;
        let cx = self.vp.x + self.vp.w / 2.0 + self.cur.ox;
        let cy = self.vp.y + self.vp.h / 2.0 + self.cur.oy;
        (cx - cw as f32 * k / 2.0, cy - ch as f32 * k / 2.0, k)
    }

    fn to_canvas(&self, at: (f32, f32)) -> (f32, f32) {
        let (x0, y0, k) = self.ed_xf();
        ((at.0 - x0) / k, (at.1 - y0) / k)
    }
}
