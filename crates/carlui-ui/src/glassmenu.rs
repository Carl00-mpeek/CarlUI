//! Bu modül "Windows'un standart menüsü dock'un cam görünümüne uymuyor, öğe
//! simgesi ve renkli başlık gösteremiyor" sorununu çözüyor. Menü kendi
//! penceremizde çizilir:
//! - Arka plan Windows 11'in kendi akrilik camıdır (DWM sistem arka planı),
//!   üstüne hafif koyu bir ton ve ince bir parlak kenar çizilir.
//! - Kategori başlıkları CarlUI vurgu renginin açık tonundadır.
//! - Öğeler uygulama logosu (WIC bitmap) ya da Fluent simgesi taşıyabilir.
//! `run` kendi mesaj döngüsünü çalıştırır ve seçilen öğenin kimliğini döndürür
//! (TrackPopupMenu gibi): dışarı tıklamak, Esc ya da odak kaybı iptal eder.
//! Ok tuşları + Enter ile klavyeden de kullanılır.
//!
//! Satırlar sıktır: küçük soluk simgeler, sağa yaslı kısayollar, vurgu
//! renginde seçim. `run_context` sağ tık içindir ve yanda açılan alt menü
//! de taşır (`Row::Sub`). Alt menü odak almaz:
//! klavye kökte kalır, `STATE` yığınında kökten sonra durur.

use crate::frost::{select, Shell};
use std::cell::RefCell;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::*,
            Gdi::*,
            Imaging::IWICFormatConverter,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[derive(Clone)]
pub enum Icon {
    None,
    /// Segoe Fluent Icons glifi ve isteğe bağlı renk (0xRRGGBB).
    Glyph(char, Option<u32>),
    /// Renk seçeneği: glif her temada gerçek rengiyle çizilir.
    Swatch(char, u32),
    Image(IWICFormatConverter),
}

#[derive(Clone)]
pub enum Row {
    /// Vurgu renginde küçük başlık.
    Header(String),
    /// Soluk, tıklanamaz satır (uygulama adı gibi), simgeli.
    Label(String, Icon),
    Item { id: usize, text: String, icon: Icon },
    /// Yanda alt menü açan satır (`run_context`).
    Sub { text: String, icon: Icon, rows: Vec<Row> },
    Sep,
}

const PAD: f32 = 5.0;
const HEAD_H: f32 = 26.0;
const SEP_H: f32 = 7.0;
const ICON: f32 = 18.0;
const MAX_W: f32 = 420.0;

/// Satır ölçüleri: cam menü ve biraz daha sık olan sağ tık menüsü.
#[derive(Clone, Copy)]
struct Look {
    /// Sığmayan yazı alt satıra iner (onay soruları için).
    wrap: bool,
    item_h: f32,
    left: f32,
    right: f32,
    min_w: f32,
    font: f32,
    glyph: f32,
}

const ROOMY: Look = Look { wrap: true, item_h: 28.0, left: 38.0, right: 16.0, min_w: 200.0, font: 13.0, glyph: 14.0 };
const DENSE: Look = Look { wrap: false, item_h: 26.0, left: 36.0, right: 16.0, min_w: 180.0, font: 12.5, glyph: 13.0 };
/// Yazı ile sağdaki kısayol ya da ok arasındaki en az boşluk.
const KEY_GAP: f32 = 28.0;
/// Fare alt menüye çapraz giderken üstünden geçilen satırlar onu kapatmasın.
const SUB_DELAY: u32 = 180;

/// "Yeniden adlandır   F2" → ("Yeniden adlandır", "F2").
fn split_key(s: &str) -> (&str, &str) {
    s.split_once("   ").map_or((s, ""), |(a, b)| (a.trim_end(), b.trim()))
}

fn live(r: &Row) -> bool {
    matches!(r, Row::Item { .. } | Row::Sub { .. })
}

struct State {
    hwnd: HWND,
    look: Look,
    /// Alt menüsü açık olan satır.
    sub: Option<usize>,
    rows: Vec<Row>,
    /// Satırların dikey konumları (mantıksal piksel).
    tops: Vec<f32>,
    width: f32,
    scale: f32,
    hover: Option<usize>,
    /// Hiçbir satır seçili değilken Enter'ın seçeceği öğe kimliği.
    default: Option<usize>,
    result: Option<usize>,
    done: bool,
    accent: D2D1_COLOR_F,
    /// Seçili satırın rengi (0xRRGGBB).
    tint: u32,
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    bitmaps: Vec<Option<ID2D1Bitmap>>,
    shell: Shell,
}

