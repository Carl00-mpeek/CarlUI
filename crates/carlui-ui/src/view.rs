//! Bu modül "her küçük araç için pencere, çizim ve girdi kodunu yeniden
//! yazmak" sorununu çözüyor: araçlar (yeniden adlandırma, disk analizörü)
//! yalnızca `View` özelliğini uygular; pencere, koyu akrilik zemin, DPI,
//! Direct2D çizimi, tıklama/klavye/tekerlek yönlendirmesi buradadır. Çizim
//! Ayarlar penceresindeki anlık modlu `Painter` ile yapılır.
//!
//! `noactivate` pencereler (alan kaydı hapı) tıklanınca bile etkinleşmez:
//! öndeki oyun odağı kaybetmez, tam ekrandan düşmez.

use crate::{
    glassmenu,
    paint::{Fonts, Painter, R},
    tween,
};
use std::{any::Any, cell::RefCell};
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dwm::*,
            Dxgi::Common::*,
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const WM_MOUSELEAVE: u32 = 0x02A3;

/// Zamanlayıcı ya da başka iş parçacığı pencereyi bu mesajla uyandırır (`View::tick`).
pub const WM_APP_TICK: u32 = WM_APP + 7;

pub struct Ctx {
    pub hwnd: HWND,
    pub close: bool,
}

pub fn ctrl() -> bool {
    unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 }
}

pub fn shift() -> bool {
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}

pub trait View: 'static {
    type A: Clone + 'static;
    fn paint(&mut self, p: &mut Painter<Self::A>, w: f32, h: f32);
    fn click(&mut self, a: Self::A, ctx: &mut Ctx);
    fn right_click(&mut self, _a: Self::A, _ctx: &mut Ctx) {}
    /// Tuş basıldı; `true` = işlendi.
    fn key(&mut self, _vk: u16, _ctx: &mut Ctx) -> bool {
        false
    }
    fn char(&mut self, _c: char, _ctx: &mut Ctx) {}
    fn wheel(&mut self, _delta: f32, _at: (f32, f32), _ctx: &mut Ctx) {}
    /// Farenin yan tuşu: `forward` false = geri (X1), true = ileri (X2);
    /// `true` = işlendi.
    fn side_button(&mut self, _forward: bool, _at: (f32, f32), _ctx: &mut Ctx) -> bool {
        false
    }
    /// Sol tuş bir alanın üstünde basıldı; `true` = sürükleme başlasın
    /// (bırakınca `click` yerine `release` çağrılır).
    fn press(&mut self, _a: &Self::A, _at: (f32, f32), _ctx: &mut Ctx) -> bool {
        false
    }
    /// Fare bu alanın üstündeyken yatay boyutlandırma imleci (↔) gösterilsin mi.
    fn sizing(&self, _a: &Self::A) -> bool {
        false
    }
    fn drag(&mut self, _at: (f32, f32), _ctx: &mut Ctx) {}
    fn release(&mut self, _at: (f32, f32), _ctx: &mut Ctx) {}
    /// Dışarıdan (Gezgin, masaüstü) sürüklenen dosyalar pencerenin üstünde
    /// geziyor; yalnız `accept_drops` çağıran görünümlere gelir. `keys`:
    /// `MK_CONTROL` (8) / `MK_SHIFT` (4). Dönüş: bırakılırsa ne olur
    /// (`DROP_NONE`, `DROP_COPY`, `DROP_MOVE`); imleç buna göre değişir.
    fn drop_over(&mut self, _paths: &[std::path::PathBuf], _at: (f32, f32), _keys: u32, _ctx: &mut Ctx) -> u32 {
        DROP_NONE
    }
    /// Sürükleme pencereden çıktı ya da vazgeçildi.
    fn drop_leave(&mut self, _ctx: &mut Ctx) {}
    /// Pencereye dışarıdan dosya bırakıldı (`keys` `drop_over`daki gibi).
    fn dropped(&mut self, _paths: Vec<std::path::PathBuf>, _at: (f32, f32), _keys: u32, _ctx: &mut Ctx) {}
    /// `poke` ile uyandırıldı ya da zamanlayıcı.
    fn tick(&mut self, _ctx: &mut Ctx) {}
    /// Çizimden sonra hâlâ canlandırma sürüyor mu (sürekli yeniden çizim).
    fn animating(&self) -> bool {
        false
    }
    /// Pencere oluşturuldu (gösterilmeden hemen önce).
    fn opened(&mut self, _hwnd: HWND) {}
    /// Kullanıcı pencereyi kapatmak istiyor (başlık çubuğu, Alt+F4);
    /// `false` = kapatma (ör. kaydedilmemiş değişiklik sorusunda vazgeçildi).
    fn closing(&mut self) -> bool {
        true
    }
}

