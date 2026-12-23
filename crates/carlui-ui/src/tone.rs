//! Bu modül "aynı çizim kodu açık temada beyaz cam gibi görünsün" sorununu
//! çözüyor. Çizim kodu koyu cama göre yazılmıştır (beyazın alfası hiyerarşi
//! kurar); süreç açık temaya geçince (`set_light`) renkler rolüne göre çevrilir:
//! koyu perde beyaz cama, beyaz yazı mürekkebe, soluk beyaz dolgu serin bir
//! tül tonuna döner. Yazının alfası ve doygun renkler WCAG AA'yı tutturacak
//! kadar koyulaşır. Koyu temada hiçbir değer değişmez. Belge içeriği gibi
//! renkleri gerçek olan çizimler `literal` içinde yapılır.

use carlui_core::theme::deepen;
use std::sync::atomic::{AtomicBool, Ordering};

static LIGHT: AtomicBool = AtomicBool::new(false);
/// Açıkken renkler çevrilmez (ör. Ofis'in beyaz sayfası).
static LITERAL: AtomicBool = AtomicBool::new(false);

/// Bu süreçteki çizimleri açık temaya çevirir.
pub fn set_light(on: bool) {
    LIGHT.store(on, Ordering::Relaxed);
}

pub fn light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

/// Bu an çizilen renkler çevrilecek mi?
fn mapping() -> bool {
    light() && !LITERAL.load(Ordering::Relaxed)
}

/// `f` içindeki çizimlerin renkleri olduğu gibi kalır (belge içeriği, önizleme).
pub fn literal<T>(f: impl FnOnce() -> T) -> T {
    let was = LITERAL.swap(true, Ordering::Relaxed);
    let out = f();
    LITERAL.store(was, Ordering::Relaxed);
    out
}

/// Koyu kâğıt: açıkken (yalnızca `literal` içinde) belge renklerinin açıklığı
/// ters çevrilir; beyaz sayfa koyu griye, siyah yazı açık griye döner, renk tonu kalır.
static NIGHT: AtomicBool = AtomicBool::new(false);

/// `on` ise `f` içindeki belge çizimleri koyu kâğıda çevrilir.
pub fn night<T>(on: bool, f: impl FnOnce() -> T) -> T {
    let was = NIGHT.swap(on, Ordering::Relaxed);
    let out = literal(f);
    NIGHT.store(was, Ordering::Relaxed);
    out
}

pub fn is_night() -> bool {
    NIGHT.load(Ordering::Relaxed) && LITERAL.load(Ordering::Relaxed)
}

/// Rengin parlaklığını ters çevirir; renk tonu ve doygunluk kalır. Algılanan
/// parlaklık (luma) çevrilir ki saf mavi yazı açık maviye, sarı zemin koyu
/// sarıya dönsün. Uçlar gözü yormasın diye yumuşatılır: beyaz → #1F1F1F, siyah → #E6E6E6.
pub fn night_color(c: u32) -> u32 {
    let (r, g, b) = split(c);
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let q8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    if d < 1e-6 {
        let l = 0.12 + (1.0 - l) * 0.78;
        return join(q8(l), q8(l), q8(l));
    }
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    let luma = |(r, g, b): (f32, f32, f32)| 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let want = 0.12 + (1.0 - luma((r, g, b))) * 0.78;
    // Renk yoğunluğu (chroma) korunur: açık pastel bir zemin koyulunca
    // bağıran bir renge değil, yine sakin bir tona döner.
    let at = |l: f32| hsl(h, (d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6)).min(1.0), l);
    // Luma, HSL açıklığıyla birlikte artar; istenen lumayı veren açıklığı ara.
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..18 {
        let mid = (lo + hi) / 2.0;
        if luma(at(mid)) < want {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (r, g, b) = at((lo + hi) / 2.0);
    join(q8(r), q8(g), q8(b))
}

fn hsl(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

/// `yes` ise `literal`: vurgu zemini üstündeki yazı beyaz kalır.
pub fn literal_if<T>(yes: bool, f: impl FnOnce() -> T) -> T {
    if yes { literal(f) } else { f() }
}

/// `follow` ile en son uygulanan vurgu rengi (`SET` biti: yazıldı mı).
/// Ayarı başka iş parçacığında izleyen pencereler çizerken buradan okur.
static FOLLOWED_ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const SET: u32 = 1 << 24;

/// Son `follow` çağrısının vurgu rengi (koyu zemin tonu); hiç çağrılmadıysa `None`.
pub fn followed_accent() -> Option<u32> {
    let v = FOLLOWED_ACCENT.load(Ordering::Relaxed);
    (v & SET != 0).then_some(v & 0xFF_FFFF)
}

/// Ayardaki tema kipini bu sürece uygular.
/// Hız ayarı ve "hareketi azalt" da buradan sürecin geneline geçer
/// (bkz. `carlui_core::theme::motion_ms`).
pub fn follow(t: &carlui_core::config::ThemeConfig) {
    set_light(t.is_light());
    FOLLOWED_ACCENT.store(crate::glassmenu::theme_accent(t) | SET, Ordering::Relaxed);
    carlui_core::theme::set_motion(t.motion_scale());
    carlui_core::theme::set_gloss(t.gloss);
}

/// Ayardaki tema kipini uygular ve pencerenin başlık/arka plan temasını
/// (Mica/akrilik) buna göre değiştirir; tema değiştiyse `true`.
pub fn follow_window(t: &carlui_core::config::ThemeConfig, hwnd: windows::Win32::Foundation::HWND) -> bool {
    let was = light();
    follow(t);
    let on = i32::from(!light());
    unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
    }
    caption(hwnd);
    if WIN10_GLASS.load(Ordering::Relaxed) && was != light() {
        win10_tint(hwnd);
        // Kendi çizdiğimiz başlık yazısı yeni temanın rengine geçsin.
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::RedrawWindow(hwnd, None, None, windows::Win32::Graphics::Gdi::RDW_FRAME | windows::Win32::Graphics::Gdi::RDW_INVALIDATE);
        }
    }
    was != light()
}

