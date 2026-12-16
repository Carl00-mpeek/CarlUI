//! Bu modül "OneUI + Liquid Glass" yüzeyini tek yerde tanımlar: sistem
//! bulanıklığı, koyu füme tint, üstten sönen parlaklık ve ince kenar yansıması.
//! Yüzeyin boyutu tek bir `Size` özelliğinden okunur; clip ve kenar ona
//! expression ile bağlı olduğu için yüzey spring ile büyürken her şey birlikte akar.

use carlui_core::theme::{Rgba, Theme};
use windows::{
    core::*,
    Foundation::Numerics::{Vector2, Vector3},
    UI::{Color, Composition::*},
};

/// Koyu cama göre yazılmış renk: açık temada rolüne göre çevrilir.
pub fn color(c: Rgba) -> Color {
    let hex = (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
    let (v, a) = crate::tone::fill(hex, c.3 as f32 / 255.0);
    Color { A: (a * 255.0).round().min(255.0) as u8, R: (v >> 16) as u8, G: (v >> 8) as u8, B: v as u8 }
}

/// Gerçek renk: `Theme` değerleri (zaten temaya göre), gölge ve kapak rengi.
pub fn exact(c: Rgba) -> Color {
    Color { A: c.3, R: c.0, G: c.1, B: c.2 }
}

pub fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Windows 10'da pencere için host backdrop açıldı mı? (`enable_backdrop` yazar.)
static WIN10_BACKDROP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Cam yüzey barındıran pencere oluşturulunca çağrılır: host backdrop
/// fırçasının masaüstünü örnekleyebilmesini sağlar.
///
/// Windows 11'de belgelenmiş `DWMWA_USE_HOSTBACKDROPBRUSH` kullanılır.
/// Windows 10'da (1803+) bu öznitelik yok; aynı işi belgelenmemiş
/// `SetWindowCompositionAttribute` + `ACCENT_ENABLE_HOSTBACKDROP` görür.
/// Bulanıklık pencerenin tamamına değil yalnızca fırçanın çizildiği (clip'li,
/// yuvarlak köşeli) cam katmanına uygulandığı için dikdörtgen bulanıklık çıkmaz.
pub fn enable_backdrop(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
    if carlui_core::os::is_win11() {
        let on = BOOL(1);
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as *const _, 4);
        }
        return;
    }
    if carlui_core::os::build() < 17134 || std::env::var_os("CARLUI_NO_WIN10_BLUR").is_some() {
        return;
    }
    if unsafe { set_accent(hwnd, 5) } {
        WIN10_BACKDROP.store(true, std::sync::atomic::Ordering::Relaxed);
    } else {
        carlui_core::info!("Windows 10 host backdrop açılamadı; opak cama dönülüyor");
    }
}

/// Bu süreçte sistem bulanıklığı kullanılabilir mi?
pub fn backdrop_available() -> bool {
    carlui_core::os::is_win11() || WIN10_BACKDROP.load(std::sync::atomic::Ordering::Relaxed)
}

/// Windows 10 cam yenileme aralıkları (ms). Arkada pencere kıpırdamazken
/// ~20 kare/sn (video vb. için yeterli); bir pencere taşınır, açılır ya da
/// kapanırken ekran hızında (~60 kare/sn), Windows 11'deki gibi akıcı.
const WIN10_IDLE_MS: u32 = 50;
const WIN10_FAST_MS: u32 = 15;
/// Son pencere olayından sonra hızlı yenilemenin süreceği süre.
const WIN10_FAST_FOR: std::time::Duration = std::time::Duration::from_millis(400);

thread_local! {
    /// Bu thread'deki camların bulanıklık katmanları; cam düşünce (`Drop`)
    /// listeden çıkar. Bileşim nesneleri zayıf başvuru desteklemez.
    static HOSTS: std::cell::RefCell<Vec<SpriteVisual>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Zamanlayıcı kimliği (0: kurulmadı) ve şu anki aralığı.
    static TIMER: std::cell::Cell<(usize, u32)> = const { std::cell::Cell::new((0, 0)) };
    static ODD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Hızlı yenileme bu ana dek sürer.
    static FAST_UNTIL: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Zamanlayıcıyı `ms` aralığıyla kurar ya da (kuruluysa) aralığını değiştirir.
fn set_rate(ms: u32) {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::SetTimer};
    let (id, cur) = TIMER.get();
    if id != 0 && cur == ms {
        return;
    }
    // Pencere yokken aynı kimlik verilirse var olan zamanlayıcı değişir.
    let new = unsafe { SetTimer(HWND::default(), id, ms, Some(on_refresh)) };
    if new == 0 {
        carlui_core::warn!("Windows 10 cam yenileme zamanlayıcısı kurulamadı");
    } else {
        TIMER.set((new, ms));
    }
}

