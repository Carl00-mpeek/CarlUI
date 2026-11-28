//! Tıklama canlandırması: farenin birincil tuşuna basınca görünen imleç (ok,
//! bağlantı eli…) yumuşakça %75'e küçülür, basılı kaldıkça öyle durur;
//! bırakınca %90'ın üstünden akarak asıl boyutuna döner. Küçülme imlecin
//! sıcak noktasına (okun ucu, elin parmak ucu) göre olur: tıklanan nokta kaymaz.
//!
//! Tuşlar sallama ile aynı ham girdiden (`WM_INPUT`) okunur. Kareler sistem
//! imlecinin rolü geçici olarak değiştirilerek gösterilir (`swap::Swap`),
//! çizimi Windows yapar, fare gecikmesi olmaz. CarlUI imlecinin küçük kareleri
//! imleç uygulanırken arka planda keskin çizilip saklanır; Windows şemasında
//! (ya da kareler henüz hazır değilse) görünen imleç küçültülür.

use crate::shake::clock;
use carlui_core::config::CursorConfig;
use carlui_core::cursor::{self, swap};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Basılıyken boyut.
const PRESSED: f32 = 0.75;
/// Küçülme ve geri büyüme süreleri.
const DOWN: Duration = Duration::from_millis(70);
const UP: Duration = Duration::from_millis(170);

/// Ham girdideki tuş bayrakları (RI_MOUSE_*).
const LEFT_DOWN: u16 = 0x0001;
const LEFT_UP: u16 = 0x0002;
const RIGHT_DOWN: u16 = 0x0004;
const RIGHT_UP: u16 = 0x0008;

/// CarlUI imlecinin keskin küçük kareleri: (rol, boyut) → görsel.
static SHARP: Mutex<Option<HashMap<(u32, u32), swap::Pixels>>> = Mutex::new(None);

/// Küçülmenin kullandığı boyutlar: asıl boyutun %75'i ile asıl boyut arası.
fn sizes(base: u32) -> Vec<u32> {
    let lo = (base as f32 * PRESSED).round() as u32;
    (lo.max(8)..base).collect()
}

/// CarlUI imleci uygulandıktan sonra (imleç iş parçacığında): ok ve elin
/// küçük karelerini keskin çizip saklar.
pub fn warm(cfg: &CursorConfig) {
    if !(cfg.enabled && cfg.click) {
        forget();
        return;
    }
    let s = sizes(cursor::size(cfg));
    let mut map = HashMap::new();
    for id in [32512u32, 32649] {
        for (size, px) in cursor::press_frames(cfg, id, &s) {
            map.insert((id, size), px);
        }
    }
    if let Ok(mut g) = SHARP.lock() {
        *g = Some(map);
    }
}

/// Saklı kareleri siler (imleç değişti; eski görünüm gösterilmesin).
pub fn forget() {
    if let Ok(mut g) = SHARP.lock() {
        *g = None;
    }
}

fn sharp(id: u32, size: u32) -> Option<swap::Pixels> {
    SHARP.lock().ok()?.as_ref()?.get(&(id, size)).cloned()
}

/// Yavaş biten geçiş (0..1 → 0..1).
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[derive(Clone, Copy)]
struct Anim {
    start: Instant,
    from: f32,
    to: f32,
    len: Duration,
}

impl Anim {
    fn at(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.len.as_secs_f32();
        self.from + (self.to - self.from) * ease_out(t)
    }

    fn done(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) >= self.len
    }
}

/// Basılan imleç: değiştirilen rol, asıl görseli ve hazırlanan kareler.
struct Press {
    swap: swap::Swap,
    src: swap::Pixels,
    frames: HashMap<u32, HCURSOR>,
    shown: Option<u32>,
}

impl Press {
    fn begin() -> Option<Press> {
        let (_, c) = swap::shown()?;
        let id = swap::role(c)?;
        let src = swap::pixels(c)?;
        let swap = swap::Swap::begin(id)?;
        Some(Press { swap, src, frames: HashMap::new(), shown: None })
    }

    /// `k` katındaki kareyi gösterir (boyut değiştiyse).
    fn show(&mut self, k: f32) {
        let w = ((self.src.w as f32 * k).round() as u32).clamp(8, self.src.w as u32);
        if self.shown == Some(w) {
            return;
        }
        let c = match self.frames.get(&w) {
            Some(c) => *c,
            None => {
                let px = sharp(self.swap.id(), w).filter(|p| p.w == w as usize).unwrap_or_else(|| {
                    let h = ((self.src.h as f32 * w as f32 / self.src.w as f32).round() as usize).max(1);
                    swap::scale(&self.src, w as usize, h)
                });
                let Some(c) = swap::make(&px) else { return };
                self.frames.insert(w, c);
                c
            }
        };
        self.swap.show(c);
        self.shown = Some(w);
    }
}