/// Açık temada başlık çubuğu pencereyle aynı beyaza oturur (yoksa DWM griye boyar).
pub fn caption(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR};
    // COLORREF; 0xFFFFFFFF sistem rengine döner.
    let c: u32 = if light() { 0x00FCFAFA } else { 0xFFFFFFFF };
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &c as *const _ as _, 4);
    }
}

/// Windows 10'da pencere bulanıklığı açıldı mı? (`glass_frame` yazar.)
static WIN10_GLASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Windows 10 camının perdesi (0xAARRGGBB; gri olduğu için kanal sırası önemsiz).
fn win10_veil() -> u32 {
    if light() { 0xDE_F5F5F5 } else { 0xCC_171717 }
}

/// Aynı perde, zeminini kendisi çizen pencereler için; `glass` değilse opak.
pub(crate) fn win10_base(glass: bool) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
    let c = win10_veil();
    crate::glassmenu::exact(c & 0xFF_FFFF, if glass { (c >> 24) as f32 / 255.0 } else { 1.0 })
}

/// Sağ tık menüsünün zemini: Windows 10 menüsünün rengi (temasından ölçüldü).
pub(crate) fn menu_base() -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
    crate::glassmenu::exact(if light() { 0xEEEEEE } else { 0x2B2B2B }, 1.0)
}

/// Sağ tık menüsünde seçili satır: Windows 10'un kendi grisi; Windows 11'de cam üstünde gri ton.
pub(crate) fn menu_select() -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
    if carlui_core::os::is_win11() {
        return crate::glassmenu::exact(if light() { 0 } else { 0xFFFFFF }, if light() { 0.07 } else { 0.10 });
    }
    crate::glassmenu::exact(if light() { 0xFFFFFF } else { 0x414141 }, 1.0)
}

/// Windows 10'da bulanıklık kullanılabilir mi (kapatma değişkeni dahil)?
pub(crate) fn win10_blur() -> bool {
    carlui_core::os::build() >= 17134 && std::env::var_os("CARLUI_NO_WIN10_BLUR").is_none()
}

/// Windows 10 bulanıklığını temanın perdesiyle açar. Perde DWM'e verilir ki
/// başlık çubuğu da gövdeyle aynı tonda, tek parça görünsün.
fn win10_tint(hwnd: windows::Win32::Foundation::HWND) -> bool {
    let tint = win10_veil();
    let flags = 2 | if crate::frame::supported() { crate::frame::BOUNDED } else { 0 };
    let ok = unsafe { crate::glass::set_accent_tint(hwnd, 3, flags, tint) };
    crate::frame::fit(hwnd);
    ok
}

const RIM_ID: usize = 0xCA71;