/// Bulanıklık katmanlarını 0,05 px aşağı yukarı kaydırır (bkz. `win10_refresh`).
fn hop() {
    let odd = !ODD.get();
    ODD.set(odd);
    let y = if odd { 0.05 } else { 0.0 };
    HOSTS.with(|h| {
        for v in h.borrow().iter() {
            let _ = v.SetOffset(v3(0.0, y));
        }
    });
}

/// Thread zamanlayıcısı (SetTimer, pencere yok): thread'in ileti döngüsünde
/// çalışır. Hızlı dönem bitince yavaş aralığa döner.
unsafe extern "system" fn on_refresh(_: windows::Win32::Foundation::HWND, _: u32, _: usize, _: u32) {
    hop();
    if FAST_UNTIL.get().is_some_and(|t| std::time::Instant::now() >= t) {
        FAST_UNTIL.set(None);
        set_rate(WIN10_IDLE_MS);
    }
}

/// Başka süreçteki bir pencere taşındı, açıldı, kapandı ya da öne geldi:
/// cam bir süre ekran hızında yenilenir.
unsafe extern "system" fn on_window_event(
    _: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    _: u32,
    _: windows::Win32::Foundation::HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    // Yalnızca pencerenin kendisi (imleç, kaydırma çubuğu vb. değil).
    if object != windows::Win32::UI::WindowsAndMessaging::OBJID_WINDOW.0 || child != 0 {
        return;
    }
    FAST_UNTIL.set(Some(std::time::Instant::now() + WIN10_FAST_FOR));
    if TIMER.get().1 != WIN10_FAST_MS {
        hop();
        set_rate(WIN10_FAST_MS);
    }
}

/// Windows 10'da DWM host backdrop'u yalnızca fırçalı katmanın kendisi
/// değişince yeniden örnekler: arkadaki pencere değişse de cam eski
/// görüntüyü tutar (üstteki katmanların değişmesi, katmanın boyutunun
/// değişmesi ve bileşim animasyonları buna sayılmaz; konumunun değişmesi
/// sayılır). Katman zamanlayıcıyla gözle görülmeyecek kadar (0,05 px) aşağı
/// yukarı kaydırılır; bulanıklık Windows 11'deki gibi arkadakini izler.
/// Katman 1 px uzun olduğu için alt kenarda boşluk açılmaz. (Negatif konum
/// yenilemeyi tetiklemiyor.)
fn win10_refresh(host: &SpriteVisual) -> Result<()> {
    use windows::Win32::UI::{Accessibility::SetWinEventHook, WindowsAndMessaging::*};
    host.SetSize(v2(0.0, 1.0))?;
    HOSTS.with(|h| h.borrow_mut().push(host.clone()));
    if TIMER.get().0 != 0 {
        return Ok(());
    }
    set_rate(WIN10_IDLE_MS);
    // Göster/gizle/sıra/konum olayları (EVENT_OBJECT_SHOW..LOCATIONCHANGE);
    // olaylar bu thread'in ileti döngüsünden gelir. Kanca thread boyunca durur.
    let hook = unsafe { SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_window_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
    if hook.is_invalid() {
        carlui_core::warn!("Windows 10 cam için pencere olayları dinlenemiyor; yenileme yavaş aralıkta kalır");
    }
    Ok(())
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

/// user32!SetWindowCompositionAttribute(WCA_ACCENT_POLICY). Belgelenmemiş
/// olduğu için dinamik bulunur; yoksa ya da başarısızsa `false`.
pub(crate) unsafe fn set_accent(hwnd: windows::Win32::Foundation::HWND, state: u32) -> bool {
    set_accent_tint(hwnd, state, 0, 0)
}

/// `set_accent` + renk: `flags` 2 iken `color` (0xAABBGGRR) bulanıklığın üstüne
/// DWM tarafından, başlık çubuğu dahil tüm pencereye sürülür.
pub(crate) unsafe fn set_accent_tint(hwnd: windows::Win32::Foundation::HWND, state: u32, flags: u32, color: u32) -> bool {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    type Swca = unsafe extern "system" fn(windows::Win32::Foundation::HWND, *mut CompositionData) -> i32;
    let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return false };
    let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return false };
    let f: Swca = std::mem::transmute(f);
    let mut accent = AccentPolicy { state, flags, color, animation: 0 };
    let mut data = CompositionData { attribute: 19, data: &mut accent as *mut _ as *mut _, size: std::mem::size_of::<AccentPolicy>() };
    f(hwnd, &mut data) != 0
}

