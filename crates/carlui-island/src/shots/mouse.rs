//! Oyun üstünde fare kancası. Kendi iş parçacığında çalışır: düzenleyici çizerken
//! imleç takılmaz.
//!
//! Oyun imleci gizlemiş ya da ortaya kilitlemişse Windows'un imleci yürümez. O
//! zaman farenin hareketi burada toplanır, imleci düzenleyici çizer.

use super::*;
use std::sync::atomic::AtomicI32;
use windows::Win32::System::Threading::GetCurrentThreadId;

/// İmleci düzenleyici çiziyor.
pub(super) static OWN: AtomicBool = AtomicBool::new(false);
/// Sol düğme basılı. Yutulan basışı `GetAsyncKeyState` göstermez.
pub(super) static LEFT: AtomicBool = AtomicBool::new(false);
static X: AtomicI32 = AtomicI32::new(0);
static Y: AtomicI32 = AtomicI32::new(0);
/// Kanca bu açılışta fareyi gördü.
pub(super) static HEARD: AtomicBool = AtomicBool::new(false);
/// Kuyrukta okunmamış hareket var; sonrakiler yalnız konumu günceller.
static WAITING: AtomicBool = AtomicBool::new(false);
/// Basılışı yutulan düğmeler (1 sol, 2 sağ, 4 orta, 8 ve 16 yan).
static TAKEN: AtomicU32 = AtomicU32::new(0);

pub(super) struct MouseHook(u32);

/// Düzenleyici kapandı. Kanca, yuttuğu basışın bırakılışı gelene kadar durur:
/// "Kopyala"ya basınca bırakılış alttaki pencereye gitmesin.
const CLOSE: u32 = WM_APP;
const LINGER: Duration = Duration::from_secs(5);

/// İmleç gizli ya da küçücük bir alana kilitli mi?
pub(super) fn locked() -> bool {
    unsafe {
        let mut c = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        let hidden = GetCursorInfo(&mut c).is_ok() && c.flags.0 & CURSOR_SHOWING.0 == 0;
        let mut r = RECT::default();
        let tight = GetClipCursor(&mut r).is_ok() && (r.right - r.left < 200 || r.bottom - r.top < 200);
        hidden || tight
    }
}

/// Son konum (ekran); hareket iletisi işlenirken bir kez alınır.
pub(super) fn take_pos() -> (i32, i32) {
    WAITING.store(false, Ordering::SeqCst);
    (X.load(Ordering::Relaxed), Y.load(Ordering::Relaxed))
}

pub(super) fn pos() -> (i32, i32) {
    (X.load(Ordering::Relaxed), Y.load(Ordering::Relaxed))
}

impl MouseHook {
    pub fn start(own: bool) -> Self {
        let p = cursor();
        X.store(p.x, Ordering::Relaxed);
        Y.store(p.y, Ordering::Relaxed);
        OWN.store(own, Ordering::SeqCst);
        LEFT.store(false, Ordering::SeqCst);
        WAITING.store(false, Ordering::SeqCst);
        HEARD.store(false, Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("shot-mouse".into()).spawn(move || unsafe {
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), GetModuleHandleW(None).unwrap_or_default(), 0);
            let mut msg = MSG::default();
            // Kuyruk, numara verilmeden önce kurulsun: kapatma iletisi kaybolmasın.
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let _ = tx.send(GetCurrentThreadId());
            let Ok(hook) = hook else {
                carlui_core::warn!("fare kancası kurulamadı");
                return;
            };
            let mut closing = None::<Instant>;
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == CLOSE {
                    closing = Some(Instant::now());
                    SetTimer(None, 0, 50, None);
                }
                let Some(at) = closing else { continue };
                if at.elapsed() > LINGER {
                    TAKEN.store(0, Ordering::SeqCst);
                }
                if TAKEN.load(Ordering::SeqCst) == 0 {
                    break;
                }
            }
            let _ = UnhookWindowsHookEx(hook);
        });
        Self(rx.recv().unwrap_or(0))
    }
}

impl Drop for MouseHook {
    fn drop(&mut self) {
        OWN.store(false, Ordering::SeqCst);
        HEARD.store(false, Ordering::SeqCst);
        unsafe {
            let _ = PostThreadMessageW(self.0, CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let open = PASSIVE.load(Ordering::Relaxed);
    if code >= 0 && (open || TAKEN.load(Ordering::Relaxed) != 0) {
        if open {
            HEARD.store(true, Ordering::Relaxed);
        }
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        let msg = wp.0 as u32;
        let ov = HWND(OVERLAY_HWND.load(Ordering::Relaxed) as _);
        let own = OWN.load(Ordering::Relaxed);
        let side = if m.mouseData >> 16 == 1 { 8 } else { 16 };
        let post = |msg: u32| {
            let (x, y) = pos();
            let _ = PostMessageW(ov, WM_APP_SHOT_MOUSE, WPARAM(msg as usize), LPARAM(((y as i64) << 32 | (x as u32 as i64)) as isize));
        };
        if own {
            if msg == WM_MOUSEMOVE {
                let now = cursor();
                let mut r = RECT::default();
                let _ = GetWindowRect(ov, &mut r);
                X.store((pos().0 + m.pt.x - now.x).clamp(r.left, (r.right - 1).max(r.left)), Ordering::Relaxed);
                Y.store((pos().1 + m.pt.y - now.y).clamp(r.top, (r.bottom - 1).max(r.top)), Ordering::Relaxed);
            }
        } else {
            X.store(m.pt.x, Ordering::Relaxed);
            Y.store(m.pt.y, Ordering::Relaxed);
        }
        let press = |bit: u32| TAKEN.fetch_or(bit, Ordering::Relaxed);
        // Düzenleyici açılmadan basılan düğmenin bırakılışı oyunundur.
        let release = |bit: u32| TAKEN.fetch_and(!bit, Ordering::Relaxed) & bit != 0;
        match msg {
            WM_LBUTTONUP if release(1) => {
                LEFT.store(false, Ordering::SeqCst);
                if open {
                    post(msg);
                }
                return LRESULT(1);
            }
            WM_RBUTTONUP if release(2) => {
                if open {
                    post(msg);
                }
                return LRESULT(1);
            }
            WM_MBUTTONUP if release(4) => return LRESULT(1),
            WM_XBUTTONUP if release(side) => return LRESULT(1),
            _ if !open => {}
            WM_MOUSEMOVE => {
                if !WAITING.swap(true, Ordering::SeqCst) {
                    post(msg);
                }
                if own {
                    return LRESULT(1);
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                press(1);
                LEFT.store(true, Ordering::SeqCst);
                post(WM_LBUTTONDOWN);
                return LRESULT(1);
            }
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => {
                press(2);
                return LRESULT(1);
            }
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => {
                press(4);
                return LRESULT(1);
            }
            WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => {
                press(side);
                return LRESULT(1);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => return LRESULT(1),
            _ => {}
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
