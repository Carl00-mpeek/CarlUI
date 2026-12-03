//! Ekran kenarında boşluk: her monitörün çalışma alanı (`SPI_SETWORKAREA`) her
//! kenardan daraltılır; büyütülen ve yakalanan pencereler bu boşlukla oturur,
//! tam ekran uygulamalar monitörün tamamını kullandığı için etkilenmez.
//!
//! Pencere köşelerini yuvarlama özelliği kaldırıldı: güvenli kip
//! (`SetWindowRgn`) Windows 10'da başlık çubuğunu üstte yuvarlayamıyordu ve
//! gelişmiş (DWM enjeksiyonlu) kip yönetici gerektiriyordu. Geriye yalnızca
//! kenar boşluğu kaldı. Ayar bölümü uyumluluk için `[corners]` adıyla kalır.
//!
//! Neden ayrı iş parçacığı: ana süreç DPI farkında değil, çalışma alanı ise
//! fiziksel pikselde hesaplanmalı. Bu iş parçacığı "monitör başına DPI
//! farkında" çalışır (`zones` ile aynı yaklaşım).
//!
//! Geri alma: değiştirilen çalışma alanı `gaps` modülünün durum dosyasından
//! geri konur. Eski "Güvenli köşe" sürümünden kalmış pencere bölgeleri de bir
//! kez temizlenir (yükseltme temizliği).

mod gaps;

use carlui_core::config::{Config, CornersConfig};
use carlui_core::warn;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Condvar, Mutex, Once};
use std::time::Duration;
use gaps::Gaps;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::{SetWindowRgn, HRGN},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

/// Ayarlar değişti: `WANT`'ı yeniden oku.
const WM_SYNC: u32 = WM_APP + 1;
/// Her şeyi geri alıp iş parçacığını bitir.
const WM_STOP: u32 = WM_APP + 2;
/// Çalışma alanı başkası tarafından değişti: boşluğu yeniden uygula.
const TIMER_GAPS: usize = 2;
const CLASS: PCWSTR = w!("CarlUI.Corners");

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    cfg: CornersConfig,
    /// Tam ekran bir uygulama önde: çalışma alanına dokunulmaz.
    paused: bool,
}

static WANT: Mutex<Option<Settings>> = Mutex::new(None);
static THREAD: AtomicU32 = AtomicU32::new(0);
static START: Once = Once::new();
/// `stop` iş parçacığı her şeyi geri alana kadar bekler.
static STOPPED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Ayara ve tam ekran durumuna göre boşluğu açar/kapatır. Ucuzdur; her tam
/// ekran kontrolünde çağrılabilir.
pub fn sync(cfg: &Config, fullscreen: bool) {
    let s = Settings { cfg: cfg.corners.clone(), paused: fullscreen };
    {
        let Ok(mut w) = WANT.lock() else { return };
        if w.as_ref() == Some(&s) {
            return;
        }
        let needed = s.cfg.gap > 0;
        *w = Some(s);
        if !needed && !START.is_completed() {
            return;
        }
    }
    START.call_once(|| {
        if let Err(e) = std::thread::Builder::new().name("corners".into()).spawn(run) {
            warn!("boşluk başlatılamadı: {e}");
        }
    });
    post(WM_SYNC);
}

fn post(msg: u32) -> bool {
    let t = THREAD.load(Acquire);
    t != 0 && unsafe { PostThreadMessageW(t, msg, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Kapanışta: çalışma alanını geri alır (en çok ~1 sn bekler).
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

/// Önceki oturumdan (çökme, sonlandırma, eski sürüm) kalanları geri alır:
/// daraltılmış çalışma alanı ve eski "Güvenli köşe" sürümünden kalmış pencere
/// bölgeleri. Herhangi bir iş parçacığından çağrılabilir.
pub fn restore_leftovers() {
    clear_leftover_regions();
    gaps::restore_saved();
}

/// Eski sürümlerin pencerelere koyduğu köşe bölgelerini kaldırır (artık köşe
/// yuvarlanmıyor; yükseltince kalan bölgeler düzleştirilir).
fn clear_leftover_regions() {
    unsafe extern "system" fn each(h: HWND, n: LPARAM) -> BOOL {
        for prop in [w!("CarlUI.Corner"), w!("CarlUI.Radius")] {
            if !GetPropW(h, prop).is_invalid() {
                let _ = SetWindowRgn(h, HRGN::default(), true);
                let _ = RemovePropW(h, prop);
                *(n.0 as *mut u32) += 1;
            }
        }
        TRUE
    }
    let mut n = 0u32;
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut n as *mut u32 as isize));
    }
    if n > 0 {
        warn!("köşeler: eski sürümden kalan {n} pencere bölgesi kaldırıldı");
    }
}

struct State {
    hwnd: HWND,
    set: Settings,
    gaps: Gaps,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

impl State {
    /// `WANT`'taki ayarı uygular.
    fn sync(&mut self) {
        let Some(s) = WANT.lock().ok().and_then(|w| w.clone()) else { return };
        self.set = s;
        // Tam ekranda çalışma alanına dokunma (oyun yeniden boyutlanmasın).
        if !self.set.paused {
            self.gaps.apply(self.set.cfg.gap_px());
        }
    }

    fn shutdown(&mut self) {
        self.gaps.restore();
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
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
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                SetTimer(hwnd, TIMER_GAPS, 800, None);
                DefWindowProcW(hwnd, msg, wp, lp)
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
        // Yayın mesajlarını (WM_SETTINGCHANGE, WM_DISPLAYCHANGE) alabilmek için
        // gizli ama üst düzey pencere.
        let hwnd = match CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!("CarlUI Corners"), WS_POPUP, 0, 0, 0, 0, None, None, inst, None) {
            Ok(h) => h,
            Err(e) => {
                warn!("boşluk: pencere açılamadı: {e}");
                return;
            }
        };
        let off = Settings { cfg: CornersConfig { gap: 0 }, paused: false };
        STATE.with(|s| {
            *s.borrow_mut() = Some(State { hwnd, set: off, gaps: Gaps::default() })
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
