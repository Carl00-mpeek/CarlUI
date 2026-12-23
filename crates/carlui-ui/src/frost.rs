//! Bu modül "Windows 10'un pencere bulanıklığı köşeleri yuvarlatılamıyor"
//! sorununu çözüyor: DWM bulanıklığı pencere bölgesini saymaz, dikdörtgenin
//! tamamını boyar. Kısa ömürlü pencereler (sağ tık menüsü) için arkadaki
//! görüntü açılırken bir kez alınıp burada bulanıklaştırılır; pencere onu
//! kenarı yumuşatılmış yuvarlak bir şekle kendisi çizer.
//!
//! `Shell` bunun üstünde CarlUI'nin ortak küçük pencere gövdesidir: menüler,
//! klasör ızgarası ve açılır pencereler aynı buzlu zemini, yumuşak köşeyi ve
//! ince kenarı buradan alır.

use crate::glassmenu::{exact, rgb};
use windows::{
    core::Result,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            Dwm::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        UI::WindowsAndMessaging::{GetWindowLongW, SetWindowLongW, GWL_STYLE, WS_THICKFRAME},
    },
};

/// Menü gövdesinin yarıçapı. Pencere bölgesi bir piksel kırptığı için ekranda
/// `corner::SURFACE` kadar görünür.
pub const ROUND: f32 = carlui_core::corner::SURFACE + 1.0;

/// Bulanıklık bu oranda küçültülmüş görüntüde yapılır.
const DOWN: i32 = 4;
/// Küçük görüntüde kutu yarıçapı (üç geçiş, Gauss'a yakın).
const BLUR: usize = 3;
/// Kenardaki rengin doğru çıkması için dışarıdan alınan pay (küçük piksel).
const EDGE: i32 = 8;

/// Bulanık arka plan: opak BGRA, `scale()` kat büyütülerek çizilir.
pub(crate) struct Frost {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Frost {
    pub(crate) fn scale() -> f32 {
        DOWN as f32
    }

    /// Pencerenin sol üst köşesinin görüntü içindeki yeri (ekran pikseli).
    pub(crate) fn inset() -> f32 {
        (EDGE * DOWN) as f32
    }

    /// Ekranın `at` noktasındaki `size` boyutlu parçası.
    pub(crate) fn capture(at: (i32, i32), size: (i32, i32)) -> Option<Self> {
        let (w, h) = (size.0 / DOWN + 1 + EDGE * 2, size.1 / DOWN + 1 + EDGE * 2);
        let mut px = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let screen = GetDC(HWND::default());
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, bmp);
            SetStretchBltMode(dc, HALFTONE);
            let ok = StretchBlt(dc, 0, 0, w, h, screen, at.0 - EDGE * DOWN, at.1 - EDGE * DOWN, w * DOWN, h * DOWN, SRCCOPY).as_bool();
            SelectObject(dc, old);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(dc);
            ReleaseDC(HWND::default(), screen);
            if !ok || lines != h {
                return None;
            }
        }
        let (w, h) = (w as usize, h as usize);
        for _ in 0..3 {
            blur(&mut px, w, h, 4, w * 4);
            blur(&mut px, h, w, w * 4, 4);
        }
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Some(Self { w: w as u32, h: h as u32, px })
    }
}

/// `lines` sıranın her birini `len` boyunca yumuşatır; uçta son renk sürer.
fn blur(px: &mut [u8], len: usize, lines: usize, step: usize, stride: usize) {
    let n = (BLUR * 2 + 1) as u32;
    let mut row = vec![0u32; len];
    for l in 0..lines {
        for c in 0..3 {
            let at = |i: usize| l * stride + i * step + c;
            for (i, v) in row.iter_mut().enumerate() {
                *v = px[at(i)] as u32;
            }
            let get = |i: isize| row[i.clamp(0, len as isize - 1) as usize];
            let r = BLUR as isize;
            let mut sum: u32 = (-r..=r).map(get).sum();
            for i in 0..len {
                px[at(i)] = ((sum + n / 2) / n) as u8;
                sum = sum + get(i as isize + r + 1) - get(i as isize - r);
            }
        }
    }
}