/// Windows 10 cam penceresinin sol, sağ ve alt kenarlığı (~8 px) yalnız
/// bulanıklıkla boyanır, içerikse içeride kalır: cam çerçeve gibi görünür.
/// Bu kenarlıklar istemci alanına katılır, içerik kenara kadar uzanır; tutma
/// payı `WM_NCHITTEST`'te kenarın içinden verilir. Ekranı kaplayınca kenarlık
/// ekran dışında kaldığı için dokunulmaz.
unsafe extern "system" fn rim_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wp: windows::Win32::Foundation::WPARAM,
    lp: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::{LRESULT, RECT};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::*;
    // Başlık şeridi istemci alanındaysa küçült/büyüt/kapat düğmelerinin
    // üstüne gelme, basma ve isabet testini DWM yürütür.
    let band = crate::caption::inset(hwnd);
    let rounded = crate::frame::enabled(hwnd);
    if rounded {
        if let Some(r) = crate::frame::mouse(hwnd, msg, wp) {
            return r;
        }
    } else if band > 0 {
        let mut res = LRESULT(0);
        if windows::Win32::Graphics::Dwm::DwmDefWindowProc(hwnd, msg, wp, lp, &mut res).as_bool() {
            return res;
        }
    }
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    let titled = style & WS_CAPTION.0 == WS_CAPTION.0;
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => {
            let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
            let w = p.rgrc[0];
            let r = DefSubclassProc(hwnd, msg, wp, lp);
            let c = &mut p.rgrc[0];
            let zoomed = IsZoomed(hwnd).as_bool();
            if titled {
                // İstemci alanı başlık şeridini de kaplar (bkz. `caption`).
                // Ekranı kaplayınca kenarlık ekran dışında kalır: şerit onun altından başlar.
                let top = if zoomed { w.top + (c.left - w.left).max(0) } else { w.top };
                crate::caption::set_inset(hwnd, c.top - top);
                c.top = top;
            }
            if !zoomed {
                *c = RECT { left: w.left, top: c.top, right: w.right, bottom: w.bottom };
            }
            r
        }
        WM_NCHITTEST => {
            let r = DefSubclassProc(hwnd, msg, wp, lp);
            if r.0 != HTCLIENT as isize {
                return r;
            }
            let mut f = RECT::default();
            if GetWindowRect(hwnd, &mut f).is_err() {
                return r;
            }
            let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
            let b = (8 * windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96) / 96) as i32;
            let zoomed = IsZoomed(hwnd).as_bool();
            let sizable = style & WS_THICKFRAME.0 != 0 && !zoomed;
            if band > 0 {
                let mut o = windows::Win32::Foundation::POINT::default();
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut o);
                if y < o.y + band {
                    // Düğmenin üst kenarında boyutlandırma payı dar tutulur.
                    if rounded && (!sizable || y >= f.top + b / 2) {
                        if let Some(hit) = crate::frame::button_at(hwnd, x - o.x, y - o.y) {
                            return LRESULT(hit as isize);
                        }
                    }
                    let hit = if sizable && y < f.top + b {
                        if x < f.left + b * 2 {
                            HTTOPLEFT
                        } else if x >= f.right - b * 2 {
                            HTTOPRIGHT
                        } else {
                            HTTOP
                        }
                    } else {
                        HTCAPTION
                    };
                    return LRESULT(hit as isize);
                }
            }
            // Başlıksız (kenarlıksız) pencerelerde kalın çerçeve yalnızca gölge
            // içindir: kenardan boyutlandırma verilmez.
            if zoomed || !titled {
                return r;
            }
            let (l, rt, bt) = (x < f.left + b, x >= f.right - b, y >= f.bottom - b);
            let hit = match (l, rt, bt) {
                (true, _, true) => HTBOTTOMLEFT,
                (_, true, true) => HTBOTTOMRIGHT,
                (true, _, _) => HTLEFT,
                (_, true, _) => HTRIGHT,
                (_, _, true) => HTBOTTOM,
                _ => return r,
            };
            LRESULT(hit as isize)
        }
        // Başlık yazısı öndelik ve ad değişince yeniden çizilir.
        WM_NCACTIVATE | WM_SETTEXT if band > 0 => {
            let r = DefSubclassProc(hwnd, msg, wp, lp);
            let mut c = RECT::default();
            let _ = GetClientRect(hwnd, &mut c);
            c.bottom = band;
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, Some(&c), false);
            r
        }
        // Bulanıklık yeni boyuta içerikten önce oturur.
        WM_WINDOWPOSCHANGED if rounded => {
            crate::frame::fit(hwnd);
            DefSubclassProc(hwnd, msg, wp, lp)
        }
        WM_NCDESTROY => {
            crate::frame::clear(hwnd);
            crate::caption::clear(hwnd);
            let _ = RemoveWindowSubclass(hwnd, Some(rim_proc), RIM_ID);
            DefSubclassProc(hwnd, msg, wp, lp)
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

/// Pencereye sistem cam arka planını verir.
///
/// Windows 11'de DWM akriliği kullanılır. Windows 10'da (1803+) akrilik yok;
/// belgelenmemiş `ACCENT_ENABLE_BLURBEHIND` (3) açılır ve DWM ona
/// yarı saydam perdeyi kendisi sürer. Akrilik türü (4) değil düz bulanıklık
/// seçilir: akrilik türünde pencere sürüklenirken takılarak ilerler.
pub fn glass_frame(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE};
    use windows::Win32::UI::Controls::MARGINS;
    let all = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    if !carlui_core::os::is_win11() {
        if !win10_blur() {
            return;
        }
        if win10_tint(hwnd) {
            use windows::Win32::UI::Controls::{SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWCAPTION, WTNCA_NODRAWICON};
            // Windows 10 başlık yazısını camın üstüne siyah kutuyla çizer;
            // yazı ve simge gizlenir (düğmeler kalır, başlık görev çubuğunda durur).
            let nc = WTNCA_NODRAWCAPTION | WTNCA_NODRAWICON;
            let opts = WTA_OPTIONS { dwFlags: nc, dwMask: nc };
            // Köşe yumuşatılacaksa sistem çerçevesi istemci alanına sokulmaz:
            // köşenin dışında dikdörtgen kenarlık ve gölge bırakırdı.
            let round = crate::frame::supported();
            unsafe {
                if round {
                    crate::frame::enable(hwnd);
                } else {
                    let _ = DwmExtendFrameIntoClientArea(hwnd, &all);
                }
                let _ = SetWindowThemeAttribute(hwnd, WTA_NONCLIENT, &opts as *const _ as _, std::mem::size_of::<WTA_OPTIONS>() as u32);
            }
            WIN10_GLASS.store(true, std::sync::atomic::Ordering::Relaxed);
            unsafe {
                let _ = windows::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(rim_proc), RIM_ID, 0);
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(hwnd, None, 0, 0, 0, 0, windows::Win32::UI::WindowsAndMessaging::SWP_FRAMECHANGED | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE);
            }
        }
        return;
    }
    let backdrop = DWMSBT_TRANSIENTWINDOW;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const _ as _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &all);
    }
}