#[derive(Default)]
pub struct Opts {
    pub title: String,
    pub w: f32,
    pub h: f32,
    /// Ekran konumu (fiziksel piksel, sol üst); None = ortada.
    pub at: Option<(i32, i32)>,
    pub resizable: bool,
    /// Görev çubuğunda görünmeyen küçük araç penceresi; odak kaybolunca kapanır.
    pub popup: bool,
    /// Hiç etkinleşmeyen, her zaman üstte duran kaplama (odak öndeki
    /// uygulamada kalır); `popup` ile birlikte kullanılır, odak kaybında kapanmaz.
    pub noactivate: bool,
    /// > 0 ise bu aralıkla `View::tick` çağrılır (ms).
    pub timer_ms: u32,
    /// Pencere sınıfı; boşsa `CarlUI.Tool`. Dock, `CarlUI.` ile başlayan
    /// sınıfları gizler; uygulama gibi görünmesi gerekenler kendi sınıfını verir.
    pub class: &'static str,
    /// Yerin ve boyutun hatırlanacağı ad; boşsa `class`. İkisi de boşsa, konum
    /// (`at`) verilmişse ya da açılır araçsa hatırlanmaz.
    pub place: &'static str,
}

struct Host<V: View> {
    view: V,
    rt: Option<ID2D1HwndRenderTarget>,
    factory: ID2D1Factory,
    fonts: Fonts,
    scale: f32,
    mouse: (f32, f32),
    hits: Vec<(R, V::A)>,
    accent: u32,
    popup: bool,
    noactivate: bool,
    /// Kenarlıksız pencerenin menülerle ortak gövdesi.
    shell: Option<crate::frost::Shell>,
    dragging: bool,
    /// Sol tuşa bu pencerede basıldı; başka pencerede basılıp burada
    /// bırakılan tuş (ör. yerine bu pencere açılan düğme) tıklama sayılmaz.
    pressed: bool,
}

thread_local! {
    static HOST: RefCell<Option<Box<dyn Any>>> = const { RefCell::new(None) };
}

fn with<V: View, T>(f: impl FnOnce(&mut Host<V>) -> T) -> Option<T> {
    HOST.with(|h| {
        let mut b = h.try_borrow_mut().ok()?;
        let host = b.as_mut()?.downcast_mut::<Host<V>>()?;
        Some(f(host))
    })
}

impl<V: View> Host<V> {
    fn paint(&mut self, hwnd: HWND) -> Result<()> {
        let mut rc = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rc)? };
        // Küçültülen pencerenin alanı başlık şeridinden kısadır; görünümler eksi
        // yüksekliğe yerleşemez. Geri açılınca `WM_SIZE` yeniden çizdirir.
        if unsafe { IsIconic(hwnd).as_bool() } || rc.right <= rc.left || rc.bottom <= rc.top {
            return Ok(());
        }
        let (pw, ph) = ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32);
        if self.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: D2D_SIZE_U { width: pw, height: ph }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
            let rt = unsafe { self.factory.CreateHwndRenderTarget(&props, &hp)? };
            unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
            if let Some(b) = &mut self.shell {
                b.lost();
            }
            self.rt = Some(rt);
        }
        let rt = self.rt.clone().unwrap();
        unsafe {
            let size = rt.GetPixelSize();
            if size.width != pw || size.height != ph {
                rt.Resize(&D2D_SIZE_U { width: pw, height: ph })?;
            }
        }
        let s = self.scale;
        let mut hits = std::mem::take(&mut self.hits);
        hits.clear();
        tween::frame();
        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: 0.0 });
            rt.Clear(Some(&crate::tone::backdrop()));
        }
        {
            let base: ID2D1RenderTarget = rt.cast()?;
            let body = match &mut self.shell {
                Some(b) => b.paint(&base, pw as f32 / s, ph as f32 / s, s).is_ok(),
                None => false,
            };
            let mut p = Painter { rt: &base, fonts: &self.fonts, mouse: self.mouse, hits: &mut hits, accent: self.accent };
            let (w, h) = (pw as f32 / s, ph as f32 / s);
            if !body {
                p.fill(R::new(0.0, 0.0, w, h), 0x101014, 0.30);
            }
            // Windows 10 camında başlık şeridi istemci alanındadır (bkz. `caption`):
            // ad ve simge oraya çizilir, içerik şeridin altından başlar.
            let top = crate::caption::inset(hwnd);
            crate::caption::draw(&base, hwnd);
            unsafe { base.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: top as f32 }) };
            self.view.paint(&mut p, w, h - top as f32 / s);
            crate::frame::finish(&base, hwnd);
        }
        self.hits = hits;
        let r = unsafe { rt.EndDraw(None, None) };
        if r.is_err() {
            self.rt = None;
        }
        if tween::busy() || self.view.animating() {
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        Ok(())
    }

    fn hit_at(&self, pt: (f32, f32)) -> Option<V::A> {
        self.hits.iter().rev().find(|(r, _)| r.contains(pt)).map(|(_, a)| a.clone())
    }

    fn pt(&self, hwnd: HWND, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xFFFF) as i16 as f32;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 - crate::caption::inset(hwnd) as f32;
        (x / self.scale, y / self.scale)
    }
}