pub struct Glass {
    /// Yüzeyin kendisi; Size/Offset/AnchorPoint buradan ayarlanır.
    pub root: ContainerVisual,
    /// İçerik (ikonlar vb.) buraya eklenir; cam katmanlarının üstündedir.
    pub content: ContainerVisual,
    tint_brush: CompositionColorBrush,
    /// Ruh hali katmanı (ör. çalan şarkının kapak rengi); normalde saydam.
    mood_brush: CompositionLinearGradientBrush,
    clip: CompositionRoundedRectangleGeometry,
    rim: CompositionRoundedRectangleGeometry,
    /// Üstten sönen parlaklık katmanı (bkz. `set_gloss`).
    gloss: SpriteVisual,
    /// Windows 10'da canlı tutulan bulanıklık katmanı (bkz. `win10_refresh`).
    live: Option<SpriteVisual>,
}

impl Drop for Glass {
    fn drop(&mut self) {
        if let Some(live) = self.live.take() {
            HOSTS.with(|h| h.borrow_mut().retain(|v| v != &live));
        }
    }
}

fn gradient(comp: &Compositor, top: Rgba, bottom: Rgba, end: f32) -> Result<CompositionLinearGradientBrush> {
    let b = comp.CreateLinearGradientBrush()?;
    b.SetStartPoint(v2(0.0, 0.0))?;
    b.SetEndPoint(v2(0.0, 1.0))?;
    let stops = b.ColorStops()?;
    stops.Append(&comp.CreateColorGradientStopWithOffsetAndColor(0.0, exact(top))?)?;
    stops.Append(&comp.CreateColorGradientStopWithOffsetAndColor(end, exact(bottom))?)?;
    Ok(b)
}

impl Glass {
    pub fn new(comp: &Compositor, theme: &Theme, radius: f32) -> Result<Self> {
        let root = comp.CreateContainerVisual()?;

        let clip_geom = comp.CreateRoundedRectangleGeometry()?;
        clip_geom.SetCornerRadius(v2(radius, radius))?;
        let follow = comp.CreateExpressionAnimationWithExpression(h!("r.Size"))?;
        follow.SetReferenceParameter(h!("r"), &root)?;
        clip_geom.StartAnimation(h!("Size"), &follow)?;
        root.SetClip(&comp.CreateGeometricClipWithGeometry(&clip_geom)?)?;

        let kids = root.Children()?;
        let layer = |brush: &CompositionBrush| -> Result<SpriteVisual> {
            let v = comp.CreateSpriteVisual()?;
            v.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            v.SetBrush(brush)?;
            kids.InsertAtTop(&v)?;
            Ok(v)
        };

        // 1) Sistem arka plan bulanıklığı
        // Windows 10'da fırça ancak pencere `enable_backdrop` ile hazırlanınca
        // masaüstünü örnekler; hazırlanamadıysa opak taban rengi konur ki yüzey
        // okunur kalsın.
        let host = if backdrop_available() { comp.CreateHostBackdropBrush().ok() } else { None };
        let mut live = None;
        if let Some(host) = &host {
            let v = comp.CreateSpriteVisual()?;
            v.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            v.SetBrush(&host.cast::<CompositionBrush>()?)?;
            kids.InsertAtTop(&v)?;
            if !carlui_core::os::is_win11() {
                win10_refresh(&v)?;
                live = Some(v);
            }
        } else {
            let base = if crate::tone::light() { Rgba(0xF3, 0xF3, 0xF3, 0xF5) } else { Rgba(0x20, 0x20, 0x20, 0xF5) };
            layer(&comp.CreateColorBrushWithColor(exact(base))?.cast()?)?;
        }
        // 2) Füme (açık temada süt beyazı) tint
        let tint_brush = comp.CreateColorBrushWithColor(exact(theme.glass_tint))?;
        layer(&tint_brush.cast()?)?;
        // 2b) Ruh hali: soldan sağa sönen renk (başta saydam)
        let mood_brush = comp.CreateLinearGradientBrush()?;
        mood_brush.SetStartPoint(v2(0.0, 0.0))?;
        mood_brush.SetEndPoint(v2(1.0, 1.0))?;
        let ms = mood_brush.ColorStops()?;
        ms.Append(&comp.CreateColorGradientStopWithOffsetAndColor(0.0, exact(Rgba(0, 0, 0, 0)))?)?;
        ms.Append(&comp.CreateColorGradientStopWithOffsetAndColor(1.0, exact(Rgba(0, 0, 0, 0)))?)?;
        layer(&mood_brush.cast()?)?;
        // 3) Üstten sönen hafif parlaklık: ayardan (varsayılan kapalı, düz cam).
        let clear = Rgba(theme.gloss.0, theme.gloss.1, theme.gloss.2, 0);
        let gloss = layer(&gradient(comp, theme.gloss, clear, 0.55)?.cast()?)?;
        gloss.SetIsVisible(carlui_core::theme::gloss())?;

        // 4) İnce kenar yansıması
        let rim_geom = comp.CreateRoundedRectangleGeometry()?;
        rim_geom.SetCornerRadius(v2((radius - 0.5).max(0.0), (radius - 0.5).max(0.0)))?;
        rim_geom.SetOffset(v2(0.5, 0.5))?;
        let rim_follow = comp.CreateExpressionAnimationWithExpression(h!("r.Size - Vector2(1, 1)"))?;
        rim_follow.SetReferenceParameter(h!("r"), &root)?;
        rim_geom.StartAnimation(h!("Size"), &rim_follow)?;
        let rim_shape = comp.CreateSpriteShapeWithGeometry(&rim_geom)?;
        rim_shape.SetStrokeBrush(&gradient(comp, theme.rim_top, theme.rim_bottom, 1.0)?)?;
        rim_shape.SetStrokeThickness(1.0)?;
        let rim = comp.CreateShapeVisual()?;
        rim.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        rim.Shapes()?.Append(&rim_shape)?;
        kids.InsertAtTop(&rim)?;

        let content = comp.CreateContainerVisual()?;
        content.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        kids.InsertAtTop(&content)?;

        Ok(Self { root, content, tint_brush, mood_brush, clip: clip_geom, rim: rim_geom, gloss, live })
    }

