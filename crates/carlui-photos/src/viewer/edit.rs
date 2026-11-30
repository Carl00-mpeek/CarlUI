//! Görüntüleyicinin düzenleme kipi: soldaki araç çubuğu, ortada katmanlı
//! tuval, sağda araç ayarları / seçim / ayarlamalar / yapay zekâ / katmanlar
//! paneli. Belge ve piksel işleri `crate::editor`'da; burada yalnızca çizim,
//! fare-klavye ve GPU eşitlemesi var.
//!
//! **GPU eşitlemesi:** her katmanın bir bitmap'i olur; katmanın sürüm
//! numarası (`gen`) değişince yeniden yüklenir. Fırça darbesinde yalnızca
//! değişen dikdörtgen kopyalanır, böylece büyük fotoğrafta da boyama akıcıdır.

use super::*;
use crate::editor::{
    ai,
    ops::{self, Brush, Mask, Rect, Sel, Stroke},
    save, Editor, Layer, Tool, P,
};
use carlui_ui::paint::rgb;
use std::sync::Arc;
use windows::Win32::{Graphics::Imaging::*, System::Com::*};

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

fn cursor_pos() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

fn wic() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()
}

/// Resmi düz BGRA olarak açar (en uzun kenar en çok 8192).
fn load_straight(path: &Path) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    let f = wic().ok_or("WIC")?;
    let px = crate::decode::decode(&f, path, false)?;
    let mut data = px.data;
    ops::unpremultiply(&mut data);
    Ok((px.w, px.h, data))
}

fn save_dialog(owner: HWND, def: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    let mut buf = vec![0u16; 4096];
    let init: Vec<u16> = def.as_os_str().encode_wide().take(4000).collect();
    buf[..init.len()].copy_from_slice(&init);
    let filter: Vec<u16> = "PNG\0*.png\0JPEG\0*.jpg;*.jpeg\0\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: w!("png"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetSaveFileNameW(&mut ofn) }.as_bool() {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    let mut p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    if ofn.nFilterIndex == 2 && save::Format::of(&p) != save::Format::Jpg {
        p.set_extension("jpg");
    }
    Some(p)
}

