//! Bu modül "Windows 10 cam penceresinin başlık çubuğu bomboş" sorununu
//! çözüyor. Windows 10 başlık yazısını camın üstüne siyah kutuyla çizdiği için
//! `tone::glass_frame` sistem başlığını ve simgesini gizler; çerçeveye GDI ile
//! çizilen her şeyi de DWM kendi çerçevesinin altında bırakır. Bu yüzden
//! Ayarlar, Görev Yöneticisi, Carl Dosyalar gibi pencerelerin sol üstünde ne
//! ad ne simge kalıyordu.
//!
//! Çözüm Microsoft'un "özel çerçeve" yöntemi: istemci alanı başlık şeridini de
//! kaplar (`tone` içindeki `rim_proc`), küçült/büyüt/kapat düğmelerini DWM
//! çizmeye ve `DwmDefWindowProc` ile yönetmeye devam eder. Şeridin yüksekliği
//! (`inset`) pencereye özellik olarak yazılır; uygulama içeriğini bu kadar
//! aşağıdan başlatır, fare noktasından düşer ve şeride `draw` ile Windows 11
//! düzeninde simge + ad çizer. Windows 11'de ve camsız pencerelerde `inset`
//! 0'dır: sistem başlığı zaten görünür, hiçbir şey değişmez. Köşesi yumuşatılan
//! pencerelerde düğmeleri de biz çizeriz (bkz. `frame`).

use std::cell::RefCell;
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Imaging::*,
        },
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};

const PROP: PCWSTR = w!("CarlUI.CaptionInset");

/// Şerit yüksekliğini kaydeder (`rim_proc`, her `WM_NCCALCSIZE`'da).
pub(crate) fn set_inset(hwnd: HWND, px: i32) {
    unsafe {
        let _ = SetPropW(hwnd, PROP, HANDLE(px.max(0) as usize as _));
    }
}

/// Pencere yok edilirken (`rim_proc`, `WM_NCDESTROY`). Simge bitmap'i de burada
/// bırakılır: çizim hedefini ve onunla ekran kartı aygıtını ayakta tutar.
/// Süreç çıkışına kalırsa DXGI, DLL'ler kapanırken bırakıldığı için süreci
/// 0x87A (2170) ile düşürüyordu. Aynı iş parçacığındaki başka bir pencere
/// önbelleği ilk çizimde yeniden kurar.
pub(crate) fn clear(hwnd: HWND) {
    unsafe {
        let _ = RemovePropW(hwnd, PROP);
    }
    let old = CACHE.with(|c| c.try_borrow_mut().ok().and_then(|mut c| c.take()));
    drop(old);
}

/// İstemci alanının üstünde başlık için ayrılan şerit (fiziksel piksel).
/// Sistem başlığı görünen pencerelerde 0.
pub fn inset(hwnd: HWND) -> i32 {
    unsafe { GetPropW(hwnd, PROP).0 as isize as i32 }
}

/// `inset`, uygulamanın çizim ölçeğinde (DIP).
pub fn inset_dip(hwnd: HWND, scale: f32) -> f32 {
    inset(hwnd) as f32 / scale.max(0.01)
}

/// Pencere (ya da sahip olduğu bir açılır pencere) önde mi?
pub(crate) fn foreground(hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        fg == hwnd || (!fg.is_invalid() && GetAncestor(fg, GA_ROOTOWNER) == hwnd)
    }
}

struct Cache {
    dw: IDWriteFactory,
    wic: Option<IWICImagingFactory>,
    /// (hedef, boyut) → simge bitmap'i; bitmap çizim hedefine bağlıdır.
    icon: Option<(usize, i32, ID2D1Bitmap)>,
    font: Option<(i32, IDWriteTextFormat)>,
}

thread_local! {
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
}

fn icon_bitmap(c: &mut Cache, rt: &ID2D1RenderTarget, size: i32) -> Option<ID2D1Bitmap> {
    let key = rt.as_raw() as usize;
    if let Some((k, s, b)) = &c.icon {
        if *k == key && *s == size {
            return Some(b.clone());
        }
    }
    unsafe {
        if c.wic.is_none() {
            c.wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok();
        }
        let wic = c.wic.as_ref()?;
        let inst = GetModuleHandleW(None).ok()?;
        // Exe'nin gömülü simgesi (kaynak 1), DPI'a uygun boyda.
        let h = LoadImageW(inst, PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR).ok()?;
        let icon = HICON(h.0);
        let conv = crate::icons::hicon_bitmap(wic, icon);
        let _ = DestroyIcon(icon);
        let b = rt.CreateBitmapFromWicBitmap(&conv.ok()?, None).ok()?;
        c.icon = Some((key, size, b.clone()));
        Some(b)
    }
}

