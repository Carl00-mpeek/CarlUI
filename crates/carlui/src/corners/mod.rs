//! Windows 10'da yuvarlak pencere köşeleri ve ekran kenarında boşluk.
//!
//! Kipler (`[corners] mode`):
//! - Kapalı: pencerelere dokunulmaz.
//! - Güvenli: her uygulama penceresine yuvarlak köşeli bir pencere bölgesi
//!   (`SetWindowRgn`) verilir. Win10'un görünmez kenarlıkları (gölge/boyutlama
//!   payı) `DWMWA_EXTENDED_FRAME_BOUNDS` ile çıkarılır; böylece köşe görünen
//!   kenarda yuvarlanır. Boşluk açıkken büyütülmüş pencereler de yuvarlak kalır.
//! - Gelişmiş (deneysel): bkz. `advanced`. Olmazsa güvenli kipe dönülür.
//!
//! Windows 11 köşeleri zaten kendisi yuvarlar ve başka sürecin penceresinde
//! köşe tercihini değiştirmeye izin vermez; orada yalnızca boşluk çalışır.
//!
//! Neden ayrı iş parçacığı: ana süreç DPI farkında değil, bölgeler ve çalışma
//! alanı ise fiziksel pikselde hesaplanmalı. Bu iş parçacığı "monitör başına
//! DPI farkında" çalışır (`zones` ile aynı yaklaşım).
//!
//! Maliyet: yeni pencere, ön plan değişimi ve sürükleme sonu için genel olay
//! kancaları; konum/boyut değişimi yalnızca öndeki uygulamanın süreci için
//! dinlenir (her fare hareketi için olay gelmesin). Bölge yalnızca pencerenin
//! boyutu ya da yarıçap değişince yeniden kurulur. Tam ekranda kancalar sökülür.
//!
//! Geri alma: dokunulan her pencereye `CarlUI.Corner` özelliği konur. Kapanışta,
//! koruyucu süreçte ve `--repair`'de bu özelliği taşıyan pencerelerin bölgesi
//! kaldırılır; çalışma alanı `gaps` modülünün durum dosyasından geri konur.
//!
//! Elle test listesi (Windows 10):
//! - Çoklu monitör: farklı çözünürlük/ölçekte iki ekran; pencereyi ekranlar
//!   arasında taşı, köşe yarıçapı ve boşluk her ekranın ölçeğine uysun.
//! - DPI: %100/%125/%150/%200; DPI farkında olmayan eski bir uygulama
//!   (ör. eski bir kurulum sihirbazı) ile DPI farkında bir uygulama.
//! - Snap: Win+Sol/Sağ, köşeye yakalama, CarlUI bölgeleri; boşluk korunur,
//!   köşeler yeni boyuta göre yeniden kurulur, boyutlandırma sırasında içerik
//!   kesilmez.
//! - Tam ekran oyun (özel ve kenarlıksız) ve F11 tarayıcı: bölge konmaz,
//!   oyun yeniden boyutlanmaz.
//! - Yönetici olarak çalışan uygulama: CarlUI yönetici değilken dokunulamaz,
//!   hata döngüsüne girmeden atlanır.
//! - DWM'nin yeniden başlaması (ekran sürücüsünü sıfırla: Win+Ctrl+Shift+B):
//!   köşeler yeniden kurulur; gelişmiş kip açıksa güvenli kipe dönülür.
//! - Explorer'ın yeniden başlaması ve görev çubuğunun yer değiştirmesi:
//!   boşluk yeni alana göre yeniden uygulanır.
//! - Kapatma, Görev Yöneticisi'nden sonlandırma ve kaldırma: köşeler ve
//!   çalışma alanı eski haline döner.

mod advanced;
mod gaps;

use carlui_core::config::{exe_name, region_rect, scaled, Config, CornerMode, CornersConfig};
use carlui_core::{info, os, warn};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Condvar, Mutex, Once};
use std::time::Duration;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
    },
};