thread_local! {
    /// Kök menü ve (açıksa) alt menüleri.
    static STATE: RefCell<Vec<State>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn exact(c: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: ((c >> 16) & 0xFF) as f32 / 255.0, g: ((c >> 8) & 0xFF) as f32 / 255.0, b: (c & 0xFF) as f32 / 255.0, a }
}

/// Dolgu rengi (açık temada cama çevrilir).
pub(crate) fn rgb(c: u32, a: f32) -> D2D1_COLOR_F {
    let (c, a) = crate::tone::fill(c, a);
    exact(c, a)
}

/// Yazı ve simge rengi (açık temada mürekkebe çevrilir).
pub(crate) fn pen(c: u32, a: f32) -> D2D1_COLOR_F {
    let (c, a) = crate::tone::ink(c, a);
    exact(c, a)
}

/// CarlUI vurgu renginin geçerli temaya uygun tonu.
pub fn accent() -> u32 {
    crate::tone::accent(system_accent())
}

/// CarlUI'nin vurgu rengi (Görünüm > vurgu: palet, özel renk ya da duvar
/// kâğıdı); Windows'un vurgu rengi kullanılmaz. Koyu zemin tonudur: temayı
/// canlı izleyen pencereler bunu saklar, çizerken `tone::accent`ten geçirir.
pub fn system_accent() -> u32 {
    theme_accent(&carlui_core::config::load().theme)
}

/// `system_accent` elde olan ayardan (dosyayı yeniden okumadan); ayar
/// değişince pencereler vurgularını bununla yeniler.
pub fn theme_accent(t: &carlui_core::config::ThemeConfig) -> u32 {
    let a = t.accent_pair().0;
    (a.0 as u32) << 16 | (a.1 as u32) << 8 | a.2 as u32
}

pub(crate) fn text_format(dw: &IDWriteFactory, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(carlui_core::os::ui_font_w(), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr")).or_else(|_| dw.CreateTextFormat(w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr")))?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)?;
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        let _ = f.SetTrimming(&trim, None);
        Ok(f)
    }
}

fn text_width(dw: &IDWriteFactory, fmt: &IDWriteTextFormat, s: &str) -> f32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        dw.CreateTextLayout(&w, fmt, 2000.0, 100.0)
            .and_then(|l| {
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m).map(|_| m.widthIncludingTrailingWhitespace)
            })
            .unwrap_or(s.chars().count() as f32 * 7.5)
    }
}

/// `max` genişliğe satır kırılarak sığdırılan metnin yüksekliği.
fn text_height(dw: &IDWriteFactory, fmt: &IDWriteTextFormat, s: &str, max: f32) -> f32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        dw.CreateTextLayout(&w, fmt, max, 4000.0)
            .and_then(|l| {
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m).map(|_| m.height)
            })
            .unwrap_or(18.0)
    }
}