/// Pencerenin çizdiği alfayı DWM'e uygulatır (bulanıklık olmadan): boş
/// bölgeli "blur behind" Windows 10'da yalnızca saydamlığı açar.
pub(crate) fn per_pixel_alpha(hwnd: HWND) {
    unsafe {
        let none = CreateRectRgn(0, 0, -1, -1);
        let bb = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: true.into(), hRgnBlur: none, fTransitionOnMaximized: false.into() };
        let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
        let _ = DeleteObject(none);
    }
}

/// Küçük pencerenin ortak gövdesi. Windows 11'de cam ve köşe DWM'indir;
/// Windows 10'da ikisini de pencere kendisi çizer.
#[derive(Default)]
pub struct Shell {
    hwnd: HWND,
    scale: f32,
    size: (i32, i32),
    /// Gövde burada çiziliyor (Windows 10).
    drawn: bool,
    /// Sağ tık menüsü: Windows 10'da gövde Windows menüsünün düz rengidir.
    menu: bool,
    frost: Option<Frost>,
    bmp: Option<ID2D1Bitmap>,
}

impl Shell {
    /// Pencere gösterilmeden önce çağrılır: arkadaki görüntü o an alınır.
    pub fn attach(hwnd: HWND, at: (i32, i32), size: (i32, i32), scale: f32) -> Self {
        let mut s = Self::solid(hwnd, scale);
        s.refresh(at, size);
        s
    }

