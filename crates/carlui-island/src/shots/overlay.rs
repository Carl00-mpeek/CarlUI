//! Ekran görüntüsü düzenleyicisi: dondurulmuş kareyi tüm monitöre serer,
//! kullanıcı alanı sürükleyerek seçer, sonra kalemle çizer, yazı yazar,
//! silgiyle tek tek siler ya da geri alır; Kopyala / Kaydet ile biter.
//! Aynı pencere bildirimdeki "Düzenle" ile kayıtlı bir resmi de açar.
//!
//! Çizim Direct2D ile yapılır. Girdi soyut olaylarla gelir (`down/move/up/
//! key/char`): normalde pencere mesajlarından, oyun öndeyken (pencere odak
//! almaz) klavye/fare kancasından. Böylece oyun arka plana düşmez.
//!
//! Dosyalar:
//! - `input`: Düzenleyicide fare, klavye ve düğmeler
//! - `draw`: Düzenleyicinin çizimi: kare, işaretler, araç çubuğu ve QR düğmeleri

use super::capture::Frame;
use super::mouse;
use super::ocr::Word;
use super::qr::{self, Qr};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::*,
            Gdi::*,
            Imaging::*,
        },
        UI::WindowsAndMessaging::*,
    },
};

mod draw;
mod input;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Pen,
    Text,
    Eraser,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Tool(Tool),
    Color(usize),
    Undo,
    Copy,
    /// Seçimdeki yazıyı oku (OCR) ve panoya kopyala.
    Ocr,
    /// Seçimdeki yazıyı oku ve yerel modelle çevir.
    Translate,
    /// Seçili alandaki yazıyı kelime kelime seç (X).
    TextSel,
    /// Seçili alanı videoya kaydet.
    Record,
    Save,
    Close,
    /// Az kullanılan düğmeleri aç/kapat.
    More,
    /// Bulunan QR kodunun düğmesi: (sıra, eylem).
    Qr(usize, qr::Act),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Out {
    None,
    Cancel,
    Copy,
    /// Enter: ayardaki varsayılan eylem (kopyala / kaydet / ikisi).
    Enter,
    Ocr,
    Translate,
    Record,
    Save,
    Qr(usize, qr::Act),
    /// Metin seçme kipinde Ctrl+C: seçili kelimeler panoya.
    Text,
    /// Metin seçme açıldı: seçili alan OCR ile okunsun.
    TextSel,
}

/// Win+X: ekrandaki yazıyı seçme kipi. Kelimeler OCR ile arka planda okunur;
/// bir kelimeden sürükleyince okuma sırasıyla, boş yerden sürükleyince
/// dikdörtgenin değdiği kelimeler seçilir.
#[derive(Default)]
pub struct TextMode {
    pub words: Vec<Word>,
    /// Okunmayı bekleyen ekran sayısı.
    pub pending: usize,
    pub error: Option<String>,
    /// Okunan alan (resim koordinatı); dışı karartılır.
    area: (f32, f32, f32, f32),
    anchor: Option<usize>,
    rect: Option<(f32, f32, f32, f32)>,
    chosen: Vec<usize>,
}

impl TextMode {
    pub fn new(area: (f32, f32, f32, f32)) -> Self {
        Self { pending: 1, area, ..Default::default() }
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let p = 3.0;
        self.words.iter().position(|w| x >= w.r.0 - p && x <= w.r.2 + p && y >= w.r.1 - p && y <= w.r.3 + p)
    }

    fn nearest(&self, x: f32, y: f32) -> Option<usize> {
        let d = |w: &Word| {
            let dx = (w.r.0 - x).max(x - w.r.2).max(0.0);
            // Dikey uzaklık ağır basar: satır değiştirmek daha zor olsun.
            let dy = (w.r.1 - y).max(y - w.r.3).max(0.0) * 3.0;
            dx + dy
        };
        self.words.iter().enumerate().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).map(|(i, _)| i)
    }

    fn down(&mut self, x: f32, y: f32) {
        self.chosen.clear();
        match self.hit(x, y) {
            Some(i) => {
                self.anchor = Some(i);
                self.rect = None;
                self.chosen.push(i);
            }
            None => {
                self.anchor = None;
                self.rect = Some((x, y, x, y));
            }
        }
    }

    fn drag(&mut self, x: f32, y: f32) -> bool {
        if let Some(a) = self.anchor {
            if let Some(b) = self.nearest(x, y) {
                self.chosen = (a.min(b)..=a.max(b)).collect();
            }
            return true;
        }
        if let Some(r) = self.rect.as_mut() {
            r.2 = x;
            r.3 = y;
            let (l, t, rr, b) = (r.0.min(r.2), r.1.min(r.3), r.0.max(r.2), r.1.max(r.3));
            self.chosen = self.words.iter().enumerate().filter(|(_, w)| w.r.0 < rr && w.r.2 > l && w.r.1 < b && w.r.3 > t).map(|(i, _)| i).collect();
            return true;
        }
        false
    }

    fn up(&mut self) {
        self.anchor = None;
        self.rect = None;
    }

    pub fn selected(&self) -> String {
        let v: Vec<&Word> = self.chosen.iter().filter_map(|&i| self.words.get(i)).collect();
        super::ocr::join(&v)
    }
}