fn after(hwnd: HWND, ctx: Ctx) {
    unsafe {
        if ctx.close {
            let _ = DestroyWindow(hwnd);
        } else {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

unsafe extern "system" fn wnd_proc<V: View>(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut ctx = Ctx { hwnd, close: false };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            with::<V, _>(|h| h.paint(hwnd));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = ScreenToClient(hwnd, &mut p);
            let size = with::<V, _>(|h| {
                let pt = (p.x as f32 / h.scale, p.y as f32 / h.scale);
                h.hit_at(pt).is_some_and(|a| h.view.sizing(&a))
            })
            .unwrap_or(false);
            if size {
                if let Ok(c) = LoadCursorW(None, IDC_SIZEWE) {
                    SetCursor(c);
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        // Açılır pencere: kalın çerçeve yalnızca akrilik zemin ve gölge için
        // vardır; istemci alanı tüm pencereyi kaplar, kenardan boyutlanmaz.
        WM_NCCALCSIZE if wp.0 != 0 && with::<V, _>(|h| h.popup).unwrap_or(false) => LRESULT(0),
        WM_NCHITTEST if with::<V, _>(|h| h.popup).unwrap_or(false) => LRESULT(HTCLIENT as isize),
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            with::<V, _>(|h| h.scale = (wp.0 & 0xFFFF) as f32 / 96.0);
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let drag = with::<V, _>(|h| {
                h.pressed = true;
                let pt = h.pt(hwnd, lp);
                let a = h.hit_at(pt)?;
                h.dragging = h.view.press(&a, pt, &mut ctx);
                Some(h.dragging)
            })
            .flatten()
            .unwrap_or(false);
            if drag {
                SetCapture(hwnd);
            }
            after(hwnd, ctx);
            LRESULT(0)
        }
        WM_LBUTTONUP if with::<V, _>(|h| h.dragging).unwrap_or(false) => {
            with::<V, _>(|h| {
                h.dragging = false;
                h.pressed = false;
                let pt = h.pt(hwnd, lp);
                h.view.release(pt, &mut ctx);
            });
            let _ = ReleaseCapture();
            after(hwnd, ctx);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with::<V, _>(|h| {
                if h.dragging {
                    h.dragging = false;
                    let pt = h.mouse;
                    h.view.release(pt, &mut ctx);
                }
            });
            after(hwnd, ctx);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with::<V, _>(|h| {
                h.mouse = h.pt(hwnd, lp);
                if h.dragging {
                    let pt = h.mouse;
                    h.view.drag(pt, &mut ctx);
                }
            });
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with::<V, _>(|h| h.mouse = (-1.0, -1.0));
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            with::<V, _>(|h| {
                let pressed = msg == WM_LBUTTONUP && std::mem::take(&mut h.pressed);
                let pt = h.pt(hwnd, lp);
                if let Some(a) = h.hit_at(pt) {
                    if msg == WM_LBUTTONUP {
                        if !pressed {
                            return;
                        }
                        h.view.click(a, &mut ctx);
                    } else {
                        h.view.right_click(a, &mut ctx);
                    }
                }
            });
            after(hwnd, ctx);
            LRESULT(0)
        }
        WM_XBUTTONUP => {
            let forward = (wp.0 >> 16) & 0xFFFF == 2;
            let done = with::<V, _>(|h| {
                let at = h.pt(hwnd, lp);
                h.view.side_button(forward, at, &mut ctx)
            })
            .unwrap_or(false);
            if done {
                after(hwnd, ctx);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEWHEEL => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with::<V, _>(|h| {
                let mut p = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(hwnd, &mut p);
                let at = (p.x as f32 / h.scale, (p.y - crate::caption::inset(hwnd)) as f32 / h.scale);
                h.view.wheel(d, at, &mut ctx)
            });
            after(hwnd, ctx);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let done = with::<V, _>(|h| h.view.key(wp.0 as u16, &mut ctx)).unwrap_or(false);
            if !done && wp.0 as u16 == VK_ESCAPE.0 {
                ctx.close = true;
            }
            if done || ctx.close {
                after(hwnd, ctx);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wp.0 as u32).filter(|c| !c.is_control()) {
                with::<V, _>(|h| h.view.char(c, &mut ctx));
            }
            after(hwnd, ctx);
            LRESULT(0)
        }
        WM_DROPFILES => {
            use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, DragQueryPoint, HDROP};
            let drop = HDROP(wp.0 as _);
            let n = DragQueryFileW(drop, u32::MAX, None);
            let mut paths = Vec::with_capacity(n as usize);
            for i in 0..n {
                let len = DragQueryFileW(drop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                paths.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..got])));
            }
            let mut p = POINT::default();
            let _ = DragQueryPoint(drop, &mut p);
            DragFinish(drop);
            let keys = if ctrl() { MK_CONTROL_BIT } else { 0 } | if shift() { MK_SHIFT_BIT } else { 0 };
            with::<V, _>(|h| {
                let at = (p.x as f32 / h.scale, (p.y - crate::caption::inset(hwnd)) as f32 / h.scale);
                h.mouse = at;
                h.view.dropped(paths, at, keys, &mut ctx)
            });
            after(hwnd, ctx);
            LRESULT(0)
        }
        WM_APP_TICK | WM_TIMER => {
            with::<V, _>(|h| h.view.tick(&mut ctx));
            after(hwnd, ctx);
            LRESULT(0)
        }
        // Kaplama: tıklama pencereyi etkinleştirmez, öndeki oyun odağı tutar.
        WM_MOUSEACTIVATE if with::<V, _>(|h| h.noactivate).unwrap_or(false) => LRESULT(MA_NOACTIVATE as isize),
        // Akrilik zemin etkin pencerelerde çizilir: çerçeveyi hep etkin göster
        // (yalnızca görünüş; pencere gerçekten etkinleşmez).
        WM_NCACTIVATE if with::<V, _>(|h| h.noactivate).unwrap_or(false) => DefWindowProcW(hwnd, msg, WPARAM(1), lp),
        WM_ACTIVATE => {
            // Küçük açılır araç: başka yere tıklanınca kapanır.
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && with::<V, _>(|h| h.popup && !h.noactivate).unwrap_or(false) && lp.0 == 0 {
                let _ = DestroyWindow(hwnd);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            if with::<V, _>(|h| h.view.closing()).unwrap_or(true) {
                DefWindowProcW(hwnd, msg, wp, lp)
            } else {
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub const DROP_NONE: u32 = 0;
pub const DROP_COPY: u32 = 1;
pub const DROP_MOVE: u32 = 2;
const MK_SHIFT_BIT: u32 = 4;
const MK_CONTROL_BIT: u32 = 8;

/// Dışarıdan sürükle-bırak (OLE): sürüklenirken `drop_over` her kıpırtıda
/// çağrılır, görünüm hedefi vurgular ve imleci (kopyala/taşı/yasak) seçer.
/// Kendi `SHDoDragDrop`umuz sürerken görünüm meşguldür; o zaman kendi
/// penceremize bırakma kabul edilmez (içeride sürükleme zaten ayrıca işlenir).
#[windows_core::implement(windows::Win32::System::Ole::IDropTarget)]
struct DropTarget {
    hwnd: HWND,
    paths: RefCell<Vec<std::path::PathBuf>>,
    /// Kaynak yalnızca kopya istiyor: taşımaya izin vermiyor, "kopyala"yı
    /// tercih ediyor ya da dosyalar geçici klasörde (arşivden çıkarılmış).
    copy_only: std::cell::Cell<bool>,
    over: fn(HWND, &[std::path::PathBuf], POINTL, u32) -> Option<u32>,
    leave: fn(HWND),
    drop: fn(HWND, Vec<std::path::PathBuf>, POINTL, u32),
}

fn files_of(data: Option<&windows::Win32::System::Com::IDataObject>) -> Vec<std::path::PathBuf> {
    use windows::Win32::System::{Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL}, Ole::ReleaseStgMedium};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    let Some(data) = data else { return Vec::new() };
    let fmt = FORMATETC { cfFormat: 15 /* CF_HDROP */, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    unsafe {
        let Ok(mut med) = data.GetData(&fmt) else { return Vec::new() };
        let drop = HDROP(med.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            out.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..got])));
        }
        ReleaseStgMedium(&mut med);
        out
    }
}

/// Kaynağın tercih ettiği bırakma etkisi ("Preferred DropEffect"); yoksa `None`.
fn preferred_effect(data: Option<&windows::Win32::System::Com::IDataObject>) -> Option<u32> {
    use windows::Win32::System::{
        Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
        DataExchange::RegisterClipboardFormatW,
        Memory::{GlobalLock, GlobalUnlock},
        Ole::ReleaseStgMedium,
    };
    let data = data?;
    unsafe {
        let cf = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
        if cf == 0 {
            return None;
        }
        let fmt = FORMATETC { cfFormat: cf as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut med = data.GetData(&fmt).ok()?;
        let p = GlobalLock(med.u.hGlobal) as *const u32;
        let v = if p.is_null() { None } else { Some(p.read_unaligned()) };
        let _ = GlobalUnlock(med.u.hGlobal);
        ReleaseStgMedium(&mut med);
        v
    }
}

/// Bırakılan dosyalar geçici klasörde mi? Arşiv programları (7-Zip, WinRAR,
/// Dosyalar'ın kendisi) sürüklenen öğeleri oraya çıkarır; taşımak onları
/// arşiv programının elinden alır.
fn in_temp(paths: &[std::path::PathBuf]) -> bool {
    let tmp = std::env::temp_dir();
    let tmp = tmp.to_string_lossy().to_lowercase();
    let tmp = tmp.trim_end_matches(['\\', '/']);
    !paths.is_empty() && paths.iter().all(|p| p.to_string_lossy().to_lowercase().starts_with(tmp))
}

impl DropTarget_Impl {
    /// Kopya zorunluysa (Shift ile açıkça taşıma istenmediyse) Ctrl basılıymış
    /// gibi davranılır: görünüm kopyalamayı seçer.
    fn keys_for(&self, keys: u32) -> u32 {
        if self.copy_only.get() && keys & MK_SHIFT_BIT == 0 {
            keys | MK_CONTROL_BIT
        } else {
            keys
        }
    }
}

impl windows::Win32::System::Ole::IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Option<&windows::Win32::System::Com::IDataObject>, keys: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut windows::Win32::System::Ole::DROPEFFECT) -> Result<()> {
        let paths = files_of(data);
        let allowed = if effect.is_null() { DROP_COPY | DROP_MOVE } else { unsafe { (*effect).0 } };
        let prefers_copy = preferred_effect(data).is_some_and(|p| p & DROP_MOVE == 0 && p & DROP_COPY != 0);
        self.copy_only.set(allowed & DROP_MOVE == 0 || prefers_copy || in_temp(&paths));
        *self.paths.borrow_mut() = paths;
        self.DragOver(keys, pt, effect)
    }
    fn DragOver(&self, keys: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut windows::Win32::System::Ole::DROPEFFECT) -> Result<()> {
        let paths = self.paths.borrow();
        let e = if paths.is_empty() { None } else { (self.over)(self.hwnd, &paths, *pt, self.keys_for(keys.0)) };
        unsafe { *effect = windows::Win32::System::Ole::DROPEFFECT(e.unwrap_or(DROP_NONE)) };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.paths.borrow_mut().clear();
        (self.leave)(self.hwnd);
        Ok(())
    }
    fn Drop(&self, data: Option<&windows::Win32::System::Com::IDataObject>, keys: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut windows::Win32::System::Ole::DROPEFFECT) -> Result<()> {
        let mut paths = std::mem::take(&mut *self.paths.borrow_mut());
        if paths.is_empty() {
            paths = files_of(data);
        }
        let keys = windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS(self.keys_for(keys.0));
        let e = if paths.is_empty() { None } else { (self.over)(self.hwnd, &paths, *pt, keys.0) };
        let e = e.unwrap_or(DROP_NONE);
        unsafe { *effect = windows::Win32::System::Ole::DROPEFFECT(e) };
        if e == DROP_NONE {
            (self.leave)(self.hwnd);
        } else {
            // Taşımayı kaynak (Gezgin) değil biz yaparız: ona "kopyalandı" deriz ki
            // kendi tarafında silmeye kalkmasın.
            unsafe { *effect = windows::Win32::System::Ole::DROPEFFECT(DROP_COPY) };
            (self.drop)(self.hwnd, paths, *pt, keys.0);
        }
        Ok(())
    }
}