impl State {
    fn height(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0) + PAD
    }

    fn row_h(r: &Row, look: &Look) -> f32 {
        match r {
            Row::Header(_) => HEAD_H,
            Row::Sep => SEP_H,
            _ => look.item_h,
        }
    }

    fn hit(&self, y: f32) -> Option<usize> {
        (0..self.rows.len()).find(|&i| live(&self.rows[i]) && y >= self.tops[i] && y < self.tops[i + 1])
    }

    fn step(&mut self, dir: i32) {
        let items: Vec<usize> = (0..self.rows.len()).filter(|&i| live(&self.rows[i])).collect();
        if items.is_empty() {
            return;
        }
        let pos = self.hover.and_then(|h| items.iter().position(|&i| i == h));
        let next = match (pos, dir) {
            (None, d) if d > 0 => 0,
            (None, _) => items.len() - 1,
            (Some(p), d) => (p as i32 + d).rem_euclid(items.len() as i32) as usize,
        };
        self.hover = Some(items[next]);
    }

    fn paint(&mut self, hwnd: HWND) -> Result<()> {
        let s = self.scale;
        let (w, h) = ((self.width * s).ceil() as u32, (self.height() * s).ceil() as u32);
        if self.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: crate::gfx::rt_type(),
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: D2D_SIZE_U { width: w, height: h }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
            let rt = unsafe { self.factory.CreateHwndRenderTarget(&props, &hp)? };
            unsafe { rt.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: 0.0 }) };
            self.bitmaps = self
                .rows
                .iter()
                .map(|r| match r {
                    Row::Item { icon: Icon::Image(img), .. } | Row::Label(_, Icon::Image(img)) => unsafe { rt.CreateBitmapFromWicBitmap(img, None).ok() },
                    _ => None,
                })
                .collect();
            self.shell.lost();
            self.rt = Some(rt);
        }
        let rt = self.rt.clone().unwrap();
        let look = self.look;
        let text = text_format(&self.dw, look.font, DWRITE_FONT_WEIGHT_NORMAL)?;
        let keys = text_format(&self.dw, look.font, DWRITE_FONT_WEIGHT_NORMAL)?;
        unsafe { keys.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)? };
        let head = text_format(&self.dw, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let glyphs = unsafe {
            self.dw
                .CreateTextFormat(carlui_core::os::icon_font_w(), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, look.glyph, w!("tr-tr"))
                .or_else(|_| self.dw.CreateTextFormat(w!("Segoe MDL2 Assets"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, look.glyph, w!("tr-tr")))?
        };
        unsafe {
            glyphs.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            glyphs.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        }
        let w = self.width;
        let ht = self.height();
        unsafe {
            rt.BeginDraw();
            self.shell.paint(&rt, w, ht, s)?;
            let brush = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None);
            let white = brush(pen(0xFFFFFF, 0.93))?;
            let dim = brush(pen(0xFFFFFF, 0.55))?;
            let accent = brush(self.accent)?;
            let line = brush(rgb(0xFFFFFF, 0.10))?;
            let soft = brush(pen(0xFFFFFF, 0.70))?;
            let hover = brush(select(self.tint, 1.0))?;
            let round = carlui_core::corner::CONTROL;
            for (i, r) in self.rows.iter().enumerate() {
                let (y0, y1) = (self.tops[i], self.tops[i + 1]);
                let mid = (y0 + y1) / 2.0;
                // Çok satırlı satırda simge ilk satırın hizasında durur.
                let imid = y0 + look.item_h.min(y1 - y0) / 2.0;
                let draw_text = |s: &str, x: f32, fmt: &IDWriteTextFormat, b: &ID2D1SolidColorBrush| {
                    let t: Vec<u16> = s.encode_utf16().collect();
                    rt.DrawText(&t, fmt, &D2D_RECT_F { left: x, top: y0, right: w - look.right, bottom: y1 }, b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                };
                let draw_icon = |icon: &Icon| match icon {
                    Icon::Glyph(c, col) => {
                        let t: Vec<u16> = carlui_core::os::glyph(*c).to_string().encode_utf16().collect();
                        let b = col.map(|c| brush(pen(c, 1.0)).ok()).flatten().unwrap_or_else(|| soft.clone());
                        rt.DrawText(&t, &glyphs, &D2D_RECT_F { left: 12.0, top: imid - 14.0, right: 12.0 + ICON + 6.0, bottom: imid + 14.0 }, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    Icon::Swatch(c, col) => {
                        let t: Vec<u16> = carlui_core::os::glyph(*c).to_string().encode_utf16().collect();
                        let b = brush(exact(*col, 1.0)).ok();
                        rt.DrawText(&t, &glyphs, &D2D_RECT_F { left: 12.0, top: imid - 14.0, right: 12.0 + ICON + 6.0, bottom: imid + 14.0 }, b.as_ref().unwrap_or(&white), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    Icon::Image(_) => {
                        if let Some(Some(bmp)) = self.bitmaps.get(i) {
                            let x = 15.0;
                            rt.DrawBitmap(bmp, Some(&D2D_RECT_F { left: x, top: imid - ICON / 2.0, right: x + ICON, bottom: imid + ICON / 2.0 }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                        }
                    }
                    Icon::None => {}
                };
                match r {
                    Row::Header(t) => draw_text(t, 14.0, &head, &accent),
                    Row::Sep => rt.FillRectangle(&D2D_RECT_F { left: 10.0, top: mid - 0.5, right: w - 10.0, bottom: mid + 0.5 }, &line),
                    Row::Label(t, icon) => {
                        draw_icon(icon);
                        draw_text(t, look.left, &text, &dim);
                    }
                    Row::Item { text: t, icon, .. } => {
                        if self.hover == Some(i) {
                            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: PAD, top: y0 + 1.0, right: w - PAD, bottom: y1 - 1.0 }, radiusX: round, radiusY: round };
                            rt.FillRoundedRectangle(&rr, &hover);
                        }
                        draw_icon(icon);
                        let (t, key) = split_key(t);
                        draw_text(t, look.left, &text, &white);
                        draw_text(key, look.left, &keys, &dim);
                    }
                    Row::Sub { text: t, icon, .. } => {
                        if self.hover == Some(i) || self.sub == Some(i) {
                            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: PAD, top: y0 + 1.0, right: w - PAD, bottom: y1 - 1.0 }, radiusX: round, radiusY: round };
                            rt.FillRoundedRectangle(&rr, &hover);
                        }
                        draw_icon(icon);
                        draw_text(t, look.left, &text, &white);
                        // Ok, fontta aranmadan çizgiyle çizilir.
                        let x = w - look.right;
                        let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
                        rt.DrawLine(p(x - 4.0, mid - 4.0), p(x, mid), &dim, 1.2, None);
                        rt.DrawLine(p(x, mid), p(x - 4.0, mid + 4.0), &dim, 1.2, None);
                    }
                }
            }
            if rt.EndDraw(None, None).is_err() {
                self.rt = None;
            }
        }
        Ok(())
    }
}

/// Durum ödünçteyken yapılamayan iş (pencere açmak/kapatmak mesaj yollar).
enum Then {
    Nothing,
    /// `level` menüsündeki satırın alt menüsünü aç; `true`: ilk öğe seçili.
    Open(usize, usize, bool),
    /// `level`den derin menüleri kapat.
    Close(usize),
}

/// `level`den derin alt menüleri kapatır.
fn close_subs(level: usize) {
    let gone: Vec<HWND> = STATE.with(|st| {
        let mut g = st.borrow_mut();
        let gone = g.iter().skip(level + 1).map(|s| s.hwnd).collect();
        g.truncate(level + 1);
        if let Some(s) = g.get_mut(level) {
            s.sub = None;
            unsafe {
                let _ = InvalidateRect(s.hwnd, None, false);
            }
        }
        gone
    });
    for h in gone {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

fn open_sub(level: usize, row: usize, first: bool) {
    close_subs(level);
    let Some((owner, rows, scale, look, top)) = STATE.with(|st| {
        let g = st.borrow();
        let s = g.get(level)?;
        let Some(Row::Sub { rows, .. }) = s.rows.get(row) else { return None };
        Some((s.hwnd, rows.clone(), s.scale, s.look, s.tops[row]))
    }) else {
        return;
    };
    let Some(mut child) = build(rows, None, scale, look, None) else { return };
    if first {
        child.step(1);
    }
    let size = child.pixels();
    let (at, area) = unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(owner, &mut r);
        let area = monitor(POINT { x: r.left, y: r.top }).rcWork;
        let lap = (3.0 * scale) as i32;
        let x = if r.right - lap + size.0 > area.right && r.left + lap - size.0 >= area.left { r.left + lap - size.0 } else { r.right - lap };
        ((x, r.top + ((top - PAD) * scale) as i32), area)
    };
    let at = (at.0.min(area.right - size.0).max(area.left), at.1.min(area.bottom - size.1).max(area.top));
    let Some(hwnd) = create(owner, at, size, WS_EX_NOACTIVATE, &mut child) else { return };
    child.hwnd = hwnd;
    STATE.with(|st| {
        let mut g = st.borrow_mut();
        if let Some(s) = g.get_mut(level) {
            s.sub = Some(row);
            s.hover = Some(row);
        }
        g.push(child);
    });
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(owner, None, false);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    let mut handled = true;
    let mut ret = 0;
    let mut then = Then::Nothing;
    STATE.with(|st| {
        let Ok(mut g) = st.try_borrow_mut() else { handled = false; return };
        let Some(level) = g.iter().position(|s| s.hwnd == hwnd) else { handled = false; return };
        let has_sub = g.len() > level + 1;
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                let _ = g[level].paint(hwnd);
                let _ = EndPaint(hwnd, &ps);
            }
            WM_MOUSEMOVE => {
                // Fare alt menüde: üst menüde onu açan satır seçili kalsın.
                if level > 0 {
                    let up = &mut g[level - 1];
                    if up.hover != up.sub {
                        up.hover = up.sub;
                        let _ = InvalidateRect(up.hwnd, None, false);
                    }
                }
                let s = &mut g[level];
                let h = s.hit(y / s.scale);
                if h != s.hover {
                    s.hover = h;
                    let _ = InvalidateRect(hwnd, None, false);
                    if has_sub {
                        SetTimer(hwnd, 1, SUB_DELAY, None);
                    } else if let Some(i) = h.filter(|&i| matches!(s.rows[i], Row::Sub { .. })) {
                        then = Then::Open(level, i, false);
                    }
                }
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
            }
            WM_TIMER => {
                let _ = KillTimer(hwnd, 1);
                let s = &g[level];
                match s.hover {
                    h if h == s.sub => {}
                    Some(i) if matches!(s.rows[i], Row::Sub { .. }) => then = Then::Open(level, i, false),
                    _ => then = Then::Close(level),
                }
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                let s = &mut g[level];
                s.hover = s.sub;
                let _ = InvalidateRect(hwnd, None, false);
            }
            WM_LBUTTONUP => {
                let s = &g[level];
                match s.hit(y / s.scale).map(|i| (i, &s.rows[i])) {
                    Some((_, Row::Item { id, .. })) => {
                        let id = *id;
                        g[0].result = Some(id);
                        g[0].done = true;
                    }
                    Some((i, Row::Sub { .. })) if s.sub != Some(i) => then = Then::Open(level, i, false),
                    _ => {}
                }
            }
            // Klavye hep kökte; tuş, içinde seçim olan en derin menüye gider.
            WM_KEYDOWN => {
                let k = (0..g.len()).rev().find(|&k| k == 0 || g[k].hover.is_some()).unwrap_or(0);
                let sub_row = g[k].hover.filter(|&h| matches!(g[k].rows[h], Row::Sub { .. }));
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_ESCAPE | VK_LEFT if k > 0 => then = Then::Close(k - 1),
                    VK_ESCAPE => g[0].done = true,
                    v @ (VK_DOWN | VK_UP) => {
                        g[k].step(if v == VK_DOWN { 1 } else { -1 });
                        let _ = InvalidateRect(g[k].hwnd, None, false);
                        if g.len() > k + 1 {
                            then = Then::Close(k);
                        }
                    }
                    VK_RIGHT => {
                        if let Some(i) = sub_row {
                            then = Then::Open(k, i, true);
                        }
                    }
                    VK_RETURN | VK_SPACE => {
                        let id = match g[k].hover.map(|h| &g[k].rows[h]) {
                            Some(Row::Item { id, .. }) => Some(*id),
                            Some(_) => None,
                            None => g[0].default,
                        };
                        if let Some(i) = sub_row {
                            then = Then::Open(k, i, true);
                        } else if id.is_some() {
                            g[0].result = id;
                            g[0].done = true;
                        }
                    }
                    _ => {}
                }
            }
            WM_ACTIVATE if level == 0 && (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => g[0].done = true,
            // Alt menüye tıklamak kökü etkinlikten düşürüp menüyü kapatmasın.
            WM_MOUSEACTIVATE if level > 0 => ret = MA_NOACTIVATE as isize,
            _ => handled = false,
        }
    });
    match then {
        Then::Open(level, row, first) => open_sub(level, row, first),
        Then::Close(level) => close_subs(level),
        Then::Nothing => {}
    }
    if handled { LRESULT(ret) } else { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn register() -> PCWSTR {
    let name = w!("CarlUI.GlassMenu");
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
    name
}

/// Menüyü `at` noktasının üstüne (sığmazsa altına), yatayda ortalı açar;
/// seçilen öğenin kimliği.
/// `accent`: başlık rengi (0xRRGGBB), `None` ise renksiz (soluk beyaz).
pub fn run(owner: HWND, rows: Vec<Row>, accent: Option<u32>, at: (i32, i32)) -> Option<usize> {
    run_side(owner, rows, accent, at, 0)
}

/// Windows bağlam menüsü gibi açar: sol üst köşe `at` noktasında, sağa ve
/// aşağı doğru. Çalışma alanının sağına/altına sığmazsa sola/yukarı döner.
pub fn run_popup(owner: HWND, rows: Vec<Row>, accent: Option<u32>, at: (i32, i32)) -> Option<usize> {
    run_side(owner, rows, accent, at, POPUP)
}

/// `run_popup` gibi; `default` kimlikli öğe baştan seçili gelir ve fare
/// başka bir öğenin üstünde değilken Enter onu seçer (onay soruları için).
pub fn run_popup_default(owner: HWND, rows: Vec<Row>, accent: Option<u32>, at: (i32, i32), default: usize) -> Option<usize> {
    open(owner, rows, accent, at, POPUP, Some(default), ROOMY)
}

/// `run_popup`ın sağ tık için daha sık hâli. Yazıda üç boşluktan sonrası
/// (kısayol) sağa yaslanır; `Row::Sub` alt menü açar.
pub fn run_context(owner: HWND, rows: Vec<Row>, at: (i32, i32)) -> Option<usize> {
    open(owner, rows, None, at, POPUP, None, DENSE)
}

const POPUP: i32 = 2;

/// Windows bağlam menüsü konumu: `at` sol üst köşe; sığmayan yönde çevrilir,
/// yine de `area` dışına taşmaz.
fn popup_origin(at: (i32, i32), size: (i32, i32), area: RECT) -> (i32, i32) {
    let flip = |p: i32, len: i32, lo: i32, hi: i32| {
        let p = if p + len > hi && p - len >= lo { p - len } else { p };
        p.min(hi - len).max(lo)
    };
    (flip(at.0, size.0, area.left, area.right), flip(at.1, size.1, area.top, area.bottom))
}

/// `run` gibi; `side` 0: noktanın üstünde ortalı, 1: noktanın sağında,
/// -1: noktanın solunda (dikeyde ortalı) — yan dock için.
pub fn run_side(owner: HWND, rows: Vec<Row>, accent: Option<u32>, at: (i32, i32), side: i32) -> Option<usize> {
    open(owner, rows, accent, at, side, None, ROOMY)
}

impl State {
    /// Pencerenin gerçek piksel boyutu.
    fn pixels(&self) -> (i32, i32) {
        ((self.width * self.scale).ceil() as i32, (self.height() * self.scale).ceil() as i32)
    }
}

fn monitor(at: POINT) -> MONITORINFO {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    mi
}

/// Satırları ölçer; pencere henüz yoktur.
fn build(rows: Vec<Row>, accent: Option<u32>, scale: f32, look: Look, default: Option<usize>) -> Option<State> {
    let factory: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()? };
    let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()? };
    let body = text_format(&dw, look.font, DWRITE_FONT_WEIGHT_NORMAL).ok()?;
    let mut width: f32 = look.min_w;
    for r in &rows {
        let tw = match r {
            Row::Item { text, .. } => {
                let (t, key) = split_key(text);
                let k = if key.is_empty() { 0.0 } else { KEY_GAP + text_width(&dw, &body, key) };
                look.left + text_width(&dw, &body, t) + k + look.right + 2.0
            }
            Row::Sub { text, .. } => look.left + text_width(&dw, &body, text) + KEY_GAP + look.right,
            Row::Label(text, _) | Row::Header(text) => look.left + text_width(&dw, &body, text) + look.right + 2.0,
            Row::Sep => 0.0,
        };
        width = width.max(tw);
    }
    let width = width.min(MAX_W).ceil();
    // Sığmayan yazı kesilmez, alt satıra iner; satır yazının boyu kadar uzar.
    let room = width - look.left - look.right;
    let mut tops = vec![PAD];
    for r in &rows {
        let h = match r {
            Row::Item { text, .. } | Row::Label(text, _) if look.wrap => State::row_h(r, &look).max(text_height(&dw, &body, text, room) + 12.0),
            _ => State::row_h(r, &look),
        };
        tops.push(tops.last().unwrap() + h);
    }
    let hover = default.and_then(|d| rows.iter().position(|r| matches!(r, Row::Item { id, .. } if *id == d)));
    Some(State { hwnd: HWND::default(), look, sub: None, rows, tops, width, scale, hover, default, result: None, done: false, accent: accent.map(|c| pen(c, 1.0)).unwrap_or(pen(0xFFFFFF, 0.55)), tint: self::accent(), factory, dw, rt: None, bitmaps: Vec::new(), shell: Shell::default() })
}

/// Cam menü penceresini oluşturur (göstermez) ve `st`ye zeminini verir.
fn create(owner: HWND, at: (i32, i32), size: (i32, i32), ex: WINDOW_EX_STYLE, st: &mut State) -> Option<HWND> {
    let class = register();
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | ex, class, w!(""), WS_POPUP, at.0, at.1, size.0, size.1, owner, None, inst, None).ok()?;
        st.shell = Shell::attach(hwnd, at, size, st.scale);
        Some(hwnd)
    }
}