/// Ayarlar değişti: `WANT`'ı yeniden oku.
const WM_SYNC: u32 = WM_APP + 1;
/// Her şeyi geri alıp iş parçacığını bitir.
const WM_STOP: u32 = WM_APP + 2;
/// Tüm pencereleri yeniden tara (ekran/DPI/DWM değişiminden sonra, yatışınca).
const TIMER_RESCAN: usize = 1;
/// Çalışma alanı başkası tarafından değişti: boşluğu yeniden uygula.
const TIMER_GAPS: usize = 2;
const CLASS: PCWSTR = w!("CarlUI.Corners");
/// Güvenli kipte bölge verdiğimiz pencerelerin işareti.
const PROP: PCWSTR = w!("CarlUI.Corner");
/// Gelişmiş kipte DWM kanca DLL'inin okuduğu yarıçap (fiziksel piksel).
const RADIUS_PROP: PCWSTR = w!("CarlUI.Radius");

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    cfg: CornersConfig,
    /// Tam ekran bir uygulama önde: kancalar sökülür, çalışma alanına dokunulmaz.
    paused: bool,
}

impl Settings {
    /// İstenen kip; Windows 11'de köşelere dokunulmaz.
    fn wanted(&self) -> CornerMode {
        if os::is_win11() {
            CornerMode::Off
        } else {
            self.cfg.mode
        }
    }
}

static WANT: Mutex<Option<Settings>> = Mutex::new(None);
static THREAD: AtomicU32 = AtomicU32::new(0);
static START: Once = Once::new();
/// `stop` iş parçacığı her şeyi geri alana kadar bekler.
static STOPPED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Ayara ve tam ekran durumuna göre köşeleri ve boşluğu açar/kapatır. Ucuzdur;
/// her tam ekran kontrolünde çağrılabilir.
pub fn sync(cfg: &Config, fullscreen: bool) {
    let s = Settings { cfg: cfg.corners.clone(), paused: fullscreen };
    {
        let Ok(mut w) = WANT.lock() else { return };
        if w.as_ref() == Some(&s) {
            return;
        }
        let needed = s.cfg.mode != CornerMode::Off || s.cfg.gap > 0;
        *w = Some(s);
        if !needed && !START.is_completed() {
            return;
        }
    }
    START.call_once(|| {
        if let Err(e) = std::thread::Builder::new().name("corners".into()).spawn(run) {
            warn!("köşeler başlatılamadı: {e}");
        }
    });
    post(WM_SYNC);
}

fn post(msg: u32) -> bool {
    let t = THREAD.load(Acquire);
    t != 0 && unsafe { PostThreadMessageW(t, msg, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Kapanışta: köşeleri ve çalışma alanını geri alır (en çok ~1 sn bekler).
pub fn stop() {
    if post(WM_STOP) {
        let (lock, cv) = &STOPPED;
        if let Ok(g) = lock.lock() {
            let _ = cv.wait_timeout_while(g, Duration::from_millis(1000), |done| !*done);
        }
    }
    // İş parçacığı yanıt vermediyse ya da hiç başlamadıysa: elle.
    restore_leftovers();
}

/// Önceki oturumdan (çökme, sonlandırma) kalanları geri alır: işaretli
/// pencerelerin bölgeleri ve daraltılmış çalışma alanı. Herhangi bir iş
/// parçacığından çağrılabilir.
pub fn restore_leftovers() {
    let n = clear_marked();
    if n > 0 {
        warn!("köşeler: önceki oturumdan kalan {n} pencere bölgesi kaldırıldı");
    }
    // Gelişmiş kipten kalan yarıçap özellikleri (DWM'deki DLL hâlâ yüklü
    // olabilir; özellik gidince kırpmayı bırakır).
    clear_marked_radius();
    gaps::restore_saved();
}

/// `CarlUI.Corner` işaretli tüm üst düzey pencerelerin bölgesini kaldırır.
fn clear_marked() -> u32 {
    unsafe extern "system" fn each(h: HWND, n: LPARAM) -> BOOL {
        if !GetPropW(h, PROP).is_invalid() {
            clear(h);
            *(n.0 as *mut u32) += 1;
        }
        TRUE
    }
    let mut n = 0u32;
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut n as *mut u32 as isize));
    }
    n
}

/// Bir pencereye uygulanmış bölge (yeniden kurulumu atlamak için).
#[derive(Clone, Copy, PartialEq)]
struct Applied {
    /// Pencerenin fiziksel boyutu ve istenen bölge dikdörtgeni / yarıçapı
    /// (kurulamadıysa da: yönetici penceresi aynı boyutta tekrar denenmez).
    size: (i32, i32),
    rgn: Option<([i32; 4], i32)>,
}