/// Ekran noktasını görünüm koordinatına çevirir.
fn view_pt<V: View>(h: &Host<V>, hwnd: HWND, pt: POINTL) -> (f32, f32) {
    let mut p = POINT { x: pt.x, y: pt.y };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    (p.x as f32 / h.scale, (p.y - crate::caption::inset(hwnd)) as f32 / h.scale)
}

fn drop_over<V: View>(hwnd: HWND, paths: &[std::path::PathBuf], pt: POINTL, keys: u32) -> Option<u32> {
    let mut ctx = Ctx { hwnd, close: false };
    let e = with::<V, _>(|h| {
        let at = view_pt(h, hwnd, pt);
        h.mouse = at;
        h.view.drop_over(paths, at, keys, &mut ctx)
    });
    after(hwnd, ctx);
    e
}

fn drop_leave<V: View>(hwnd: HWND) {
    let mut ctx = Ctx { hwnd, close: false };
    with::<V, _>(|h| h.view.drop_leave(&mut ctx));
    after(hwnd, ctx);
}

fn drop_done<V: View>(hwnd: HWND, paths: Vec<std::path::PathBuf>, pt: POINTL, keys: u32) {
    let mut ctx = Ctx { hwnd, close: false };
    with::<V, _>(|h| {
        let at = view_pt(h, hwnd, pt);
        h.view.dropped(paths, at, keys, &mut ctx)
    });
    after(hwnd, ctx);
}