fn open(owner: HWND, rows: Vec<Row>, accent: Option<u32>, at: (i32, i32), side: i32, default: Option<usize>, look: Look) -> Option<usize> {
    let scale = unsafe { GetDpiForWindow(owner) }.max(96) as f32 / 96.0;
    let mut st = build(rows, accent, scale, look, default)?;
    let (pw, ph) = st.pixels();
    // Ekrana sığdır.
    let mi = monitor(POINT { x: at.0, y: at.1 });
    let mr = mi.rcMonitor;
    let (x, y) = match side {
        POPUP => popup_origin(at, (pw, ph), mi.rcWork),
        // Üste sığmazsa noktanın altına açılır; noktanın üstüne binerse tuşu
        // bırakmak imlecin altındaki öğeyi kendiliğinden seçerdi.
        0 => {
            let y = if at.1 - ph >= mr.top + 4 { at.1 - ph } else { (at.1 + 6).min(mr.bottom - ph - 4).max(mr.top + 4) };
            ((at.0 - pw / 2).clamp(mr.left + 4, mr.right - pw - 4), y)
        }
        s => {
            let x = if s > 0 { at.0 } else { at.0 - pw };
            (x.clamp(mr.left + 4, (mr.right - pw - 4).max(mr.left)), (at.1 - ph / 2).clamp(mr.top + 4, (mr.bottom - ph - 4).max(mr.top)))
        }
    };
    let hwnd = create(owner, (x, y), (pw, ph), WINDOW_EX_STYLE(0), &mut st)?;
    st.hwnd = hwnd;
    STATE.with(|s| *s.borrow_mut() = vec![st]);
    unsafe {
        // Menü bir basma anında açıldıysa sahip pencere fareyi yakalamış
        // olabilir; bırakmazsak menü hiçbir fare olayı almaz.
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        let mut msg = MSG::default();
        while !STATE.with(|s| s.borrow().first().map(|s| s.done).unwrap_or(true)) {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            // Menü dışına tıklama: iptal (tıklama da yerine ulaşsın).
            if matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN) {
                STATE.with(|s| {
                    let mut g = s.borrow_mut();
                    if g.iter().all(|s| s.hwnd != msg.hwnd) {
                        if let Some(root) = g.first_mut() {
                            root.done = true;
                        }
                    }
                });
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        close_subs(0);
        let _ = DestroyWindow(hwnd);
    }
    STATE.with(|s| std::mem::take(&mut *s.borrow_mut())).into_iter().next().and_then(|s| s.result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: RECT = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 };

    #[test]
    fn shortcut_is_split_off() {
        assert_eq!(split_key("Yeniden adlandır   F2"), ("Yeniden adlandır", "F2"));
        assert_eq!(split_key("Aç"), ("Aç", ""));
    }

    #[test]
    fn popup_opens_down_right() {
        assert_eq!(popup_origin((2000, 100), (240, 300), AREA), (2000, 100));
    }

    #[test]
    fn popup_flips_at_right_and_bottom_edges() {
        assert_eq!(popup_origin((3800, 1000), (240, 300), AREA), (3560, 700));
    }

    #[test]
    fn popup_stays_inside_when_too_big() {
        assert_eq!(popup_origin((1950, 50), (240, 1200), AREA), (1950, 0));
        assert_eq!(popup_origin((3700, 500), (240, 600), AREA), (3460, 440));
    }
}