/// ⋯ açılma animasyonunun zamanlayıcısı.
pub const MORE_TIMER: usize = 0x4D;

const COLORS: [(u8, u8, u8); 4] = [(255, 59, 48), (255, 204, 0), (10, 132, 255), (255, 255, 255)];

#[derive(Clone, Debug)]
enum Mark {
    Stroke { pts: Vec<(f32, f32)>, color: usize, width: f32 },
    Text { x: f32, y: f32, s: String, color: usize, size: f32 },
}

pub struct Overlay {
    pub hwnd: HWND,
    pub frame: Frame,
    /// Düzenlenen dosya (bildirimden açıldıysa).
    pub editing: Option<PathBuf>,
    /// Oyun öndeyken: odak alınmaz, girdi kancadan gelir.
    pub passive: bool,
    s: f32,
    /// Resmin pencerede çizildiği yer ve ölçek (pencere px / resim px).
    ox: f32,
    oy: f32,
    k: f32,
    /// Seçim (resim koordinatı): x0, y0, x1, y1.
    sel: Option<(f32, f32, f32, f32)>,
    drag: Option<(f32, f32)>,
    tool: Tool,
    color: usize,
    marks: Vec<Mark>,
    typing: Option<usize>,
    hover: Option<Btn>,
    buttons: Vec<(Btn, D2D_RECT_F)>,
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    canvas: Option<Canvas>,
    round: Option<ID2D1StrokeStyle>,
    /// Seçimde bulunan QR kodları (seçim bitince taranır).
    pub qr: Vec<Qr>,
    /// Win+X metin seçme kipi (açıksa araç çubuğu ve alan seçimi yok).
    pub text: Option<TextMode>,
    /// Araç çubuğunda az kullanılan düğmeler açık mı.
    more: bool,
    /// ⋯ açılma oranı (0…1) ve animasyonun başladığı an/değer.
    more_p: f32,
    more_from: f32,
    more_at: Option<std::time::Instant>,
    /// Alan seçilince hemen kopyala (ayar shots.copy_on_select; Win+X'te kapalı).
    pub auto_copy: bool,
}