fn font(c: &mut Cache, px: i32) -> Option<IDWriteTextFormat> {
    if let Some((s, f)) = &c.font {
        if *s == px {
            return Some(f.clone());
        }
    }
    unsafe {
        let f = c.dw.CreateTextFormat(carlui_core::os::ui_font_w(), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px as f32, w!("tr-tr")).or_else(|_| c.dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px as f32, w!("tr-tr"))).ok()?;
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        let sign = c.dw.CreateEllipsisTrimmingSign(&f).ok();
        let _ = f.SetTrimming(&trim, sign.as_ref());
        c.font = Some((px, f.clone()));
        Some(f)
    }
}

/// Başlık şeridine uygulamanın simgesini ve pencere başlığını çizer
/// (Windows 11 düzeni: solda 16 px simge, yanında 12 px başlık). Şerit yoksa
/// hiçbir şey yapmaz. Çizim `BeginDraw` ile `EndDraw` arasında çağrılır;
/// dönüşüm geçici olarak sıfırlanır, sonra geri konur.
pub fn draw(rt: &ID2D1RenderTarget, hwnd: HWND) {
    let band = inset(hwnd);
    if band <= 0 {
        return;
    }
    CACHE.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            let Ok(dw) = (unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }) else { return };
            *cell = Some(Cache { dw, wic: None, icon: None, font: None });
        }
        let Some(c) = cell.as_mut() else { return };
        unsafe {
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let px = |v: i32| v * dpi / 96;
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let width = rc.right - rc.left;
            let mut old = Matrix3x2::default();
            rt.GetTransform(&mut old);
            rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            let active = foreground(hwnd);
            let size = px(16);
            let x = px(12);
            let mid = band as f32 / 2.0;
            if let Some(b) = icon_bitmap(c, rt, size) {
                let y = (mid - size as f32 / 2.0).round();
                let r = D2D_RECT_F { left: x as f32, top: y, right: (x + size) as f32, bottom: y + size as f32 };
                rt.DrawBitmap(&b, Some(&r), if active { 1.0 } else { 0.6 }, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf) as usize;
            if n > 0 {
                if let Some(f) = font(c, px(12)) {
                    let (ink, a) = crate::tone::ink(0xFFFFFF, if active { 0.92 } else { 0.5 });
                    let col = D2D1_COLOR_F { r: ((ink >> 16) & 0xFF) as f32 / 255.0, g: ((ink >> 8) & 0xFF) as f32 / 255.0, b: (ink & 0xFF) as f32 / 255.0, a };
                    if let Ok(brush) = rt.CreateSolidColorBrush(&col, None) {
                        let left = (x + size + px(12)) as f32;
                        // Sağda küçült/büyüt/kapat düğmelerine (3 × 46 px) yer kalır.
                        let right = (width - px(3 * 46 + 8)) as f32;
                        if right > left {
                            let r = D2D_RECT_F { left, top: mid - px(10) as f32, right, bottom: mid + px(10) as f32 };
                            rt.DrawText(&buf[..n], &f, &r, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                        }
                    }
                }
            }
            rt.SetTransform(&old);
        }
    });
}

/// Şeridi uygulamanın zemin tonuyla (`tone::base`) boyar ve `draw` ile
/// simge + başlığı çizer. Kendi zeminini şeride taşımayan pencereler için.
pub fn band(rt: &ID2D1RenderTarget, hwnd: HWND) {
    let band = inset(hwnd);
    if band <= 0 {
        return;
    }
    unsafe {
        let mut old = Matrix3x2::default();
        rt.GetTransform(&mut old);
        rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let (c, a) = crate::tone::base();
        if let Ok(b) = rt.CreateSolidColorBrush(&crate::glassmenu::exact(c, a), None) {
            rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: rc.right as f32, bottom: band as f32 }, &b);
        }
        rt.SetTransform(&old);
    }
    draw(rt, hwnd);
}