/// Akrilik pencerenin her karedeki zemini (`Clear` düz renk ister, alfayı kendi çarpar). Pencere
/// odağı kaybedince DWM akriliği düz griye çevirir; açık temada bu beyaz perde
/// camı süt beyazında tutar. Koyu temada zemin saydamdır.
pub fn backdrop() -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
    // Windows 10'da akrilik yok: bulanıklık açıldıysa perdeyi DWM sürer, zemin
    // saydam kalır; açılamadıysa opak bir zemin çizilir.
    let (v, a) = if carlui_core::os::is_win11() {
        if light() { (1.0, 0.88) } else { (0.0, 0.0) }
    } else if WIN10_GLASS.load(std::sync::atomic::Ordering::Relaxed) {
        (0.0, 0.0)
    } else if light() {
        (0.95, 1.0)
    } else {
        (0.125, 1.0)
    };
    windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: v, g: v, b: v, a }
}

/// Cam yüzeyli modüller (ada, dock, tepsi) renklerini kurulurken alır; tema
/// kipi değişince süreç kapanır, gözetmen onu yeni temayla hemen açar.
/// Hareket ayarı yeniden başlatmadan güncellenir. Cam parlaklığı da kurulurken
/// alındığı için değişince süreç yeniden açılır.
pub fn restart_on_change(t: &carlui_core::config::ThemeConfig) {
    carlui_core::theme::set_motion(t.motion_scale());
    if t.is_light() != light() || t.gloss != carlui_core::theme::gloss() {
        carlui_core::info!("tema değişti; yeniden açılıyor");
        std::process::exit(carlui_core::RELOAD_EXIT);
    }
}

