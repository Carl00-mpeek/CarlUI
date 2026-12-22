//! Bu modül "Windows 10'da başlıklı pencerelerin köşesi sivri kalıyor"
//! sorununu çözüyor. Sistemin çerçevesi ve gölgesi hep dikdörtgendir; bu yüzden
//! çerçeve hiç çizdirilmez, canlı bulanıklık köşe yayının içinde kalan bir
//! dikdörtgene daraltılır (`DwmpUpdateAccentBlurRect`, yalnızca `BOUNDED`
//! bayrağıyla işler), dışta kalan ince halkayı ve yumuşak köşeyi pencere çizer.
//!
//! Çerçeve gidince küçült/büyüt/kapat düğmeleri de gider; onları menülerin
//! diliyle burası çizer. İsabet testi sistem kodlarını döndürdüğü için
//! komutlar, kenara yaslama ve klavye kısayolları eskisi gibi çalışır.
//! Windows 11'de ve bulanıklığın kapalı olduğu pencerelerde hiçbiri devrede değildir.

use crate::glassmenu::{exact, rgb};
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Gdi::*,
        },
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::{Controls::WM_MOUSELEAVE, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

/// Bulanıklığı verilen dikdörtgende tutan bayrak.
pub(crate) const BOUNDED: u32 = 0x200;

/// Köşe yarıçapı (96 DPI). Menülerin 6'lık gövdesini pencere bölgesi bir piksel
/// kırptığı için ekranda 5 görünürler; pencere bu görünen ölçüye eşitlenir.
const ROUND: f32 = carlui_core::corner::SURFACE;

const ROUNDED: PCWSTR = w!("CarlUI.Rounded");
const BUTTON: PCWSTR = w!("CarlUI.CaptionButton");
/// Düğme durumunda basılı bit; alt sekiz bit isabet kodudur.
const DOWN: usize = 0x100;
/// Sistemin başlık düğmesi genişliği (96 DPI).
const BUTTON_W: i32 = 46;

type BlurRect = unsafe extern "system" fn(HWND, *const RECT) -> HRESULT;

fn blur_rect() -> Option<BlurRect> {
    static F: std::sync::OnceLock<Option<BlurRect>> = std::sync::OnceLock::new();
    *F.get_or_init(|| unsafe {
        let m = LoadLibraryW(w!("dwmapi.dll")).ok()?;
        // Belgelenmemiş; yalnızca sıra numarasıyla dışa verilir.
        GetProcAddress(m, PCSTR(159 as _)).map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, BlurRect>(f))
    })
}

/// Sistem bulanıklığı daraltabiliyor mu? Değilse eski köşeli yol kullanılır.
/// İşlev 2004'ten (19041) önceki sürümlerde denenmedi.
pub(crate) fn supported() -> bool {
    carlui_core::os::build() >= 19041 && blur_rect().is_some()
}

pub(crate) fn enable(hwnd: HWND) {
    unsafe {
        let _ = SetPropW(hwnd, ROUNDED, HANDLE(1 as _));
    }
    fit(hwnd);
}

pub(crate) fn clear(hwnd: HWND) {
    unsafe {
        let _ = RemovePropW(hwnd, ROUNDED);
        let _ = RemovePropW(hwnd, BUTTON);
    }
}

pub(crate) fn enabled(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, ROUNDED).is_invalid() }
}

fn dpi(hwnd: HWND) -> i32 {
    unsafe { GetDpiForWindow(hwnd).max(96) as i32 }
}

/// Ekranı kaplayan ya da tam ekran pencerenin köşesi düz kalır.
fn square(hwnd: HWND) -> bool {
    unsafe {
        if IsZoomed(hwnd).as_bool() {
            return true;
        }
        let mut w = RECT::default();
        let mut m = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetWindowRect(hwnd, &mut w);
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() && w == m.rcMonitor
    }
}