    /// `attach`in görüntüsüz hâli: Windows 10'da zemin düz renktir. Yeri
    /// değişebilen (sürüklenen) pencereler için; görüntü geride kalmaz.
    pub fn solid(hwnd: HWND, scale: f32) -> Self {
        let s = Self { hwnd, scale, drawn: !carlui_core::os::is_win11(), ..Default::default() };
        unsafe {
            let on = i32::from(!crate::tone::light());
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
            if s.drawn {
                // Kalın çerçeve bölgeli pencerede klasik kenarlık çizer.
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_THICKFRAME.0 as i32));
                per_pixel_alpha(hwnd);
                return s;
            }
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
            let border: u32 = if crate::tone::light() { 0x00E4DCD8 } else { 0x00505050 };
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as _, 4);
        }
        crate::tone::glass_frame(hwnd);
        s
    }

    /// Sağ tık menüsünün gövdesi: Windows 10'da Windows menüsüyle aynı düz renk, Windows 11'de cam.
    pub fn menu(hwnd: HWND, size: (i32, i32), scale: f32) -> Self {
        let mut s = Self { menu: true, ..Self::solid(hwnd, scale) };
        if s.drawn {
            s.region(size);
        }
        s
    }

    /// Gövdeyi pencere mi çiziyor (alfalı hedef gerekir)?
    pub fn drawn(&self) -> bool {
        self.drawn
    }

    /// Yer ya da boyut değişti: zemin ve köşe yenilenir. Yeni görüntü için
    /// pencere o an gizli olmalıdır, yoksa kendi görüntüsünü alır.
    pub fn refresh(&mut self, at: (i32, i32), size: (i32, i32)) {
        if !self.drawn {
            return;
        }
        self.region(size);
        self.frost = if crate::tone::win10_blur() { Frost::capture(at, size) } else { None };
        self.bmp = None;
    }

    /// Bölge yalnızca gölgeyi ve tıklamayı köşeye uydurur; kenar yumuşatması
    /// kesilmesin diye çizilen köşeden 1 px dardır. Bölge pencerenin olur.
    fn region(&mut self, size: (i32, i32)) {
        if self.size == size {
            return;
        }
        self.size = size;
        let d = ((ROUND * self.scale - 1.0) * 2.0) as i32;
        unsafe {
            let _ = SetWindowRgn(self.hwnd, CreateRoundRectRgn(0, 0, size.0 + 1, size.1 + 1, d, d), false);
        }
    }

    /// Pencere başka ölçekte gösterilecek; `refresh`ten önce çağrılır.
    pub fn rescale(&mut self, scale: f32) {
        if self.scale != scale {
            self.scale = scale;
            self.size = (0, 0);
        }
    }

    /// Çizim hedefi yeniden kuruldu; eski hedefin bitmap'i atılır.
    pub fn lost(&mut self) {
        self.bmp = None;
    }

    /// Hedefi temizler ve gövdeyi çizer. `w`, `h` mantıksal boyuttur; hedefin
    /// dönüşümü `s` ölçeğinde olmalıdır (`BeginDraw`dan sonra çağrılır).
    pub fn paint(&mut self, rt: &ID2D1RenderTarget, w: f32, h: f32, s: f32) -> Result<()> {
        unsafe {
            rt.Clear(Some(&if self.drawn { exact(0, 0.0) } else { crate::tone::backdrop() }));
            let brush = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None);
            let r = if self.drawn { ROUND } else { 0.0 };
            let body = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, radiusX: r, radiusY: r };
            let flat = self.drawn && self.menu;
            if flat {
                self.region(((w * s).ceil() as i32, (h * s).ceil() as i32));
                rt.FillRoundedRectangle(&body, &brush(crate::tone::menu_base())?);
            } else if self.drawn {
                self.region(((w * s).ceil() as i32, (h * s).ceil() as i32));
                if let (None, Some(f)) = (&self.bmp, &self.frost) {
                    let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                    self.bmp = rt.CreateBitmap(D2D_SIZE_U { width: f.w, height: f.h }, Some(f.px.as_ptr().cast()), f.w * 4, &props).ok();
                }
                if let Some(b) = &self.bmp {
                    let (k, d) = (Frost::scale() / s, -Frost::inset() / s);
                    let props = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
                    let place = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: d, M32: d } };
                    rt.FillRoundedRectangle(&body, &rt.CreateBitmapBrush(b, Some(&props), Some(&place))?);
                }
                rt.FillRoundedRectangle(&body, &brush(crate::tone::win10_base(self.bmp.is_some()))?);
            }
            if !flat {
                rt.FillRoundedRectangle(&body, &brush(rgb(0x1A1A1E, 0.38))?);
            }
            // Ayar açıksa üstten ince parlama.
            if carlui_core::theme::gloss() && !flat {
                let shine = rt.CreateGradientStopCollection(
                    &[D2D1_GRADIENT_STOP { position: 0.0, color: rgb(0xFFFFFF, 0.07) }, D2D1_GRADIENT_STOP { position: 1.0, color: rgb(0xFFFFFF, 0.0) }],
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?;
                let grad = rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 }, endPoint: D2D_POINT_2F { x: 0.0, y: 90.0 } }, None, &shine)?;
                rt.FillRoundedRectangle(&body, &grad);
            }
            if self.drawn {
                let half = 0.5 / s;
                let edge = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: half, top: half, right: w - half, bottom: h - half }, radiusX: ROUND - half, radiusY: ROUND - half };
                rt.DrawRoundedRectangle(&edge, &brush(rgb(0xFFFFFF, 0.12))?, 1.0 / s, None);
            }
        }
        Ok(())
    }
}

/// Seçili ya da üstünde durulan satırın rengi: vurgunun hafif tonu.
/// `accent` geçerli temanın tonudur (`glassmenu::accent`).
pub fn select(accent: u32, k: f32) -> D2D1_COLOR_F {
    exact(accent, if crate::tone::light() { 0.20 } else { 0.30 } * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_flat_color_and_spreads_a_dot() {
        let (w, h) = (12, 9);
        let mut flat = vec![90u8; w * h * 4];
        blur(&mut flat, w, h, 4, w * 4);
        blur(&mut flat, h, w, w * 4, 4);
        assert!(flat.iter().all(|&v| v == 90));

        let mut dot = vec![0u8; w * h * 4];
        dot[(4 * w + 6) * 4] = 210;
        blur(&mut dot, w, h, 4, w * 4);
        assert_eq!(dot[(4 * w + 3) * 4], 30);
        assert_eq!(dot[(4 * w + 9) * 4], 30);
        assert_eq!(dot[(4 * w + 2) * 4], 0);
    }
}