struct State {
    hwnd: HWND,
    set: Settings,
    /// Etkin kip (gelişmiş istenip olmadıysa güvenli).
    mode: CornerMode,
    hooks: Vec<HWINEVENTHOOK>,
    /// Öndeki uygulamanın konum kancası ve süreci.
    follow: HWINEVENTHOOK,
    follow_pid: u32,
    applied: HashMap<isize, Applied>,
    /// Gelişmiş kipte yarıçap özelliği konan pencereler → son yarıçap.
    adv: HashMap<isize, i32>,
    /// Pencere → exe adı (süreç sorgusu her olayda yapılmasın).
    exes: HashMap<isize, String>,
    gaps: gaps::Gaps,
    own_pid: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn rect_of(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

fn window_rect(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok()? };
    Some(r)
}

/// Görünen kenarlar (Win10'un görünmez kenarlıkları hariç; DPI'dan bağımsız, fiziksel).
fn frame(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).ok()? };
    (r.right > r.left).then_some(r)
}

fn cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as *mut _, 4).is_ok() && c != 0 }
}

/// Monitörün tamamı, çalışma alanı ve ölçeği.
fn monitor_of(h: HWND) -> ([i32; 4], [i32; 4], f32) {
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (rect_of(mi.rcMonitor), rect_of(mi.rcWork), dx.max(96) as f32 / 96.0)
    }
}

/// Kabuğun ve özel çizilen pencerelerin sınıfları: dokunulmaz.
const SKIP_CLASSES: [&str; 9] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "#32768", "Windows.UI.Core.CoreWindow", "TaskListThumbnailWnd", "MultitaskingViewFrame", "ForegroundStaging"];

/// Şu an bakılmaya değmeyen pencere (gizli, simge durumunda, başka masaüstünde).
/// Bölgesi olduğu gibi kalır.
fn idle(h: HWND) -> bool {
    unsafe { h.0.is_null() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || cloaked(h) }
}

/// Köşesi yuvarlanabilecek sıradan bir uygulama penceresi mi?
fn eligible(h: HWND, own_pid: u32) -> bool {
    unsafe {
        if GetAncestor(h, GA_ROOT) != h {
            return false;
        }
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if style & WS_CHILD.0 != 0 || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0) != 0 {
            return false;
        }
        // Başlık çubuklu ya da boyutlandırılabilir pencere; menüler, ipuçları, açılır pencereler değil.
        if style & WS_CAPTION.0 != WS_CAPTION.0 && style & WS_THICKFRAME.0 == 0 {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == own_pid || pid == 0 {
            return false;
        }
        let class = carlui_core::win::class_name(h);
        // CarlUI'nin kendi pencereleri (Ayarlar, dock, ada, araçlar…) ayrı
        // süreçlerde ve kendi çizimlerini/sürüklemelerini yapar; dışarıdan
        // bölge dayatmak onları bozar. Hepsi "CarlUI." önekli sınıf kullanır.
        if class.starts_with("CarlUI.") {
            return false;
        }
        !SKIP_CLASSES.contains(&class.as_str())
    }
}

/// Bölgeyi kaldırır ve işareti siler.
fn clear(h: HWND) {
    unsafe {
        if !GetPropW(h, PROP).is_invalid() {
            let _ = SetWindowRgn(h, HRGN::default(), true);
            let _ = RemovePropW(h, PROP);
        }
    }
}

/// Gelişmiş kip yarıçap özelliğini kaldırır ve pencereyi yeniden çizdirir.
fn clear_radius(h: HWND) {
    unsafe {
        if !GetPropW(h, RADIUS_PROP).is_invalid() {
            let _ = RemovePropW(h, RADIUS_PROP);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        }
    }
}

