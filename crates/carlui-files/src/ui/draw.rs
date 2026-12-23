//! Çizim: üst çubuk (gezinme, adres, küçük arama), sol menü (hızlı erişim,
//! sürücüler), bir ya da iki panel, alt çubuk, bildirim, ad kutusu ve
//! sürükleme etiketi. Yalnızca görünen satırlar çizilir; simgeler kare
//! başına sınırlı sayıda okunur.
//!
//! Dosyalar:
//! - `bars`: Üst çubuk, adres önerileri, kenar çubuğu ve alt çubuk
//! - `list`: Dosya paneli: yol satırı, sütunlar ve öğeler
//! - `layers`: Üste binenler: bildirim, sürüklenen öğe, pencere, önizleme ve büyük resim

use super::{alt, icons, panel::Loc, panel::Panel, Focus, Geo, ModalKind, PickKind, Ui, A};
use crate::fsx::{self, Entry};
use carlui_ui::{
    paint::{Align, Painter, R, RED, TEXT},
    view,
};
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;

mod bars;
mod layers;
mod list;
use bars::*;
use layers::*;
use list::*;

const PAD: f32 = 8.0;
/// Bölümler arası boşluk.
const GAP: f32 = 6.0;
const ROW: f32 = 26.0;
const BAR: f32 = 36.0;
/// Sol menünün varsayılan, en dar ve en geniş hâli.
pub const SIDE_W: f32 = 200.0;
pub const SIDE_MIN: f32 = 140.0;
pub const SIDE_MAX: f32 = 480.0;
const SEARCH_W: f32 = 250.0;

type P<'a, 'b> = Painter<'a, A>;

pub fn paint(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
    ui.icons.frame(p.rt, 24);
    ui.hover_thumb = None;
    ui.win_w = w;
    ui.win_h = h;
    top(ui, p, w);
    let y0 = 8.0 + 34.0 + GAP;
    // Alt çubuk yalnız bir iş (kopyalama, silme…) sürerken görünür.
    let bottom = if ui.job.is_some() || ui.pick.is_some() { h - PAD - BAR - GAP } else { h - PAD };
    let ph = (bottom - y0).max(120.0);
    let side_w = if w < 760.0 { 0.0 } else { side_width(ui.side_w, w) };
    if side_w > 0.0 {
        sidebar(ui, p, R::new(PAD, y0, side_w, ph));
    } else {
        ui.side_rect = R::default();
        ui.side_hits.clear();
    }
    let x0 = PAD + if side_w > 0.0 { side_w + GAP } else { 0.0 };
    let aw = (w - PAD - x0).max(120.0);
    // Alt basılıyken bırakmak klasörü yan panelde açar: hedef gösterilmez.
    let target = if alt() { None } else { ui.drop_target() };
    if ui.split {
        let pw = ((aw - GAP) / 2.0).max(120.0);
        for side in 0..2 {
            panel(ui, p, side, R::new(x0 + side as f32 * (pw + GAP), y0, pw, ph), target);
        }
    } else {
        // Önizleme paneli yalnız yer varken (tek panelde) gösterilir.
        let vw = if ui.preview && aw >= 640.0 { (aw * 0.34).clamp(240.0, 380.0) } else { 0.0 };
        panel(ui, p, 0, R::new(x0, y0, aw - if vw > 0.0 { vw + GAP } else { 0.0 }, ph), target);
        ui.geo[1] = Geo::default();
        if vw > 0.0 {
            preview(ui, p, R::new(x0 + aw - vw, y0, vw, ph));
        }
    }
    if side_w > 0.0 {
        splitter(ui, p, R::new(PAD + side_w - 3.0, y0, GAP + 6.0, ph));
    }
    band(ui, p);
    bottom_bar(ui, p, R::new(PAD, h - PAD - BAR, w - PAD * 2.0, BAR));
    toast(ui, p, w, h);
    ghost(ui, p, target);
    addr_list(ui, p);
    hover_thumb(ui, p, w, h);
    modal(ui, p, w, h);
}

/// Fareyle çizilen seçim çerçevesi.
fn band(ui: &Ui, p: &mut P) {
    let Some(b) = ui.band.as_ref().filter(|b| b.moved) else { return };
    let g = ui.geo[b.side];
    let l = g.list;
    let ay = l.y + (b.anchor - ui.panels[b.side].scroll as f32) * g.row_h;
    let (x0, y0) = (b.start.0.clamp(l.x, l.right()), ay.clamp(l.y, l.bottom()));
    let (x1, y1) = (ui.drag_at.0.clamp(l.x, l.right()), ui.drag_at.1.clamp(l.y, l.bottom()));
    let rr = R::new(x0.min(x1), y0.min(y1), (x1 - x0).abs().max(1.0), (y1 - y0).abs().max(1.0));
    p.fill(rr, p.accent, 0.16);
    p.outline(rr, 2.0, p.accent, 0.85);
}

fn bitmap(p: &P, b: &windows::Win32::Graphics::Direct2D::ID2D1Bitmap, r: R) {
    unsafe { p.rt.DrawBitmap(b, Some(&r.d2d()), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
}

/// Sol menünün pencereye göre sınırlanmış genişliği.
pub fn side_width(want: f32, win_w: f32) -> f32 {
    want.clamp(SIDE_MIN, SIDE_MAX.min(win_w * 0.45).max(SIDE_MIN))
}

/// Sol menü ile liste arasındaki ayırıcı: sürüklenince menü genişler/daralır.
fn splitter(ui: &mut Ui, p: &mut P, r: R) {
    if ui.side_drag.is_some() || p.hover(r) {
        p.round(R::new(r.x + r.w / 2.0 - 1.5, r.y + 10.0, 3.0, (r.h - 20.0).max(0.0)), 1.5, p.accent, 0.8);
    }
    p.hit(r, A::Splitter);
}