/// Pencere dışarıdan dosya bırakmayı kabul etsin: sürüklenirken `drop_over`,
/// bırakınca `dropped` çağrılır. OLE açılmış olmalı (`OleInitialize`).
/// Yönetici olarak çalışırken OLE sürükleme gelmez; `WM_DROPFILES` yedek
/// olarak da açılır.
pub fn accept_drops<V: View>(hwnd: HWND) {
    unsafe {
        windows::Win32::UI::Shell::DragAcceptFiles(hwnd, true);
        let t: windows::Win32::System::Ole::IDropTarget = DropTarget { hwnd, paths: RefCell::new(Vec::new()), copy_only: std::cell::Cell::new(false), over: drop_over::<V>, leave: drop_leave::<V>, drop: drop_done::<V> }.into();
        if let Err(e) = windows::Win32::System::Ole::RegisterDragDrop(hwnd, &t) {
            carlui_core::warn!("sürükle-bırak hedefi kaydedilemedi: {e}");
        }
    }
}

/// Pencereyi öne getirir. Araçlar çoğu zaman arka plandaki ana süreçten
/// (kısayol, "Carl ile seç") açılır; Windows'un ön plan kilidi o zaman
/// `SetForegroundWindow`'u yok sayar ve pencere arkada kalır. Kilit, öndeki
/// pencerenin girdi kuyruğuna bağlanarak, olmazsa tek bir Alt dokunuşuyla aşılır.
pub fn force_foreground(hwnd: HWND) {
    unsafe {
        let ours = || GetForegroundWindow() == hwnd;
        if SetForegroundWindow(hwnd).as_bool() && ours() {
            return;
        }
        let fg = GetForegroundWindow();
        let me = windows::Win32::System::Threading::GetCurrentThreadId();
        let other = if fg.is_invalid() { 0 } else { GetWindowThreadProcessId(fg, None) };
        let attached = other != 0 && other != me && windows::Win32::System::Threading::AttachThreadInput(me, other, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if !ours() {
            // Son girdiyi bu süreç almış sayılır; kilit kalkar.
            let alt = |up: bool| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_MENU, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
            };
            SendInput(&[alt(false), alt(true)], std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(hwnd);
        }
        if attached {
            let _ = windows::Win32::System::Threading::AttachThreadInput(me, other, false);
        }
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

/// Pencereyi açar ve kapanana kadar mesaj döngüsünü çalıştırır; görünümü geri verir.
pub fn run<V: View>(view: V, o: Opts) -> Result<V> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_name = HSTRING::from(if o.class.is_empty() { "CarlUI.Tool" } else { o.class });
        let class = PCWSTR(class_name.as_ptr());
        let icon = LoadIconW(inst, PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc::<V>),
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icon,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // Pencere hangi monitörde açılacaksa onun DPI'ı.
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let anchor = o.at.map(|(x, y)| POINT { x, y }).unwrap_or(pt);
        let mon = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let scale = dx.max(96) as f32 / 96.0;
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let wa = mi.rcWork;
        let (ww, wh) = ((o.w * scale) as i32, (o.h * scale) as i32);
        let (x, y) = match o.at {
            Some((x, y)) => (x.clamp(wa.left, (wa.right - ww).max(wa.left)), y.clamp(wa.top, (wa.bottom - wh).max(wa.top))),
            None => (wa.left + (wa.right - wa.left - ww) / 2, wa.top + (wa.bottom - wa.top - wh) / 2),
        };
        let (style, ex) = if o.noactivate {
            (WS_POPUP | WS_THICKFRAME, WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE)
        } else if o.popup {
            (WS_POPUP | WS_THICKFRAME, WS_EX_TOOLWINDOW | WS_EX_TOPMOST)
        } else if o.resizable {
            (WS_OVERLAPPEDWINDOW, WINDOW_EX_STYLE(0))
        } else {
            (WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, WINDOW_EX_STYLE(0))
        };
        let host = Host::<V> {
            view,
            rt: None,
            factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
            fonts: Fonts::new()?,
            scale,
            mouse: (-1.0, -1.0),
            hits: Vec::new(),
            accent: glassmenu::accent(),
            popup: o.popup || o.noactivate,
            noactivate: o.noactivate,
            shell: None,
            dragging: false,
            pressed: false,
        };
        HOST.with(|h| *h.borrow_mut() = Some(Box::new(host)));
        let hwnd = CreateWindowExW(ex, class, &HSTRING::from(o.title.as_str()), style, x, y, ww, wh, None, None, inst, None)?;
        if o.popup || o.noactivate {
            // Çerçeve payı istemci alanına katılır (bkz. WM_NCCALCSIZE).
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            let shell = crate::frost::Shell::attach(hwnd, (x, y), (ww, wh), scale);
            with::<V, _>(|h| h.shell = Some(shell));
        } else {
            let on = i32::from(!crate::tone::light());
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
            crate::tone::caption(hwnd);
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
            crate::tone::glass_frame(hwnd);
        }
        let key = if o.place.is_empty() { o.class } else { o.place };
        let show = if key.is_empty() || o.at.is_some() || o.popup || o.noactivate { SW_SHOW } else { crate::place::restore(hwnd, key, o.resizable) };
        if o.timer_ms > 0 {
            SetTimer(hwnd, 1, o.timer_ms, None);
        }
        with::<V, _>(|h| h.view.opened(hwnd));
        tween::enable();
        if o.noactivate {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SendMessageW(hwnd, WM_NCACTIVATE, WPARAM(1), LPARAM(0));
        } else {
            let _ = ShowWindow(hwnd, show);
            force_foreground(hwnd);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let host = HOST.with(|h| h.borrow_mut().take()).and_then(|b| b.downcast::<Host<V>>().ok()).ok_or(Error::from(E_FAIL))?;
        Ok(host.view)
    }
}