/// Bellekteki çizim yüzeyi (GDI bitmap'i); kapanınca tamamı geri verilir.
struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Result<Self> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_win32());
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bmp) => Ok(Self { dc, bmp, old: SelectObject(dc, bmp), w, h }),
                Err(e) => {
                    let _ = DeleteDC(dc);
                    Err(e)
                }
            }
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Yazılımla çizilen hedef + dondurulmuş kare. Pencereye doğrudan çizen
/// Direct2D hedefi (`CreateHwndRenderTarget`) kapandıktan sonra da süreçte
/// onlarca MB bırakıyor ve büyük ekranda her görüntüde biraz daha artıyordu;
/// kendi yüzeyimize çizip pencereye kopyalayınca bu kalmıyor.
/// Alan sırası önemli: `dib`, ona bağlı hedeften sonra bırakılmalı.
struct Canvas {
    rt: ID2D1RenderTarget,
    bmp: ID2D1Bitmap,
    dib: Dib,
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn col(c: (u8, u8, u8), a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.0 as f32 / 255.0, g: c.1 as f32 / 255.0, b: c.2 as f32 / 255.0, a }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl Overlay {
    pub fn new(hwnd: HWND, frame: Frame, editing: Option<PathBuf>, passive: bool, s: f32) -> Result<Self> {
        let factory: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let round = unsafe {
            factory
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() },
                    None,
                )
                .ok()
        };
        let mut o = Self {
            hwnd,
            frame,
            editing,
            passive,
            s,
            ox: 0.0,
            oy: 0.0,
            k: 1.0,
            sel: None,
            drag: None,
            tool: Tool::Select,
            color: 0,
            marks: Vec::new(),
            typing: None,
            hover: None,
            buttons: Vec::new(),
            factory,
            dw,
            canvas: None,
            round,
            qr: Vec::new(),
            text: None,
            more: false,
            more_p: 0.0,
            more_from: 0.0,
            more_at: None,
            auto_copy: false,
        };
        o.layout();
        if o.editing.is_some() {
            // Düzenleme: resmin tamamı seçili, kalemle başla.
            o.sel = Some((0.0, 0.0, o.frame.w as f32, o.frame.h as f32));
            o.tool = Tool::Pen;
            o.scan_qr();
        }
        Ok(o)
    }

    /// Seçili alandaki QR kodlarını bul (bkz. `qr`).
    fn scan_qr(&mut self) {
        self.qr = match self.sel_norm() {
            Some((a, b, c, d)) => qr::scan(&self.frame.px, self.frame.w, self.frame.h, (a as u32, b as u32, c.ceil() as u32, d.ceil() as u32)),
            None => Vec::new(),
        };
        if !self.qr.is_empty() {
            let kinds: Vec<_> = self.qr.iter().map(|q| format!("{:?}", q.kind)).collect();
            carlui_core::info!("ekran görüntüsü: QR bulundu ({})", kinds.join(", "));
        }
    }

    fn win_size(&self) -> (f32, f32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        ((r.right - r.left) as f32, (r.bottom - r.top) as f32)
    }

    /// Resmi pencereye yerleştir: ekran görüntüsü birebir, düzenlenen resim sığdırılır.
    fn layout(&mut self) {
        let (ww, wh) = self.win_size();
        let (iw, ih) = (self.frame.w as f32, self.frame.h as f32);
        self.k = if self.editing.is_some() { (ww * 0.86 / iw).min((wh * 0.8) / ih).min(1.0) } else { 1.0 };
        self.ox = ((ww - iw * self.k) / 2.0).round();
        self.oy = if self.editing.is_some() { ((wh - ih * self.k) / 2.0 - 30.0 * self.s).round().max(10.0) } else { 0.0 };
    }

    /// Monitörler (resim koordinatı); düzenlenen resimde resmin tamamı.
    fn mon_rects(&self) -> Vec<D2D_RECT_F> {
        let r = self.frame.rect;
        let v: Vec<D2D_RECT_F> = self
            .frame
            .monitors
            .iter()
            .map(|m| rect((m.left - r.left) as f32, (m.top - r.top) as f32, (m.right - r.left) as f32, (m.bottom - r.top) as f32))
            .collect();
        if v.is_empty() || self.editing.is_some() {
            vec![rect(0.0, 0.0, self.frame.w as f32, self.frame.h as f32)]
        } else {
            v
        }
    }

    /// Resim noktasının bulunduğu monitör (yoksa ilki).
    fn mon_at(&self, x: f32, y: f32) -> D2D_RECT_F {
        let v = self.mon_rects();
        v.iter().find(|m| inside(m, x, y)).copied().unwrap_or(v[0])
    }

    fn to_img(&self, x: f32, y: f32) -> (f32, f32) {
        (((x - self.ox) / self.k).clamp(0.0, self.frame.w as f32), ((y - self.oy) / self.k).clamp(0.0, self.frame.h as f32))
    }

    fn to_win(&self, x: f32, y: f32) -> (f32, f32) {
        (self.ox + x * self.k, self.oy + y * self.k)
    }

    fn sel_norm(&self) -> Option<(f32, f32, f32, f32)> {
        self.sel.map(|(a, b, c, d)| (a.min(c), b.min(d), a.max(c), b.max(d)))
    }

    /// Seçili alan, görüntü pikseli olarak (x0, y0, x1, y1).
    pub fn sel_px(&self) -> Option<(u32, u32, u32, u32)> {
        self.sel_norm().map(|(a, b, c, d)| (a.max(0.0) as u32, b.max(0.0) as u32, c.ceil().max(0.0) as u32, d.ceil().max(0.0) as u32))
    }

    pub fn debug_sel(&self) -> Option<(f32, f32, f32, f32)> {
        self.sel
    }

    pub fn has_selection(&self) -> bool {
        self.sel_norm().is_some_and(|(a, b, c, d)| c - a >= 2.0 && d - b >= 2.0) && self.drag.is_none()
    }

    /// Seçili alanı çizimleriyle birlikte PNG olarak üretir.
    pub fn render_png(&self) -> Option<(Vec<u8>, u32, u32)> {
        let (a, b, c, d) = self.sel_norm()?;
        let (x0, y0) = (a.floor().max(0.0), b.floor().max(0.0));
        let (w, h) = ((c - x0).round().max(1.0) as u32, (d - y0).round().max(1.0) as u32);
        let wic = carlui_clip::image::wic()?;
        unsafe {
            let target = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = self.factory.CreateWicBitmapRenderTarget(&target, &props).ok()?;
            let bmp = Self::bitmap(&rt, &self.frame).ok()?;
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: -x0, M32: -y0 });
            let full = rect(0.0, 0.0, self.frame.w as f32, self.frame.h as f32);
            rt.DrawBitmap(&bmp, Some(&full), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            self.draw_marks(&rt, false).ok()?;
            rt.EndDraw(None, None).ok()?;
            let png = carlui_clip::image::encode_png(&wic, &target.cast().ok()?)?;
            Some((png, w, h))
        }
    }

    /// ⋯ animasyonunun bir adımı (WM_TIMER, MORE_TIMER).
    pub fn tick(&mut self) {
        let Some(at) = self.more_at else { return };
        let t = (at.elapsed().as_secs_f32() / 0.18).min(1.0);
        let e = 1.0 - (1.0 - t).powi(3);
        let to = if self.more { 1.0 } else { 0.0 };
        self.more_p = self.more_from + (to - self.more_from) * e;
        if t >= 1.0 {
            self.more_p = to;
            self.more_at = None;
            unsafe {
                let _ = KillTimer(self.hwnd, MORE_TIMER);
            }
        }
        self.redraw();
    }

    pub fn resized(&mut self) {
        self.canvas = None;
        self.layout();
        self.redraw();
    }
}