    /// Ruh hali rengini yumuşakça değiştirir; `None` saydama döner.
    /// Renk sol üstte daha yoğun, sağ altta daha hafif durur.
    pub fn set_mood(&self, comp: &Compositor, c: Option<Rgba>, ms: i64) -> Result<()> {
        let (a, b) = match c {
            Some(Rgba(r, g, bl, al)) => (Rgba(r, g, bl, al), Rgba(r, g, bl, (al as f32 * 0.45) as u8)),
            None => (Rgba(0, 0, 0, 0), Rgba(0, 0, 0, 0)),
        };
        let stops = self.mood_brush.ColorStops()?;
        for (i, to) in [(0, a), (1, b)] {
            let stop = stops.GetAt(i)?;
            let anim = comp.CreateColorKeyFrameAnimation()?;
            anim.InsertKeyFrame(1.0, exact(to))?;
            anim.SetDuration(crate::motion::ts(ms))?;
            stop.StartAnimation(h!("Color"), &anim)?;
        }
        Ok(())
    }

    /// Köşe yarıçapını canlandırır (ör. daire balondan panele dönüşüm).
    pub fn animate_radius(&self, comp: &Compositor, to: f32, ms: i64, delay_ms: i64) -> Result<()> {
        for (geom, r) in [(&self.clip, to), (&self.rim, (to - 0.5).max(0.0))] {
            let a = comp.CreateVector2KeyFrameAnimation()?;
            a.InsertKeyFrame(1.0, v2(r, r))?;
            a.SetDuration(crate::motion::ts(ms))?;
            if delay_ms > 0 {
                a.SetDelayTime(crate::motion::ts(delay_ms))?;
            }
            geom.StartAnimation(h!("CornerRadius"), &a)?;
        }
        Ok(())
    }

    pub fn set_radius(&self, r: f32) -> Result<()> {
        self.clip.SetCornerRadius(v2(r, r))?;
        self.rim.SetCornerRadius(v2((r - 0.5).max(0.0), (r - 0.5).max(0.0)))
    }

    /// Tema değişince (ör. cam yoğunluğu) yeniden oluşturmadan güncelle.
    pub fn apply_theme(&self, theme: &Theme) -> Result<()> {
        self.tint_brush.SetColor(exact(theme.glass_tint))
    }

    /// Üstten sönen parlaklığı açar/kapatır.
    pub fn set_gloss(&self, on: bool) -> Result<()> {
        self.gloss.SetIsVisible(on)
    }
}