impl Drop for Press {
    fn drop(&mut self) {
        // Önce kareler bırakılır, sonra `swap` asıl imleci geri koyar
        // (gösterilen kare zaten kopyaydı).
        for c in self.frames.values() {
            unsafe {
                let _ = DestroyCursor(*c);
            }
        }
    }
}

#[derive(Default)]
struct State {
    press: Option<Press>,
    anim: Option<Anim>,
    held: bool,
}

impl State {
    fn now_k(&self, now: Instant) -> f32 {
        self.anim.map_or(if self.held { PRESSED } else { 1.0 }, |a| a.at(now))
    }

    fn animate(&mut self, to: f32, len: Duration, now: Instant) {
        let from = self.now_k(now);
        self.anim = Some(Anim { start: now, from, to, len });
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// İmleç şu an tıklama yüzünden değiştirilmiş mi?
pub fn active() -> bool {
    STATE.with_borrow(|s| s.press.is_some())
}

/// Ham girdideki fare tuşu bayrakları; fare değilse 0.
fn button_flags(lp: LPARAM) -> u16 {
    let mut raw = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let n = unsafe { GetRawInputData(HRAWINPUT(lp.0 as _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut size, std::mem::size_of::<RAWINPUTHEADER>() as u32) };
    if n == u32::MAX || n == 0 || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return 0;
    }
    unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags }
}

/// Birincil tuş sol mu (solak ayarında sağ tuş birincildir)? Ham girdi ve
/// `GetAsyncKeyState` fiziksel tuşları verir.
fn primary_is_left() -> bool {
    unsafe { GetSystemMetrics(SM_SWAPBUTTON) == 0 }
}

/// `WM_INPUT`: birincil tuşa basıldı/bırakıldı mı?
pub fn input(hwnd: HWND, lp: LPARAM, cfg: &CursorConfig) {
    if !cfg.click {
        return;
    }
    let flags = button_flags(lp);
    let (dn, up, vk) = if primary_is_left() { (LEFT_DOWN, LEFT_UP, VK_LBUTTON) } else { (RIGHT_DOWN, RIGHT_UP, VK_RBUTTON) };
    STATE.with_borrow_mut(|s| {
        let now = Instant::now();
        if flags & dn != 0 {
            if s.press.is_none() {
                if crate::shake::active() {
                    return;
                }
                s.press = Press::begin();
                if s.press.is_none() {
                    return;
                }
                s.anim = None;
            }
            s.animate(PRESSED, DOWN, now);
            s.held = true;
            clock::start(hwnd, clock::CLICK);
        } else if s.held && (flags & up != 0 || unsafe { GetAsyncKeyState(vk.0 as i32) } >= 0) {
            // Bırakma kaçırıldıysa (ör. güvenli masaüstü) tuşun durumu düzeltir.
            s.held = false;
            s.animate(1.0, UP, now);
            clock::start(hwnd, clock::CLICK);
        }
    });
}

/// `FRAME`: canlandırmayı ilerletir; geri büyüme bitince asıl imleç döner.
pub fn tick() {
    clock::done();
    STATE.with_borrow_mut(|s| {
        let now = Instant::now();
        let (Some(p), Some(a)) = (s.press.as_mut(), s.anim) else {
            clock::stop(clock::CLICK);
            return;
        };
        p.show(a.at(now));
        if a.done(now) {
            s.anim = None;
            if !s.held {
                s.press = None;
            }
            clock::stop(clock::CLICK);
        }
    });
}

/// Asıl imleci hemen geri koyar (ayar değişti, imleç yeniden uygulanacak,
/// tam ekran, kapanış).
pub fn stop() {
    clock::stop(clock::CLICK);
    STATE.with_borrow_mut(|s| *s = State::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boyutlar_yuzde_75_ile_asil_arasi() {
        assert_eq!(sizes(24), (18..24).collect::<Vec<_>>());
        assert_eq!(sizes(32).first(), Some(&24));
        assert!(!sizes(32).contains(&32));
    }

    #[test]
    fn gecis_hizli_baslar_yavas_biter() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        // Bırakmanın ilk üçte birinde %90'ı geçer (görseldeki "Release ~%90").
        let a = Anim { start: Instant::now(), from: PRESSED, to: 1.0, len: UP };
        assert!(a.at(a.start + UP / 3) > 0.9);
    }
}