/// `r` yarıçaplı köşede dikdörtgen bulanıklığın yaydan taşmadığı en dar pay.
fn ring(r: f32) -> i32 {
    (r * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil() as i32
}

fn radius(hwnd: HWND) -> f32 {
    ROUND * dpi(hwnd) as f32 / 96.0
}

/// Bulanıklığı pencerenin şimdiki boyutuna oturtur (pencere koordinatı).
pub(crate) fn fit(hwnd: HWND) {
    let Some(f) = blur_rect() else { return };
    unsafe {
        if !enabled(hwnd) || IsIconic(hwnd).as_bool() {
            return;
        }
        let (mut w, mut c, mut o) = (RECT::default(), RECT::default(), POINT::default());
        if GetWindowRect(hwnd, &mut w).is_err() || GetClientRect(hwnd, &mut c).is_err() {
            return;
        }
        let _ = ClientToScreen(hwnd, &mut o);
        let (x, y) = (o.x - w.left, o.y - w.top);
        let d = if square(hwnd) { 0 } else { ring(radius(hwnd)) };
        let _ = f(hwnd, &RECT { left: x + d, top: y + d, right: x + c.right - d, bottom: y + c.bottom - d });
    }
}

/// Sağdan sola düğmeler; pencerede olmayan hiç gösterilmez.
fn buttons(hwnd: HWND) -> Vec<u32> {
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    let mut v = vec![HTCLOSE];
    if style & WS_MAXIMIZEBOX.0 != 0 {
        v.push(HTMAXBUTTON);
    }
    if style & WS_MINIMIZEBOX.0 != 0 {
        v.push(HTMINBUTTON);
    }
    v
}

/// İstemci koordinatındaki nokta hangi başlık düğmesinin üstünde?
pub(crate) fn button_at(hwnd: HWND, x: i32, y: i32) -> Option<u32> {
    let band = crate::caption::inset(hwnd);
    let mut c = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut c) };
    if y < 0 || y >= band || x >= c.right {
        return None;
    }
    buttons(hwnd).get(((c.right - 1 - x) / (BUTTON_W * dpi(hwnd) / 96)) as usize).copied()
}

fn state(hwnd: HWND) -> usize {
    unsafe { GetPropW(hwnd, BUTTON).0 as usize }
}

fn set_state(hwnd: HWND, v: usize) {
    if state(hwnd) == v {
        return;
    }
    unsafe {
        let _ = SetPropW(hwnd, BUTTON, HANDLE(v as _));
        let mut c = RECT::default();
        let _ = GetClientRect(hwnd, &mut c);
        c.bottom = crate::caption::inset(hwnd);
        c.left = c.right - 3 * BUTTON_W * dpi(hwnd) / 96;
        let _ = InvalidateRect(hwnd, Some(&c), false);
    }
}