/// Yazı ve simge mürekkebi: saf siyah yerine hafif serin bir lacivert.
const INK: (f32, f32, f32) = (0x14 as f32, 0x18 as f32, 0x26 as f32);
/// Soluk dolgu ve kenarların tonu: gri değil, camın serin gölgesi.
const TINT: u32 = 0x2A365C;
/// Bu kadar koyu griler "perde" sayılır ve beyaz cama döner.
const DARK: u8 = 0x40;
/// Bu kadar açık griler "beyazın alfası" rolündedir.
const PALE: u8 = 0xC0;
/// Doygunluğu bundan azsa renk gri sayılır.
const CHROMA: u8 = 48;
/// Beyaz camın en koyu hâli (koyu duvar kâğıdı üstünde); kontrast buna göre.
const GLASS: u32 = 0xE6E6E6;
/// Beyaz perdenin üst alfası: arkası hep biraz görünsün, cam kalsın.
const VEIL_MAX: f32 = 0.78;

fn split(c: u32) -> (u8, u8, u8) {
    ((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn join(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) << 16 | (g as u32) << 8 | b as u32
}

fn chroma(r: u8, g: u8, b: u8) -> u8 {
    r.max(g).max(b) - r.min(g).min(b)
}

/// Griyi mürekkep-beyaz ekseninde ters çevirir: koyu tonlar tam beyaza oturur.
fn invert(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    if chroma(r, g, b) > CHROMA {
        return (r, g, b);
    }
    let v = (r as f32 + g as f32 + b as f32) / 3.0;
    let t = ((255.0 - v) / (255.0 - DARK as f32)).clamp(0.0, 1.0);
    let f = |ink: f32| (ink + (255.0 - ink) * t).round() as u8;
    (f(INK.0), f(INK.1), f(INK.2))
}

/// Dolgu rengi ve alfası: perde beyaz cama, soluk beyaz tül tonuna döner.
fn surface(c: u32, a: f32) -> (u32, f32) {
    let (r, g, b) = split(c);
    if chroma(r, g, b) > CHROMA {
        // Dolu düğme beyaz yazı taşır: yarı saydamlık beyaz camda kontrastı AA altına iter.
        return (c, if a >= 0.6 { 1.0 } else { a });
    }
    let hi = r.max(g).max(b);
    if hi <= DARK {
        return (0xFFFFFF, a.max((a * 2.4).min(VEIL_MAX)));
    }
    if hi >= PALE && a < 0.3 {
        // En hafif basamak (0.045-0.05) kart zeminidir: griye değil, beyaza çıkar.
        return if a <= 0.055 { (0xFFFFFF, a * 17.0) } else { (TINT, a * 1.3) };
    }
    let (r, g, b) = invert(r, g, b);
    (join(r, g, b), a)
}

/// Pencere zemininin perdesi. Açık temada beyaz değil serin açık gridir:
/// beyaz kartlar ancak böyle zeminden ayrılır.
pub fn base() -> (u32, f32) {
    if light() { (0xEAEEF5, 0.82) } else { (0x101014, 0.30) }
}

/// Kenar çubuğunun zemin üstüne binen tonu: içerikten bir basamak koyu.
pub fn side() -> (u32, f32) {
    if light() { (TINT, 0.045) } else { (0x000000, 0.12) }
}

/// Yazı rengi ve alfası: soluk basamaklar AA'ya çıkar, doygun renk koyulaşır.
fn writing(c: u32, a: f32) -> (u32, f32) {
    let (r, g, b) = split(c);
    let a = a.clamp(0.0, 1.0).sqrt();
    if chroma(r, g, b) > CHROMA {
        // Alfa kontrastı biraz düşürür; hedef bu payı içerir.
        return (deepen(c, GLASS, 5.5), a);
    }
    let (r, g, b) = invert(r, g, b);
    (join(r, g, b), a)
}

/// Rengi geçerli temaya çevirir (koyu temada değişmez).
pub fn rgb8(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    if !mapping() {
        return (r, g, b);
    }
    invert(r, g, b)
}

/// `0xRRGGBB` biçimi için `rgb8`.
pub fn hex(c: u32) -> u32 {
    let (r, g, b) = split(c);
    let (r, g, b) = rgb8(r, g, b);
    join(r, g, b)
}

/// Dolgu ve kenarlar için renk + alfa (koyu temada değişmez).
pub fn fill(c: u32, a: f32) -> (u32, f32) {
    if is_night() { return (night_color(c), a); }
    if mapping() { surface(c, a) } else { (c, a) }
}

/// Yazı ve simgeler için renk + alfa (koyu temada değişmez).
pub fn ink(c: u32, a: f32) -> (u32, f32) {
    if is_night() { return (night_color(c), a); }
    if mapping() { writing(c, a) } else { (c, a) }
}

/// Yalnızca alfası verilen yazılar (beyaz cam yazıları) için `ink`.
pub fn ink_alpha(a: f32) -> f32 {
    ink(0xFFFFFF, a).1
}

/// Beyaz zeminde seçilmesi gereken ince renkli işaretler (grafik, çubuk): 3:1.
pub fn mark(c: u32) -> u32 {
    if mapping() { deepen(c, GLASS, 3.0) } else { c }
}

/// Vurgu rengi: açık temada üstündeki beyaz yazı okunacak kadar koyu ve doygun.
pub fn accent(c: u32) -> u32 {
    if !light() {
        return c;
    }
    carlui_core::theme::light_accent(c)
}

/// 0-1 aralığındaki kanallar için `rgb8`.
pub fn unit(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    if !mapping() {
        return (r, g, b);
    }
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = invert(q(r), q(g), q(b));
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use carlui_core::theme::contrast;

    /// `c` rengini `a` alfasıyla `on` üstüne bindirir.
    fn over(c: u32, a: f32, on: u32) -> u32 {
        let (x, y) = (split(c), split(on));
        let m = |p: u8, q: u8| (p as f32 * a + q as f32 * (1.0 - a)).round() as u8;
        join(m(x.0, y.0), m(x.1, y.1), m(x.2, y.2))
    }

    #[test]
    fn inverts_only_grays() {
        assert_eq!(invert(255, 255, 255), (0x14, 0x18, 0x26));
        assert_eq!(invert(0, 0, 0), (255, 255, 255));
        assert_eq!(invert(14, 16, 28), (255, 255, 255));
        assert_eq!(invert(0x4F, 0x8B, 0xFF), (0x4F, 0x8B, 0xFF));
        assert_eq!(invert(0xFF, 0x6B, 0x6B), (0xFF, 0x6B, 0x6B));
    }

    #[test]
    fn dark_veils_become_white_glass() {
        assert_eq!(surface(0x101014, 0.30).0, 0xFFFFFF);
        assert!((surface(0x101014, 0.30).1 - 0.72).abs() < 1e-4);
        assert_eq!(surface(0x202024, 0.96), (0xFFFFFF, 0.96));
        assert_eq!(surface(0x000000, 0.0), (0xFFFFFF, 0.0));
    }

    #[test]
    fn pale_fills_never_turn_gray() {
        assert_eq!(surface(0xFFFFFF, 0.045).0, 0xFFFFFF);
        assert_eq!(surface(0xFFFFFF, 0.10).0, TINT);
    }

    #[test]
    fn light_window_has_three_steps() {
        LIGHT.store(true, Ordering::Relaxed);
        let ((bc, ba), (sc, sa)) = (base(), side());
        LIGHT.store(false, Ordering::Relaxed);
        let ground = over(bc, ba, 0xF5F5F5);
        let bar = over(sc, sa, ground);
        let (cc, ca) = surface(0xFFFFFF, 0.045);
        let card = over(cc, ca, ground);
        let sum = |c: u32| { let (r, g, b) = split(c); r as u32 + g as u32 + b as u32 };
        assert!(sum(bar) < sum(ground) && sum(ground) + 30 < sum(card));
        // En soluk yazı basamağı en koyu zeminde de okunur.
        let (c, a) = writing(0xFFFFFF, 0.45);
        assert!(contrast(over(c, a, bar), bar) >= 4.5);
    }

    #[test]
    fn text_steps_pass_aa_on_glass() {
        for a in [0.95, 0.9, 0.7, 0.55, 0.45] {
            let (c, a) = writing(0xFFFFFF, a);
            assert!(contrast(over(c, a, GLASS), GLASS) >= 4.5, "alfa {a}");
        }
        for c in [0xFF6B6B, 0xFFB454, 0xFFD43B, 0x6CCB5F, 0x60CDFF, 0xC084FC] {
            let (c, a) = writing(c, 0.95);
            assert!(contrast(over(c, a, GLASS), GLASS) >= 4.5, "renk {c:06X}");
        }
    }

    #[test]
    fn accent_carries_white_text() {
        LIGHT.store(true, Ordering::Relaxed);
        for c in [0x60CDFF, 0xE8A0FF, 0x9CA3AF, 0xFFD43B] {
            let out = accent(c);
            let (r, g, b) = split(out);
            assert!(contrast(out, 0xFFFFFF) >= 4.5, "vurgu {c:06X}");
            assert!(chroma(r, g, b) > CHROMA);
        }
        LIGHT.store(false, Ordering::Relaxed);
    }
}