/// `CarlUI.Radius` işaretli tüm üst düzey pencerelerin özelliğini kaldırır.
fn clear_marked_radius() {
    unsafe extern "system" fn each(h: HWND, _: LPARAM) -> BOOL {
        if !GetPropW(h, RADIUS_PROP).is_invalid() {
            clear_radius(h);
        }
        TRUE
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}

/// Pencerenin kendi koordinatları fiziksel pikselden ne kadar farklı (DPI
/// farkında olmayan uygulamalarda Windows pencereyi büyütür; bölge pencerenin
/// kendi ölçeğinde verilmeli). 1.0: aynı.
fn window_scale(h: HWND, phys: RECT) -> f32 {
    unsafe {
        let ctx = GetWindowDpiAwarenessContext(h);
        if ctx.is_invalid() {
            return 1.0;
        }
        let old = SetThreadDpiAwarenessContext(ctx);
        let logical = window_rect(h);
        if !old.is_invalid() {
            SetThreadDpiAwarenessContext(old);
        }
        match logical {
            Some(l) if phys.right > phys.left => (l.right - l.left) as f32 / (phys.right - phys.left) as f32,
            _ => 1.0,
        }
    }
}

impl State {
    fn exe(&mut self, h: HWND) -> &str {
        self.exes.entry(h.0 as isize).or_insert_with(|| exe_name(&carlui_core::win::window_exe(h)))
    }

    /// Tek pencereye etkin kipin köşesini uygular (ya da gerekirse kaldırır).
    fn apply_one(&mut self, h: HWND) {
        if self.set.paused || idle(h) {
            return;
        }
        match self.mode {
            CornerMode::Safe => self.apply_safe(h),
            CornerMode::Advanced => self.apply_advanced(h),
            CornerMode::Off => {}
        }
    }

    /// Gelişmiş kip: pencereye yarıçap özelliğini koyar (ya da kaldırır) ve
    /// DWM'yi yeniden çizmeye iter; kırpmayı DWM içindeki DLL yapar.
    fn apply_advanced(&mut self, h: HWND) {
        let key = h.0 as isize;
        let radius = if eligible(h, self.own_pid) {
            let exe = self.exe(h).to_string();
            if exe.is_empty() { Some(self.set.cfg.base_radius()) } else { self.set.cfg.radius_for(&exe) }
        } else {
            None
        };
        let (_, _, scale) = monitor_of(h);
        // DWM, kırpmayı pencerenin görsel yerel (fiziksel) koordinatında uygular.
        let want = match radius {
            Some(r) if r > 0 && !unsafe { IsZoomed(h).as_bool() } => scaled(r, scale) as i32,
            _ => 0,
        };
        if self.adv.get(&key).copied().unwrap_or(0) == want {
            return;
        }
        unsafe {
            if want > 0 {
                let _ = SetPropW(h, RADIUS_PROP, HANDLE(want as isize as _));
            } else {
                let _ = RemovePropW(h, RADIUS_PROP);
            }
            // Çerçeve değişimi → DWM ValidateVisual → DLL özelliği okuyup uygular.
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        }
        if want > 0 {
            self.adv.insert(key, want);
        } else {
            self.adv.remove(&key);
        }
    }

    /// Güvenli kip: pencereye `SetWindowRgn` ile bölge verir.
    fn apply_safe(&mut self, h: HWND) {
        let key = h.0 as isize;
        let Some(window) = window_rect(h) else { return };
        let size = (window.right - window.left, window.bottom - window.top);
        // Uygun değil (ör. oyun başlığını kaldırıp kenarlıksız tam ekrana geçti):
        // daha önce bölge verdiysek kaldır.
        let radius = if eligible(h, self.own_pid) {
            let exe = self.exe(h).to_string();
            if exe.is_empty() { Some(self.set.cfg.base_radius()) } else { self.set.cfg.radius_for(&exe) }
        } else {
            None
        };
        let (mon, work, scale) = monitor_of(h);
        let seen = rect_of(frame(h).unwrap_or(window));
        let zoomed = unsafe { IsZoomed(h).as_bool() };
        let full = seen[0] <= mon[0] && seen[1] <= mon[1] && seen[2] >= mon[2] && seen[3] >= mon[3];
        let gap = self.set.cfg.gap_px() > 0;
        // Tam ekran (oyun, F11) ya da boşluksuz büyütülmüş pencere: köşe yok.
        let target = match radius {
            Some(r) if r > 0 && !full && (!zoomed || gap) => {
                let clip = zoomed.then_some(work);
                region_rect(rect_of(window), seen, clip).map(|rr| (rr, scaled(r, scale)))
            }
            _ => None,
        };
        let now = Applied { size, rgn: target };
        if self.applied.get(&key) == Some(&now) {
            return;
        }
        let Some((rr, rad)) = target else {
            clear(h);
            if radius.is_some() {
                self.applied.insert(key, now);
            } else {
                self.applied.remove(&key);
            }
            return;
        };
        let k = window_scale(h, window);
        let sc = |v: i32| (v as f32 * k).round() as i32;
        let d = (sc(rad) * 2).max(2);
        unsafe {
            // Bölgenin sağ/alt kenarı dışarıda kalır: +1.
            let rgn = CreateRoundRectRgn(sc(rr[0]), sc(rr[1]), sc(rr[2]) + 1, sc(rr[3]) + 1, d, d);
            if rgn.is_invalid() {
                return;
            }
            // Başarılıysa bölge artık pencerenin; başarısızsa (yönetici
            // penceresi, UIPI) bizde kalır ve silinir. Sonuç yine kaydedilir:
            // boyut değişmedikçe yeniden denenmez.
            if SetWindowRgn(h, rgn, true) == 0 {
                let _ = DeleteObject(rgn);
                self.applied.insert(key, now);
                return;
            }
            let _ = SetPropW(h, PROP, HANDLE(1 as _));
        }
        self.applied.insert(key, now);
    }

    /// Tüm üst düzey pencereleri tarar.
    fn apply_all(&mut self) {
        unsafe extern "system" fn each(h: HWND, list: LPARAM) -> BOOL {
            (*(list.0 as *mut Vec<HWND>)).push(h);
            TRUE
        }
        let mut list: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize));
        }
        // Kapanmış pencerelerin kayıtları.
        self.applied.retain(|&k, _| unsafe { IsWindow(HWND(k as _)).as_bool() });
        self.adv.retain(|&k, _| unsafe { IsWindow(HWND(k as _)).as_bool() });
        self.exes.retain(|&k, _| unsafe { IsWindow(HWND(k as _)).as_bool() });
        for h in list {
            self.apply_one(h);
        }
    }

    /// Dokunulan tüm pencerelerin bölgesini kaldırır.
    fn clear_all(&mut self) {
        for (&k, a) in &self.applied {
            if a.rgn.is_some() {
                clear(HWND(k as _));
            }
        }
        self.applied.clear();
        // Kayıtta olmayan ama işaretli kalan pencereler (ör. kayıt silindikten sonra).
        clear_marked();
    }

    /// Gelişmiş kipte konan tüm yarıçap özelliklerini kaldırır ve pencereleri
    /// yeniden çizdirir (DWM içindeki DLL kırpmayı böylece bırakır).
    fn clear_all_advanced(&mut self) {
        for &k in self.adv.keys() {
            clear_radius(HWND(k as _));
        }
        self.adv.clear();
        clear_marked_radius();
    }

    fn hook(&mut self, on: bool) {
        unsafe {
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
            if !self.follow.is_invalid() {
                let _ = UnhookWinEvent(self.follow);
            }
            self.follow = HWINEVENTHOOK::default();
            self.follow_pid = 0;
            if !on {
                return;
            }
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            for (a, b) in [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY),
            ] {
                let h = SetWinEventHook(a, b, None, Some(on_event), 0, 0, flags);
                if h.is_invalid() {
                    warn!("köşeler: olay kancası kurulamadı ({a:#x})");
                } else {
                    self.hooks.push(h);
                }
            }
            self.follow_front(GetForegroundWindow());
        }
    }

    /// Öndeki uygulamanın konum/boyut değişimlerini dinler (canlı boyutlandırma,
    /// büyütme, yakalama).
    fn follow_front(&mut self, front: HWND) {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(front, Some(&mut pid));
        }
        if pid == self.follow_pid || pid == self.own_pid {
            return;
        }
        unsafe {
            if !self.follow.is_invalid() {
                let _ = UnhookWinEvent(self.follow);
            }
            self.follow = if pid == 0 {
                HWINEVENTHOOK::default()
            } else {
                SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT)
            };
        }
        self.follow_pid = pid;
    }

    /// `WANT`'taki ayarı uygular.
    fn sync(&mut self) {
        let Some(s) = WANT.lock().ok().and_then(|w| w.clone()) else { return };
        let old = std::mem::replace(&mut self.set, s);
        let mut mode = self.set.wanted();
        if mode == CornerMode::Advanced {
            if let Err(why) = advanced::start(self.set.cfg.base_radius()) {
                if old.wanted() != CornerMode::Advanced || self.mode != CornerMode::Safe {
                    info!("köşeler: gelişmiş kip kullanılamıyor ({why}); güvenli kipe dönüldü");
                }
                mode = CornerMode::Safe;
            }
        } else {
            advanced::stop();
        }
        if mode != self.mode {
            info!("köşeler: {mode:?}");
            // Eski kipin bıraktıklarını temizle (bölgeler ya da özellikler).
            match self.mode {
                CornerMode::Safe => self.clear_all(),
                CornerMode::Advanced => self.clear_all_advanced(),
                CornerMode::Off => {}
            }
        }
        self.mode = mode;
        // Tam ekranda kancalar sökülür ama köşeler yerinde kalır.
        let active = mode == CornerMode::Safe || mode == CornerMode::Advanced;
        let hooked = active && !self.set.paused;
        if hooked != !self.hooks.is_empty() {
            self.hook(hooked);
        }
        if hooked && (old.cfg != self.set.cfg || old.paused || old.wanted() != mode) {
            // Yarıçap / liste / boşluk değişti ya da tam ekrandan çıkıldı: hepsi yeniden kurulur.
            self.applied.clear();
            self.adv.clear();
            self.exes.clear();
            self.apply_all();
        }
        // Tam ekranda çalışma alanına dokunma (oyun yeniden boyutlanmasın).
        if !self.set.paused {
            self.gaps.apply(self.set.cfg.gap_px());
        }
    }

    fn shutdown(&mut self) {
        self.hook(false);
        self.clear_all();
        // Önce yarıçap özelliklerini kaldırıp pencereleri yeniletelim ki DWM
        // içindeki DLL kırpmayı bıraksın; sonra DLL'e boşalmasını söyle.
        self.clear_all_advanced();
        advanced::stop();
        self.gaps.restore();
        self.mode = CornerMode::Off;
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.0.is_null() {
        return;
    }
    with(|st| match event {
        EVENT_OBJECT_DESTROY => {
            st.applied.remove(&(hwnd.0 as isize));
            st.exes.remove(&(hwnd.0 as isize));
        }
        EVENT_SYSTEM_FOREGROUND => {
            st.follow_front(hwnd);
            st.apply_one(hwnd);
        }
        _ => st.apply_one(hwnd),
    });
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER if wp.0 == TIMER_RESCAN => {
                let _ = KillTimer(hwnd, TIMER_RESCAN);
                with(|st| {
                    st.applied.clear();
                    st.apply_all();
                });
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_GAPS => {
                let _ = KillTimer(hwnd, TIMER_GAPS);
                with(|st| {
                    if !st.set.paused {
                        st.gaps.apply(st.set.cfg.gap_px());
                    }
                });
                LRESULT(0)
            }
            // Explorer (ya da başka bir program) çalışma alanını değiştirdi.
            WM_SETTINGCHANGE if wp.0 == SPI_SETWORKAREA.0 as usize => {
                SetTimer(hwnd, TIMER_GAPS, 400, None);
                SetTimer(hwnd, TIMER_RESCAN, 600, None);
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                SetTimer(hwnd, TIMER_GAPS, 800, None);
                SetTimer(hwnd, TIMER_RESCAN, 1000, None);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            // DWM yeniden başladı (çökme, sürücü sıfırlama): gelişmiş kip
            // kancaları gitti; güvenli kipe dön ve bölgeleri yeniden kur.
            WM_DWMCOMPOSITIONCHANGED => {
                if advanced::active() {
                    advanced::lost();
                    with(|st| {
                        st.mode = CornerMode::Off;
                        st.sync();
                    });
                }
                SetTimer(hwnd, TIMER_RESCAN, 1500, None);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn run() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(inst) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: CLASS, ..Default::default() });
        // Yayın mesajlarını (WM_SETTINGCHANGE, WM_DWMCOMPOSITIONCHANGED) alabilmek
        // için gizli ama üst düzey pencere.
        let hwnd = match CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!("CarlUI Corners"), WS_POPUP, 0, 0, 0, 0, None, None, inst, None) {
            Ok(h) => h,
            Err(e) => {
                warn!("köşeler: pencere açılamadı: {e}");
                return;
            }
        };
        let own_pid = GetCurrentProcessId();
        let off = Settings { cfg: CornersConfig { mode: CornerMode::Off, gap: 0, ..Default::default() }, paused: false };
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                hwnd,
                set: off,
                mode: CornerMode::Off,
                hooks: Vec::new(),
                follow: HWINEVENTHOOK::default(),
                follow_pid: 0,
                applied: HashMap::new(),
                adv: HashMap::new(),
                exes: HashMap::new(),
                gaps: gaps::Gaps::default(),
                own_pid,
            })
        });
        THREAD.store(GetCurrentThreadId(), Release);
        with(|st| st.sync());
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.0.is_null() && msg.message == WM_SYNC {
                with(|st| st.sync());
                continue;
            }
            if msg.hwnd.0.is_null() && msg.message == WM_STOP {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        THREAD.store(0, Release);
        if let Some(mut st) = STATE.with(|s| s.borrow_mut().take()) {
            st.shutdown();
            let _ = DestroyWindow(st.hwnd);
        }
        let (lock, cv) = &STOPPED;
        if let Ok(mut done) = lock.lock() {
            *done = true;
            cv.notify_all();
        }
    }
}