/// Başlık düğmelerinin fare iletileri; `Some` ise ileti burada bitti.
/// Sisteme bırakılırsa klasik görünümlü düğmeler çizer.
pub(crate) fn mouse(hwnd: HWND, msg: u32, wp: WPARAM) -> Option<LRESULT> {
    let code = wp.0 as u32;
    let on = [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].contains(&code);
    unsafe {
        match msg {
            WM_NCMOUSEMOVE => {
                if !on {
                    set_state(hwnd, 0);
                    return None;
                }
                let held = GetKeyState(if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON }.0 as i32) < 0;
                let keep = held && state(hwnd) == code as usize | DOWN;
                set_state(hwnd, code as usize | if keep { DOWN } else { 0 });
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                Some(LRESULT(0))
            }
            WM_NCMOUSELEAVE | WM_MOUSELEAVE | WM_MOUSEMOVE => {
                set_state(hwnd, 0);
                None
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if on => {
                set_state(hwnd, code as usize | DOWN);
                Some(LRESULT(0))
            }
            WM_NCLBUTTONUP if on => {
                let hit = state(hwnd) == code as usize | DOWN;
                set_state(hwnd, code as usize);
                if hit {
                    let cmd = match code {
                        HTCLOSE => SC_CLOSE,
                        HTMINBUTTON => SC_MINIMIZE,
                        _ if IsZoomed(hwnd).as_bool() => SC_RESTORE,
                        _ => SC_MAXIMIZE,
                    };
                    if code != HTCLOSE {
                        set_state(hwnd, 0);
                    }
                    let _ = PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

/// Karenin sonunda düğmeleri, ince kenarı ve yumuşak köşeyi çizer.
/// `EndDraw`dan hemen önce, bütün içerikten sonra çağrılır.
pub fn finish(rt: &ID2D1RenderTarget, hwnd: HWND) {
    if !enabled(hwnd) {
        return;
    }
    unsafe {
        let mut old = Matrix3x2::default();
        rt.GetTransform(&mut old);
        rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        let _ = draw_buttons(rt, hwnd);
        if !square(hwnd) {
            let _ = edge(rt, hwnd);
        }
        rt.SetTransform(&old);
    }
}

unsafe fn edge(rt: &ID2D1RenderTarget, hwnd: HWND) -> Result<()> {
    let mut c = RECT::default();
    GetClientRect(hwnd, &mut c)?;
    let (w, h, r) = (c.right as f32, c.bottom as f32, radius(hwnd));
    let shape = |d: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: d, top: d, right: w - d, bottom: h - d }, radiusX: r - d, radiusY: r - d };
    // Bulanıklığın ulaşmadığı halka: camın perdesiyle aynı tonda.
    let d = ring(r) as f32;
    let veil = crate::tone::win10_base(false);
    rt.DrawRoundedRectangle(&shape(d / 2.0), &rt.CreateSolidColorBrush(&D2D1_COLOR_F { a: 0.94, ..veil }, None)?, d, None);
    rt.DrawRoundedRectangle(&shape(0.5), &rt.CreateSolidColorBrush(&rgb(0xFFFFFF, 0.12), None)?, 1.0, None);
    // Köşenin dışı: içerik ne çizmiş olursa olsun saydama döner.
    let dc: ID2D1DeviceContext = rt.cast()?;
    let f = rt.GetFactory()?;
    let full: ID2D1Geometry = f.CreateRectangleGeometry(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h })?.cast()?;
    let body: ID2D1Geometry = f.CreateRoundedRectangleGeometry(&shape(0.0))?.cast()?;
    let out = f.CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &[Some(full), Some(body)])?;
    let none = rt.CreateSolidColorBrush(&exact(0, 0.0), None)?;
    dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
    rt.FillGeometry(&out, &none, None);
    dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
    Ok(())
}

unsafe fn draw_buttons(rt: &ID2D1RenderTarget, hwnd: HWND) -> Result<()> {
    let band = crate::caption::inset(hwnd);
    if band <= 0 {
        return Ok(());
    }
    let mut c = RECT::default();
    GetClientRect(hwnd, &mut c)?;
    let k = dpi(hwnd) as f32 / 96.0;
    let bw = (BUTTON_W * dpi(hwnd) / 96) as f32;
    let (st, active) = (state(hwnd), crate::caption::foreground(hwnd));
    for (i, code) in buttons(hwnd).into_iter().enumerate() {
        let left = c.right as f32 - bw * (i + 1) as f32;
        let (hot, down) = (st & 0xFF == code as usize, st == code as usize | DOWN);
        if hot {
            let r = D2D_RECT_F { left: left + 3.0 * k, top: 4.0 * k, right: left + bw - 3.0 * k, bottom: band as f32 - 2.0 * k };
            let fill = match code {
                HTCLOSE => exact(0xE5484D, if down { 0.70 } else { 0.92 }),
                _ => crate::frost::select(crate::tone::followed_accent().map(crate::tone::accent).unwrap_or(0x8AB4F8), if down { 0.6 } else { 1.0 }),
            };
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: carlui_core::corner::CONTROL * k, radiusY: carlui_core::corner::CONTROL * k }, &rt.CreateSolidColorBrush(&fill, None)?);
        }
        let ink = if hot && code == HTCLOSE { exact(0xFFFFFF, 1.0) } else { rgb(0xFFFFFF, if hot { 0.95 } else if active { 0.72 } else { 0.38 }) };
        let ink = rt.CreateSolidColorBrush(&ink, None)?;
        // İşaretler 10 px'lik kutuda, çizgi piksele oturur.
        let (e, t) = ((5.0 * k).round(), k.round().max(1.0));
        let (x, y) = ((left + bw / 2.0).floor() + 0.5, (band as f32 / 2.0 + k).floor() + 0.5);
        let line = |x0: f32, y0: f32, x1: f32, y1: f32| rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &ink, t, None);
        let boxed = |l: f32, t0: f32, r: f32, b: f32| rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top: t0, right: r, bottom: b }, radiusX: 1.5 * k, radiusY: 1.5 * k }, &ink, t, None);
        match code {
            HTCLOSE => {
                line(x - e, y - e, x + e, y + e);
                line(x - e, y + e, x + e, y - e);
            }
            HTMINBUTTON => line(x - e, y, x + e, y),
            _ if IsZoomed(hwnd).as_bool() => {
                let g = (2.0 * k).round();
                boxed(x - e, y - e + g, x + e - g, y + e);
                line(x - e + g + 1.0, y - e, x + e - 1.0, y - e);
                line(x + e, y - e + 1.0, x + e, y + e - g - 1.0);
            }
            _ => boxed(x - e, y - e, x + e, y + e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_corner_stays_inside_the_arc() {
        for k in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let r = ROUND * k;
            let d = r - ring(r) as f32;
            assert!((d * d * 2.0).sqrt() <= r + 0.01, "{k}");
        }
    }
}