fn open_image_dialog(owner: HWND) -> Option<PathBuf> {
    let mut buf = vec![0u16; 4096];
    let pats = EXTS.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
    let filter: Vec<u16> = format!("{}\0{pats}\0\0", t!("Resimler", "Images")).encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// Windows renk seçicisi; 0xRRGGBB.
fn choose_color(owner: HWND, cur: u32) -> Option<u32> {
    let swap = |c: u32| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    let mut custom = [COLORREF(0xFFFFFF); 16];
    for (i, s) in SWATCHES.iter().enumerate() {
        custom[i] = COLORREF(swap(*s));
    }
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: COLORREF(swap(cur)),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    unsafe { ChooseColorW(&mut cc) }.as_bool().then(|| swap(cc.rgbResult.0))
}

/// Model kurulu değilse ya da lisans onayı gerekiyorsa sorar.
fn ask_model(owner: HWND, m: &carlui_ai::catalog::Model, need: u64) -> bool {
    let accepted = carlui_ai::store::accepted(m);
    if accepted && need == 0 {
        return true;
    }
    let info = |s: String| Row::Label(s, Icon::Glyph('\u{E946}', None));
    let size = if need > 0 { format!(" ({})", ai::mb(need)) } else { String::new() };
    let mut rows = Vec::new();
    if !accepted {
        rows.push(Row::Label(t!(format!("{}: yalnızca ticari olmayan kullanım", m.name), format!("{}: non-commercial use only", m.name)), Icon::Glyph('\u{E7BA}', Some(0xFFB454))));
        rows.push(info(t!(format!("Lisans: {}", m.license), format!("License: {}", m.license))));
        rows.push(info(t!("Kişisel kullanım serbest; para kazanılan işlerde kullanılamaz.", "Personal use is fine; it can't be used for paid work.").into()));
    } else {
        rows.push(info(t!(format!("Arka plan silmek için {} modeli gerekli", m.name), format!("Removing backgrounds needs the {} model", m.name))));
        rows.push(info(format!("{} · {}", m.license, m.about())));
    }
    rows.push(info(t!(format!("Resmi kaynağından iner: {}", m.source.trim_start_matches("https://")), format!("Downloaded from its official source: {}", m.source.trim_start_matches("https://")))));
    let go = if accepted { t!(format!("İndir{size}, bir kez"), format!("Download{size}, once")) } else { t!(format!("Lisansı kabul ediyorum, indir{size}"), format!("I accept the license, download{size}")) };
    rows.push(Row::Item { id: 1, text: go, icon: Icon::Glyph('\u{E896}', None) });
    rows.push(Row::Item { id: 2, text: t!("Vazgeç", "Cancel").into(), icon: Icon::Glyph('\u{E711}', None) });
    if glassmenu::run(owner, rows, None, cursor_pos()) != Some(1) {
        return false;
    }
    if !accepted {
        if let Err(e) = carlui_ai::store::accept(m) {
            carlui_core::warn!("photos: lisans onayı yazılamadı: {e}");
        }
    }
    true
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

    // ---------------------------------------------------------------- olaylar

    pub(super) fn ed_click(&mut self, a: EdA) {
        let hwnd = self.hwnd;
        match a {
            EdA::Exit => {
                self.leave_edit();
                return;
            }
            EdA::Save => {
                self.ed_save();
                return;
            }
            EdA::Ai => return self.ed_ai(),
            EdA::Import => return self.ed_import(),
            EdA::Fit => return self.fit_now(),
            EdA::Actual => return self.zoom_to(1.0, None),
            EdA::ZoomIn => return self.zoom_by(1.5, None),
            EdA::ZoomOut => return self.zoom_by(1.0 / 1.5, None),
            _ => {}
        }
        let Some(ed) = self.ed.as_deref_mut() else { return };
        if ed.op.is_some() {
            return;
        }
        let e = &mut ed.e;
        match a {
            EdA::Undo => {
                e.undo();
            }
            EdA::Redo => {
                e.redo();
            }
            EdA::Rotate => e.rotate(),
            EdA::Tool(t) => e.tool = t,
            EdA::Color => {
                if let Some(c) = choose_color(hwnd, e.color) {
                    e.color = c;
                }
            }
            EdA::Swatch(c) => e.color = c,
            EdA::Contig => e.contiguous = !e.contiguous,
            EdA::SelAll => e.select_all(),
            EdA::Deselect => e.deselect(),
            EdA::Invert => e.invert_sel(),
            EdA::DelSel => {
                e.delete_sel();
            }
            EdA::SelLayer => e.sel_to_layer(),
            EdA::Crop => e.crop_to_sel(),
            EdA::Feather => {
                let r = (e.doc.cw.min(e.doc.ch) / 250).clamp(2, 24);
                e.feather_sel(r);
            }
            EdA::Apply => e.apply_adjust(),
            EdA::Reset => e.reset_adjust(),
            EdA::Layer(i) => {
                if i < e.doc.layers.len() {
                    e.doc.active = i;
                }
            }
            EdA::Vis(i) => e.toggle_visible(i),
            EdA::New => e.new_layer(),
            EdA::Dup => e.duplicate(),
            EdA::DelLayer => e.delete_layer(),
            EdA::Up => e.move_layer(true),
            EdA::Down => e.move_layer(false),
            EdA::Merge => e.merge_down(),
            _ => {}
        }
    }

    pub(super) fn ed_press(&mut self, a: &EdA, at: (f32, f32)) -> bool {
        match a {
            EdA::Slider(prm) => {
                let prm = *prm;
                let Some(ed) = self.ed.as_deref_mut() else { return false };
                if prm == P::LayerOpacity {
                    ed.e.checkpoint();
                }
                ed.op = Some(Op::Slider(prm));
                self.ed_slider_set(prm, at.0);
                true
            }
            EdA::Canvas => {
                let Some(tool) = self.ed.as_ref().map(|e| e.e.tool) else { return false };
                let space = unsafe { GetKeyState(VK_SPACE.0 as i32) } < 0;
                if space || tool == Tool::Hand {
                    self.drag = Some(Drag { start: at, o: (self.cur.ox, self.cur.oy), samples: vec![(Instant::now(), at.0, at.1)] });
                    self.tgt.ox = self.cur.ox;
                    self.tgt.oy = self.cur.oy;
                    self.tgt.z = self.cur.z;
                    return true;
                }
                let (cx, cy) = self.to_canvas(at);
                let add = carlui_ui::view::shift();
                let sub = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
                let Some(ed) = self.ed.as_deref_mut() else { return false };
                let e = &mut ed.e;
                match tool {
                    Tool::Move => {
                        let Some(l) = e.layer() else { return false };
                        let (id, orig) = (l.id, (l.x, l.y));
                        let was_modified = e.modified;
                        e.checkpoint();
                        ed.op = Some(Op::Move { id, start: (cx, cy), orig, was_modified });
                        true
                    }
                    Tool::Rect | Tool::Ellipse => {
                        ed.op = Some(Op::Marquee { start: (cx, cy), cur: (cx, cy), ellipse: tool == Tool::Ellipse, add, sub });
                        true
                    }
                    Tool::Brush | Tool::Eraser => {
                        let Some(l) = e.layer() else { return false };
                        let (id, n, base) = (l.id, l.w as usize * l.h as usize, l.px.clone());
                        e.checkpoint();
                        ed.op = Some(Op::Stroke { id, st: Stroke { base, cov: vec![0; n], last: None } });
                        self.ed_stroke(cx, cy);
                        true
                    }
                    Tool::Wand => {
                        e.wand(cx, cy, add, sub);
                        false
                    }
                    Tool::MagicEraser => {
                        e.magic_erase(cx, cy);
                        false
                    }
                    Tool::Recolor => {
                        e.recolor(cx, cy);
                        false
                    }
                    Tool::Picker => {
                        e.pick(cx, cy);
                        false
                    }
                    Tool::Hand => false,
                }
            }
            _ => false,
        }
    }

    fn ed_stroke(&mut self, cx: f32, cy: f32) {
        let Some(ed) = self.ed.as_deref_mut() else { return };
        let Ed { e, op, dirty, .. } = ed;
        let Some(Op::Stroke { id, st }) = op else { return };
        let brush = Brush { radius: e.size / 2.0, hardness: e.hardness / 100.0, opacity: e.opacity / 100.0, color: e.bgr(), erase: e.tool == Tool::Eraser };
        let sel = e.doc.sel.clone();
        let Some(l) = e.doc.layers.iter_mut().find(|l| l.id == *id) else { return };
        let (w, h, lx, ly) = (l.w, l.h, l.x, l.y);
        let s = Sel { mask: sel.as_deref(), ox: lx as i64, oy: ly as i64 };
        let r = ops::stroke_to(l.px_mut(), w, h, st, &brush, cx - lx as f32, cy - ly as f32, &s).unwrap_or((0, 0, 0, 0));
        let prev = dirty.filter(|d| d.0 == *id).map(|d| d.1);
        *dirty = Some((*id, grow(prev, r)));
    }

    fn ed_slider_set(&mut self, prm: P, x: f32) {
        let Some(ed) = self.ed.as_deref_mut() else { return };
        let Some((_, r)) = ed.sliders.iter().find(|(q, _)| *q == prm) else { return };
        let t = (x - r.x) / r.w.max(1.0);
        ed.e.set(prm, slider_v(prm, t));
    }

    /// `true` = sürüklemeyi düzenleyici işledi.
    pub(super) fn ed_drag(&mut self, at: (f32, f32)) -> bool {
        let (cx, cy) = self.to_canvas(at);
        let Some(ed) = self.ed.as_deref_mut() else { return false };
        match &mut ed.op {
            None => false,
            Some(Op::Slider(prm)) => {
                let prm = *prm;
                self.ed_slider_set(prm, at.0);
                true
            }
            Some(Op::Stroke { .. }) => {
                self.ed_stroke(cx, cy);
                true
            }
            Some(Op::Move { id, start, orig, .. }) => {
                let (dx, dy) = ((cx - start.0).round() as i32, (cy - start.1).round() as i32);
                let (id, orig) = (*id, *orig);
                if let Some(l) = ed.e.doc.layers.iter_mut().find(|l| l.id == id) {
                    (l.x, l.y) = (orig.0 + dx, orig.1 + dy);
                }
                true
            }
            Some(Op::Marquee { cur, .. }) => {
                *cur = (cx, cy);
                true
            }
        }
    }

    pub(super) fn ed_release(&mut self, _at: (f32, f32)) -> bool {
        let Some(ed) = self.ed.as_deref_mut() else { return false };
        let Some(op) = ed.op.take() else { return false };
        let e = &mut ed.e;
        match op {
            Op::Slider(_) | Op::Stroke { .. } => {}
            Op::Move { id, orig, was_modified, .. } => {
                if e.doc.layers.iter().find(|l| l.id == id).is_some_and(|l| (l.x, l.y) == orig) {
                    // Kımıldamadı: boş geri alma adımı kalmasın.
                    e.undo.pop();
                    e.modified = was_modified;
                }
            }
            Op::Marquee { start, cur, ellipse, add, sub } => {
                let (cw, ch) = (e.doc.cw as f32, e.doc.ch as f32);
                let x0 = start.0.min(cur.0).clamp(0.0, cw).round() as u32;
                let y0 = start.1.min(cur.1).clamp(0.0, ch).round() as u32;
                let x1 = start.0.max(cur.0).clamp(0.0, cw).round() as u32;
                let y1 = start.1.max(cur.1).clamp(0.0, ch).round() as u32;
                if x1 <= x0 || y1 <= y0 {
                    if !add && !sub {
                        e.deselect();
                    }
                } else {
                    let r = (x0, y0, x1, y1);
                    let m = if ellipse { Mask::ellipse(e.doc.cw, e.doc.ch, r) } else { Mask::rect(e.doc.cw, e.doc.ch, r) };
                    e.select(m, add, sub);
                }
            }
        }
        true
    }

    pub(super) fn ed_wheel(&mut self, d: f32, at: (f32, f32)) {
        if let Some(ed) = self.ed.as_deref_mut() {
            if ed.panel.contains(at) {
                let max = (ed.content_h - ed.panel.h).max(0.0);
                ed.scroll = (ed.scroll - d * 60.0).clamp(0.0, max);
                return;
            }
        }
        self.zoom_by(1.2f32.powf(d), Some(at));
    }

    pub(super) fn ed_key(&mut self, vk: u16, ctx: &mut Ctx) -> bool {
        let ctrl = carlui_ui::view::ctrl();
        let shift = carlui_ui::view::shift();
        let k = VIRTUAL_KEY(vk);
        // Kipten bağımsız tuşlar.
        match k {
            VK_F11 => {
                self.toggle_full();
                return true;
            }
            VK_S if ctrl => {
                self.ed_save();
                return true;
            }
            VK_0 | VK_NUMPAD0 if ctrl => {
                self.fit_now();
                return true;
            }
            VK_1 | VK_NUMPAD1 if ctrl => {
                self.zoom_to(1.0, None);
                return true;
            }
            VK_ADD | VK_OEM_PLUS => {
                self.zoom_by(1.5, None);
                return true;
            }
            VK_SUBTRACT | VK_OEM_MINUS => {
                self.zoom_by(1.0 / 1.5, None);
                return true;
            }
            _ => {}
        }
        let Some(ed) = self.ed.as_deref_mut() else { return false };
        if ed.op.is_some() {
            return true;
        }
        if k == VK_ESCAPE {
            if ed.e.doc.sel.is_some() {
                ed.e.deselect();
            } else if self.fullscreen.is_some() {
                self.toggle_full();
            } else {
                self.leave_edit();
            }
            let _ = ctx;
            return true;
        }
        let e = &mut ed.e;
        let tool = |e: &mut Editor, t| e.tool = t;
        match k {
            VK_Z if ctrl && shift => {
                e.redo();
            }
            VK_Z if ctrl => {
                e.undo();
            }
            VK_Y if ctrl => {
                e.redo();
            }
            VK_A if ctrl => e.select_all(),
            VK_D if ctrl => e.deselect(),
            VK_I if ctrl && shift => e.invert_sel(),
            VK_J if ctrl => e.sel_to_layer(),
            VK_DELETE | VK_BACK => {
                e.delete_sel();
            }
            VK_OEM_4 => {
                let s = e.size;
                e.set(P::Size, if s <= 10.0 { s - 1.0 } else { s / 1.15 });
            }
            VK_OEM_6 => {
                let s = e.size;
                e.set(P::Size, if s < 10.0 { s + 1.0 } else { s * 1.15 });
            }
            _ if ctrl => return false,
            VK_V => tool(e, Tool::Move),
            VK_H => tool(e, Tool::Hand),
            VK_M => tool(e, if e.tool == Tool::Rect { Tool::Ellipse } else { Tool::Rect }),
            VK_W => tool(e, Tool::Wand),
            VK_B => tool(e, Tool::Brush),
            VK_E if shift => tool(e, Tool::MagicEraser),
            VK_E => tool(e, Tool::Eraser),
            VK_R => tool(e, Tool::Recolor),
            VK_I => tool(e, Tool::Picker),
            // Boşluk basılıyken sürükleme kaydırır; görüntüleyicinin "sonraki resim"i çalışmasın.
            VK_SPACE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT => {}
            _ => return false,
        }
        true
    }

    // ---------------------------------------------------------------- çizim

    pub(super) fn paint_editor(&mut self, p: &mut Painter<A>, w: f32, h: f32, base: &Matrix3x2) {
        let vp = R::new(TOOLS_W, TOP, (w - TOOLS_W - PANEL_W).max(1.0), (h - TOP - EBOTTOM).max(1.0));
        let resized = (w, h) != self.win;
        self.win = (w, h);
        self.vp = vp;
        if let Some(ed) = self.ed.as_deref_mut() {
            let d = ed.canvas();
            if ed.dims != d {
                // Kırpma / döndürme: tuval boyutu değişti, yeniden sığdır.
                ed.dims = d;
                self.fresh = true;
            }
        }
        self.follow_cam(resized);
        self.advance();
        let xf = self.ed_xf();
        let Some(mut ed) = self.ed.take() else { return };
        ed.sync(p.rt, p.accent);

        p.fill(R::new(0.0, 0.0, w, h), 0x000000, 0.10);
        p.hit(vp, A::Ed(EdA::Canvas));
        ed.draw_canvas(p, base, vp, xf, self.cur.z);
        let space = unsafe { GetKeyState(VK_SPACE.0 as i32) } < 0;
        ed.draw_overlays(p, vp, xf, space || self.drag.is_some());
        ed.paint_tools(p, h);
        ed.paint_panel(p, R::new(w - PANEL_W, TOP, PANEL_W, (h - TOP - EBOTTOM).max(1.0)));

        // Üst çubuk.
        let by = (TOP - 36.0) / 2.0;
        Self::gbtn(p, R::new(8.0, by, 40.0, 36.0), '\u{E72B}', A::Ed(EdA::Exit), false, 1.0);
        let name = ed.e.path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let title = format!("{}{name}", if ed.e.modified { "• " } else { "" });
        let nw = p.fonts.width(&title, 14.0, true).min(w * 0.4);
        p.text(&title, R::new(56.0, 0.0, nw + 4.0, TOP), 14.0, true, TEXT, 0.95, Align::Left);
        p.text(t!("Düzenleyici", "Editor"), R::new(68.0 + nw, 0.0, 120.0, TOP), 12.0, false, TEXT, 0.5, Align::Left);
        let save_r = R::new(w - 12.0 - 104.0, by, 104.0, 36.0);
        p.button(save_r, Some('\u{E74E}'), t!("Kaydet", "Save"), A::Ed(EdA::Save), true, false);
        let mut x = save_r.x - 8.0 - 40.0;
        for (g, act, ok) in [('\u{E7A6}', EdA::Redo, !ed.e.redo.is_empty()), ('\u{E7A7}', EdA::Undo, !ed.e.undo.is_empty()), ('\u{E7AD}', EdA::Rotate, true)] {
            Self::gbtn(p, R::new(x, by, 40.0, 36.0), g, A::Ed(act), false, if ok { 1.0 } else { 0.35 });
            x -= 44.0;
        }

        // Alt çubuk.
        let bar = R::new(0.0, h - EBOTTOM, w, EBOTTOM);
        let (cw, ch) = ed.canvas();
        let info = format!("{cw} × {ch}  ·  {}", ed.e.tool.name());
        p.text(&info, R::new(TOOLS_W + 12.0, bar.y, (w * 0.5).max(10.0), EBOTTOM), 12.0, false, TEXT, 0.6, Align::Left);
        let fit_r = R::new(w - 12.0 - 32.0, bar.y + 4.0, 32.0, 32.0);
        Self::gbtn(p, fit_r, '\u{E9A6}', A::Ed(EdA::Fit), self.fit, 1.0);
        let pr = R::new(fit_r.x - 60.0, bar.y + 4.0, 56.0, 32.0);
        if p.hover(pr) {
            p.round(pr, 6.0, 0xFFFFFF, 0.08);
        }
        p.text(&format!("{}%", (self.tgt.z * 100.0).round() as i32), pr, 12.5, false, TEXT, 0.9, Align::Center);
        p.hit(pr, A::Ed(EdA::Actual));
        Self::gbtn(p, R::new(pr.x - 34.0, bar.y + 4.0, 32.0, 32.0), '\u{E710}', A::Ed(EdA::ZoomIn), false, 1.0);
        Self::gbtn(p, R::new(pr.x - 68.0, bar.y + 4.0, 32.0, 32.0), '\u{E738}', A::Ed(EdA::ZoomOut), false, 1.0);
        self.ed = Some(ed);
    }
}

impl Ed {
    /// Katman bitmap'lerini, önizlemeyi ve seçim kaplamasını GPU'yla eşitler.
    fn sync(&mut self, rt: &ID2D1RenderTarget, accent: u32) {
        let id = rt.as_raw() as usize;
        if id != self.rt_id {
            self.gpu.clear();
            self.prev = None;
            self.sel_bmp = None;
            self.checker = None;
            self.rt_id = id;
        }
        let ids: Vec<u64> = self.e.doc.layers.iter().map(|l| l.id).collect();
        self.gpu.retain(|k, _| ids.contains(k));
        let dirty = self.dirty.take();
        for l in &self.e.doc.layers {
            match self.gpu.get_mut(&l.id) {
                Some(g) if g.w == l.w && g.h == l.h => {
                    if g.gen != l.gen {
                        let r = match dirty {
                            Some((did, r)) if did == l.id => r,
                            _ => (0, 0, l.w, l.h),
                        };
                        if !empty(r) {
                            let data = ops::premultiplied(&l.px, l.w, r);
                            let dst = D2D_RECT_U { left: r.0, top: r.1, right: r.2, bottom: r.3 };
                            let _ = unsafe { g.bmp.CopyFromMemory(Some(&dst), data.as_ptr() as _, (r.2 - r.0) * 4) };
                        }
                        g.gen = l.gen;
                    }
                }
                _ => {
                    let data = ops::premultiplied(&l.px, l.w, (0, 0, l.w, l.h));
                    if let Some(bmp) = bitmap(rt, l.w, l.h, &data) {
                        self.gpu.insert(l.id, GLayer { bmp, gen: l.gen, w: l.w, h: l.h });
                    }
                }
            }
        }

        // Ayarlama önizlemesi: değerler, katman ya da seçim değişince yeniden
        // hesaplanır; kaydırıcı sürüklenirken en çok saniyede ~10 kez.
        if self.e.adj.is_zero() {
            self.e.preview = None;
            self.prev_key = None;
        } else if let Some(l) = self.e.layer() {
            let a = self.e.adj;
            let key = (l.id, l.gen, self.e.doc.sel.as_ref().map(|m| Arc::as_ptr(m) as usize).unwrap_or(0), [a.hue, a.sat, a.light, a.contrast, a.temp].map(|v| v as i32));
            let dragging = matches!(self.op, Some(Op::Slider(_)));
            let due = !dragging || self.prev_at.is_none_or(|t| t.elapsed().as_millis() >= 90);
            if self.prev_key != Some(key) && due {
                self.e.refresh_preview();
                self.prev_key = Some(key);
                self.prev_at = Some(Instant::now());
            }
        }
        match &self.e.preview {
            Some((lid, g, px)) => {
                if self.prev.as_ref().map(|p| p.0) != Some(*g) {
                    self.prev = self.e.doc.layers.iter().find(|l| l.id == *lid).and_then(|l| bitmap(rt, l.w, l.h, &ops::premultiplied(px, l.w, (0, 0, l.w, l.h)))).map(|b| (*g, b));
                }
            }
            None => self.prev = None,
        }

        match &self.e.doc.sel {
            Some(m) => {
                let key = Arc::as_ptr(m) as usize;
                if self.sel_bmp.as_ref().map(|s| s.0) != Some(key) {
                    let (ow, oh, data) = sel_overlay(m, accent);
                    self.sel_bmp = bitmap(rt, ow, oh, &data).map(|b| (key, ow, oh, b));
                }
            }
            None => self.sel_bmp = None,
        }

        if self.checker.is_none() {
            let px: [u8; 16] = [255, 255, 255, 255, 214, 214, 214, 255, 214, 214, 214, 255, 255, 255, 255, 255];
            self.checker = bitmap(rt, 2, 2, &px).and_then(|b| {
                let props = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
                unsafe { rt.CreateBitmapBrush(&b, Some(&props), None) }.ok()
            });
        }
    }

    fn draw_canvas(&mut self, p: &mut Painter<A>, base: &Matrix3x2, vp: R, xf: (f32, f32, f32), z: f32) {
        let (x0, y0, k) = xf;
        let (cw, ch) = self.canvas();
        let canvas = R::new(x0, y0, cw as f32 * k, ch as f32 * k);
        let dc: Option<ID2D1DeviceContext> = p.rt.cast().ok();
        // Büyütünce pikseller keskin görünsün (piksel düzeyinde boyama).
        let sharp = z >= 2.0;
        let draw = |bmp: &ID2D1Bitmap, m: &Matrix3x2, w: u32, h: u32, alpha: f32, smooth: bool| unsafe {
            p.rt.SetTransform(&mul(m, base));
            let dest = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
            match &dc {
                Some(dc) => dc.DrawBitmap(bmp, Some(&dest), alpha, if smooth { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC } else { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR }, None, None),
                None => p.rt.DrawBitmap(bmp, Some(&dest), alpha, if smooth { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR } else { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR }, None),
            }
            p.rt.SetTransform(base);
        };
        unsafe {
            p.rt.PushAxisAlignedClip(&vp.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            // Tuvalin gölgesi, sonra saydamlığı gösteren dama deseni.
            p.fill(R::new(canvas.x + 3.0, canvas.y + 4.0, canvas.w, canvas.h), 0x000000, 0.35);
            p.rt.PushAxisAlignedClip(&canvas.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            if let Some(b) = &self.checker {
                b.SetTransform(&mat(8.0, 0.0, 0.0, 8.0, canvas.x, canvas.y));
                carlui_ui::tone::literal(|| p.rt.FillRectangle(&canvas.d2d(), b));
            }
        }
        for l in &self.e.doc.layers {
            if !l.visible || l.opacity <= 0.0 {
                continue;
            }
            let bmp = match (&self.e.preview, &self.prev) {
                (Some((lid, _, _)), Some((_, b))) if *lid == l.id => Some(b),
                _ => self.gpu.get(&l.id).map(|g| &g.bmp),
            };
            if let Some(b) = bmp {
                let m = mat(k, 0.0, 0.0, k, x0 + l.x as f32 * k, y0 + l.y as f32 * k);
                draw(b, &m, l.w, l.h, l.opacity, !sharp);
            }
        }
        if let Some((_, ow, oh, b)) = &self.sel_bmp {
            let m = mat(canvas.w / *ow as f32, 0.0, 0.0, canvas.h / *oh as f32, x0, y0);
            draw(b, &m, *ow, *oh, 1.0, true);
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
        // Etkin katman tuvalden taşıyorsa sınırı kesik çizgiyle gösterilsin diye ince çerçeve.
        if let Some(l) = self.e.layer() {
            if l.x != 0 || l.y != 0 || l.w != cw || l.h != ch {
                p.outline(R::new(x0 + l.x as f32 * k, y0 + l.y as f32 * k, l.w as f32 * k, l.h as f32 * k), 0.0, p.accent, 0.7);
            }
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
    }

    fn draw_overlays(&mut self, p: &mut Painter<A>, vp: R, xf: (f32, f32, f32), panning: bool) {
        let (x0, y0, k) = xf;
        let pen = |c: u32, a: f32| unsafe { p.rt.CreateSolidColorBrush(&rgb(c, a), None) }.ok();
        unsafe { p.rt.PushAxisAlignedClip(&vp.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        if let Some(Op::Marquee { start, cur, ellipse, .. }) = &self.op {
            let r = R::new(x0 + start.0.min(cur.0) * k, y0 + start.1.min(cur.1) * k, (cur.0 - start.0).abs() * k, (cur.1 - start.1).abs() * k);
            if let (Some(dark), Some(light)) = (pen(0x000000, 0.6), pen(0xFFFFFF, 0.95)) {
                unsafe {
                    if *ellipse {
                        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 }, radiusX: r.w / 2.0, radiusY: r.h / 2.0 };
                        p.rt.DrawEllipse(&e, &dark, 3.0, None);
                        p.rt.DrawEllipse(&e, &light, 1.0, None);
                    } else {
                        p.rt.DrawRectangle(&r.d2d(), &dark, 3.0, None);
                        p.rt.DrawRectangle(&r.d2d(), &light, 1.0, None);
                    }
                }
            }
        }
        // Fırça imleci: gerçek boyutta daire.
        if matches!(self.e.tool, Tool::Brush | Tool::Eraser) && !panning && vp.contains(p.mouse) {
            let rad = (self.e.size / 2.0 * k).max(1.5);
            let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: p.mouse.0, y: p.mouse.1 }, radiusX: rad, radiusY: rad };
            if let (Some(dark), Some(light)) = (pen(0x000000, 0.55), pen(0xFFFFFF, 0.9)) {
                unsafe {
                    p.rt.DrawEllipse(&e, &dark, 2.5, None);
                    p.rt.DrawEllipse(&e, &light, 1.0, None);
                }
            }
        }
        unsafe { p.rt.PopAxisAlignedClip() };

        // Yapay zekâ işi sürüyor: tuvalin altında ilerleme kartı.
        if let Some(j) = &self.e.ai {
            let (stage, frac) = j.state.lock().map(|s| (s.stage.clone(), s.frac)).unwrap_or_default();
            let stage = if stage.is_empty() { t!("Hazırlanıyor…", "Preparing…").to_string() } else { stage };
            let r = R::new(vp.x + vp.w / 2.0 - 170.0, vp.bottom() - 84.0, 340.0, 68.0);
            p.round(r, 10.0, 0x1C1C20, 0.94);
            p.outline(r, 10.0, 0xFFFFFF, 0.10);
            p.text(&format!("{stage}  {}%", (frac * 100.0).round() as i32), R::new(r.x + 16.0, r.y + 8.0, r.w - 110.0, 26.0), 13.0, false, TEXT, 0.92, Align::Left);
            p.bar(R::new(r.x + 16.0, r.y + 44.0, r.w - 120.0, 6.0), frac, p.accent);
            p.button(R::new(r.right() - 96.0, r.y + 18.0, 82.0, 32.0), None, t!("Vazgeç", "Cancel"), A::Ed(EdA::Ai), true, false);
        }
        if let Some((s, t)) = &self.e.toast {
            let el = t.elapsed().as_secs_f32();
            if el < 3.2 {
                let a = (3.2 - el).min(0.3) / 0.3;
                let tw = p.fonts.width(s, 13.0, false).min(vp.w - 40.0);
                let r = R::new(vp.x + vp.w / 2.0 - tw / 2.0 - 18.0, vp.y + 14.0, tw + 36.0, 36.0);
                p.round(r, 8.0, 0x1C1C20, 0.94 * a);
                p.outline(r, 8.0, 0xFFFFFF, 0.10 * a);
                p.text(s, r, 13.0, false, TEXT, 0.95 * a, Align::Center);
            }
        }
    }

    fn paint_tools(&mut self, p: &mut Painter<A>, h: f32) {
        let bar = R::new(0.0, TOP, TOOLS_W, (h - TOP - EBOTTOM).max(1.0));
        p.fill(bar, 0xFFFFFF, 0.03);
        let mut y = bar.y + 6.0;
        for t in Tool::ALL {
            let r = R::new(6.0, y, 40.0, 38.0);
            let on = self.e.tool == t;
            if on {
                p.round(r, 6.0, p.accent, 0.28);
                p.round(R::new(2.0, r.y + 10.0, 3.0, r.h - 20.0), 1.5, p.accent, 1.0);
            }
            Viewer::gbtn(p, r, t.glyph(), A::Ed(EdA::Tool(t)), false, 1.0);
            y += 41.0;
        }
        // Geçerli renk.
        let r = R::new(10.0, y + 10.0, 32.0, 32.0);
        let c = self.e.color;
        carlui_ui::tone::literal(|| p.round(r, 6.0, c, 1.0));
        p.outline(r, 6.0, 0xFFFFFF, if p.hover(r) { 0.7 } else { 0.35 });
        p.hit(r, A::Ed(EdA::Color));
    }

    fn header(p: &mut Painter<A>, x: f32, y: f32, w: f32, s: &str) -> f32 {
        p.text(s, R::new(x, y, w, 22.0), 13.5, true, TEXT, 0.95, Align::Left);
        y + 28.0
    }

    fn slider(&mut self, p: &mut Painter<A>, x: f32, y: f32, w: f32, label: &str, prm: P, txt: String) -> f32 {
        let v = self.e.get(prm);
        p.text(label, R::new(x, y, w * 0.65, 18.0), 12.5, false, TEXT, 0.8, Align::Left);
        p.text(&txt, R::new(x + w * 0.35, y, w * 0.65, 18.0), 12.5, false, TEXT, 0.55, Align::Right);
        let track = R::new(x + 6.0, y + 27.0, w - 12.0, 4.0);
        let t = slider_t(prm, v);
        p.round(track, 2.0, 0xFFFFFF, 0.16);
        let from: f32 = if centered(prm) { 0.5 } else { 0.0 };
        let (a, b) = (from.min(t), from.max(t));
        if b > a {
            p.round(R::new(track.x + track.w * a, track.y, track.w * (b - a), track.h), 2.0, p.accent, 0.95);
        }
        let hit = R::new(x, y + 16.0, w, 24.0);
        let hv = p.hover(hit) || matches!(self.op, Some(Op::Slider(q)) if q == prm);
        p.knob(track.x + track.w * t, track.y + 2.0, if hv { 7.5 } else { 6.5 });
        p.hit(hit, A::Ed(EdA::Slider(prm)));
        self.sliders.push((prm, track));
        y + 44.0
    }

    /// Bir satırda eşit genişlikte düğmeler.
    fn buttons(p: &mut Painter<A>, x: f32, y: f32, w: f32, items: &[(Option<char>, &str, EdA, bool)]) -> f32 {
        let n = items.len() as f32;
        let bw = (w - 6.0 * (n - 1.0)) / n;
        for (i, (g, label, act, on)) in items.iter().enumerate() {
            p.button(R::new(x + i as f32 * (bw + 6.0), y, bw, 30.0), *g, label, A::Ed(act.clone()), *on, false);
        }
        y + 36.0
    }

    fn paint_panel(&mut self, p: &mut Painter<A>, panel: R) {
        self.panel = panel;
        self.sliders.clear();
        p.fill(panel, 0xFFFFFF, 0.03);
        p.fill(R::new(panel.x, panel.y, 1.0, panel.h), 0xFFFFFF, 0.08);
        let first_hit = p.hits.len();
        unsafe { p.rt.PushAxisAlignedClip(&panel.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        let x = panel.x + 16.0;
        let iw = panel.w - 32.0;
        let top = panel.y + 14.0 - self.scroll;
        let mut y = top;

        // Araç ve ayarları.
        let tool = self.e.tool;
        y = Self::header(p, x, y, iw, tool.name());
        for line in carlui_ui::paint::wrap(tool.hint(), iw, |s| p.fonts.width(s, 12.0, false)) {
            p.text(&line, R::new(x, y, iw, 17.0), 12.0, false, TEXT, 0.6, Align::Left);
            y += 17.0;
        }
        y += 8.0;
        if matches!(tool, Tool::Brush | Tool::Eraser) {
            let s = self.e.size;
            y = self.slider(p, x, y, iw, t!("Boyut", "Size"), P::Size, format!("{} px", s as i32));
            let hd = self.e.hardness;
            y = self.slider(p, x, y, iw, t!("Sertlik", "Hardness"), P::Hardness, format!("{}%", hd as i32));
            let op = self.e.opacity;
            y = self.slider(p, x, y, iw, t!("Opaklık", "Opacity"), P::Opacity, format!("{}%", op as i32));
        }
        if matches!(tool, Tool::Wand | Tool::MagicEraser | Tool::Recolor) {
            let tl = self.e.tol;
            y = self.slider(p, x, y, iw, t!("Tolerans", "Tolerance"), P::Tol, format!("{}", tl as i32));
            p.toggle(x, y, t!("Yalnızca bitişik alan", "Contiguous only"), self.e.contiguous, A::Ed(EdA::Contig));
            y += 34.0;
        }
        if matches!(tool, Tool::Brush | Tool::Recolor | Tool::Picker) {
            let sz = 19.0;
            for (i, c) in SWATCHES.iter().enumerate() {
                let r = R::new(x + i as f32 * (sz + 4.0), y, sz, sz);
                carlui_ui::tone::literal(|| p.round(r, 4.0, *c, 1.0));
                let sel = self.e.color == *c;
                p.outline(r, 4.0, if sel { p.accent } else { 0xFFFFFF }, if sel { 1.0 } else if p.hover(r) { 0.6 } else { 0.2 });
                p.hit(r, A::Ed(EdA::Swatch(*c)));
            }
            let r = R::new(x + 10.0 * (sz + 4.0), y, sz + 8.0, sz);
            Viewer::gbtn(p, r, '\u{E790}', A::Ed(EdA::Color), false, 1.0);
            y += sz + 14.0;
        }
        y += 6.0;

        // Seçim.
        let has_sel = self.e.doc.sel.is_some();
        y = Self::header(p, x, y, iw, t!("Seçim", "Selection"));
        y = Self::buttons(p, x, y, iw, &[(None, t!("Tümü", "All"), EdA::SelAll, true), (None, t!("Kaldır", "None"), EdA::Deselect, has_sel), (None, t!("Ters çevir", "Invert"), EdA::Invert, true)]);
        y = Self::buttons(p, x, y, iw, &[(None, t!("Sil", "Delete"), EdA::DelSel, has_sel), (None, t!("Katmana", "To layer"), EdA::SelLayer, has_sel), (None, t!("Kırp", "Crop"), EdA::Crop, has_sel)]);
        y = Self::buttons(p, x, y, iw, &[(None, t!("Kenarı yumuşat", "Feather edge"), EdA::Feather, has_sel)]);
        y += 10.0;

        // Ayarlamalar.
        y = Self::header(p, x, y, iw, if has_sel { t!("Ayarlamalar (seçili alan)", "Adjustments (selection)") } else { t!("Ayarlamalar", "Adjustments") });
        let a = self.e.adj;
        let sign = |v: f32| if v > 0.0 { format!("+{}", v as i32) } else { format!("{}", v as i32) };
        y = self.slider(p, x, y, iw, t!("Ton", "Hue"), P::Hue, format!("{}°", sign(a.hue)));
        y = self.slider(p, x, y, iw, t!("Doygunluk", "Saturation"), P::Sat, sign(a.sat));
        y = self.slider(p, x, y, iw, t!("Parlaklık", "Lightness"), P::Light, sign(a.light));
        y = self.slider(p, x, y, iw, t!("Karşıtlık", "Contrast"), P::Contrast, sign(a.contrast));
        y = self.slider(p, x, y, iw, t!("Sıcaklık", "Temperature"), P::Temp, sign(a.temp));
        let any = !a.is_zero();
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E73E}'), t!("Uygula", "Apply"), EdA::Apply, any), (None, t!("Sıfırla", "Reset"), EdA::Reset, any)]);
        y += 10.0;

        // Yapay zekâ.
        y = Self::header(p, x, y, iw, t!("Yapay zekâ", "AI"));
        let busy = self.e.ai.is_some();
        let label = if busy { t!("Arka plan siliniyor… (vazgeç)", "Removing background… (cancel)") } else { t!("Arka planı sil", "Remove background") };
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E945}'), label, EdA::Ai, true)]);
        let hint = t!("Etkin katmandaki konuyu ayırır, arka planı saydam yapar.", "Keeps the subject of the active layer, makes the rest transparent.");
        for line in carlui_ui::paint::wrap(hint, iw, |s| p.fonts.width(s, 11.5, false)) {
            p.text(&line, R::new(x, y, iw, 16.0), 11.5, false, TEXT, 0.5, Align::Left);
            y += 16.0;
        }
        y += 14.0;

        // Katmanlar.
        y = Self::header(p, x, y, iw, t!("Katmanlar", "Layers"));
        let lo = (self.e.get(P::LayerOpacity)) as i32;
        y = self.slider(p, x, y, iw, t!("Katman opaklığı", "Layer opacity"), P::LayerOpacity, format!("{lo}%"));
        let n = self.e.doc.layers.len();
        for i in (0..n).rev() {
            let l = &self.e.doc.layers[i];
            let row = R::new(x - 6.0, y, iw + 12.0, 48.0);
            let act = i == self.e.doc.active;
            if act {
                p.round(row, 6.0, p.accent, 0.22);
            } else if p.hover(row) {
                p.round(row, 6.0, 0xFFFFFF, 0.06);
            }
            p.hit(row, A::Ed(EdA::Layer(i)));
            // Küçük resim.
            let tb = R::new(x + 32.0, y + 6.0, 36.0, 36.0);
            carlui_ui::tone::literal(|| p.fill(tb, 0x8A8A8A, 1.0));
            if let Some(g) = self.gpu.get(&l.id) {
                let s = (tb.w / l.w as f32).min(tb.h / l.h as f32);
                let (dw, dh) = (l.w as f32 * s, l.h as f32 * s);
                let d = R::new(tb.x + (tb.w - dw) / 2.0, tb.y + (tb.h - dh) / 2.0, dw, dh);
                unsafe { p.rt.DrawBitmap(&g.bmp, Some(&d.d2d()), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
            }
            p.outline(tb, 0.0, 0xFFFFFF, 0.15);
            p.text(&l.name, R::new(tb.right() + 10.0, y, iw - 84.0, 48.0), 12.5, act, TEXT, if l.visible { 0.92 } else { 0.45 }, Align::Left);
            Viewer::gbtn(p, R::new(x - 2.0, y + 10.0, 30.0, 28.0), '\u{E7B3}', A::Ed(EdA::Vis(i)), false, if l.visible { 1.0 } else { 0.3 });
            y += 50.0;
        }
        y += 6.0;
        let ai = self.e.doc.active;
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E710}'), t!("Yeni", "New"), EdA::New, true), (None, t!("Çoğalt", "Duplicate"), EdA::Dup, true), (None, t!("Sil", "Delete"), EdA::DelLayer, n > 1)]);
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E74A}'), t!("Üste", "Up"), EdA::Up, ai + 1 < n), (Some('\u{E74B}'), t!("Alta", "Down"), EdA::Down, ai > 0), (None, t!("Birleştir", "Merge"), EdA::Merge, ai > 0)]);
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E8B9}'), t!("Resim ekle…", "Add image…"), EdA::Import, true)]);
        y += 10.0;

        unsafe { p.rt.PopAxisAlignedClip() };
        self.content_h = y - top;
        let max = (self.content_h - panel.h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
        // Paneldeki tıklama alanları panelin dışına (kaydırılıp gizlenen kısım) taşmasın.
        let hits = &mut p.hits[first_hit..];
        for (r, _) in hits.iter_mut() {
            let (t, b) = (r.y.max(panel.y), r.bottom().min(panel.bottom()));
            r.y = t;
            r.h = (b - t).max(0.0);
        }
        // Kaydırma çubuğu.
        if max > 0.0 {
            let th = (panel.h * panel.h / self.content_h).max(30.0);
            let ty = panel.y + (panel.h - th) * (self.scroll / max);
            p.round(R::new(panel.right() - 5.0, ty, 3.0, th), 1.5, 0xFFFFFF, 0.25);
        }
    }
}
