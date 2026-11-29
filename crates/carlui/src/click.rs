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
use std::time::Instant;
#[cfg(test)]
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Basılıyken boyut.
const PRESSED: f32 = 0.75;
/// Kademe noktaları (ms, boyut); aralarından ekran hızında akarak geçilir.
/// Basma: %100 → %90 → %80 → %75.
const DOWN: &[(f32, f32)] = &[(0.0, 1.0), (20.0, 0.9), (40.0, 0.8), (60.0, PRESSED)];
/// Bırakma: %75 → %80 → %90, bitiş: %90 → %100.
const UP: &[(f32, f32)] = &[(0.0, PRESSED), (25.0, 0.8), (60.0, 0.9), (120.0, 1.0)];

/// Ham girdideki tuş bayrakları (RI_MOUSE_*).
const LEFT_DOWN: u16 = 0x0001;
const LEFT_UP: u16 = 0x0002;
const RIGHT_DOWN: u16 = 0x0004;
const RIGHT_UP: u16 = 0x0008;

/// CarlUI imlecinin keskin küçük kareleri: (rol, boyut) → görsel.
static SHARP: Mutex<Option<HashMap<(u32, u32), swap::Pixels>>> = Mutex::new(None);

/// `k` katındaki piksel boyutu.
fn px_size(base: u32, k: f32) -> u32 {
    ((base as f32 * k).round() as u32).clamp(8.min(base), base)
}

/// Geçişin kullandığı her piksel boyutu: %75 ile asıl boyut arası.
fn sizes(base: u32) -> Vec<u32> {
    (px_size(base, PRESSED)..base).collect()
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

/// Kademe noktaları arasında doğrusal akan canlandırma.
#[derive(Clone, Copy)]
struct Anim {
    /// Yolun başlangıcı (ortadan girildiyse geçmişte).
    start: Instant,
    path: &'static [(f32, f32)],
}

/// Yolda `t` ms'deki boyut.
fn interp(path: &[(f32, f32)], t: f32) -> f32 {
    let Some(&(_, mut last)) = path.first() else { return 1.0 };
    for w in path.windows(2) {
        let ((t0, k0), (t1, k1)) = (w[0], w[1]);
        if t <= t0 {
            return k0;
        }
        if t < t1 {
            return k0 + (k1 - k0) * (t - t0) / (t1 - t0);
        }
        last = k1;
    }
    last
}

/// `k` boyutuna yolda ilk varılan an (yol tek yönlü).
fn time_of(path: &[(f32, f32)], k: f32) -> f32 {
    for w in path.windows(2) {
        let ((t0, k0), (t1, k1)) = (w[0], w[1]);
        let (lo, hi) = if k0 < k1 { (k0, k1) } else { (k1, k0) };
        if (lo..=hi).contains(&k) {
            return if k1 == k0 { t0 } else { t0 + (t1 - t0) * (k - k0) / (k1 - k0) };
        }
    }
    // Yolun dışında: başlangıçtan önceyse baştan, sonrasıysa sondan.
    let (first, last) = (path[0], path[path.len() - 1]);
    if (first.1 < last.1) == (k < first.1) { first.0 } else { last.0 }
}

impl Anim {
    /// `from` boyutundan devam eder (yarıda bırakılan basma geri küçülmesin,
    /// geri büyürken yeniden basılınca o boyuttan küçülsün).
    fn new(path: &'static [(f32, f32)], from: f32, now: Instant) -> Anim {
        let t = std::time::Duration::from_secs_f32(time_of(path, from) / 1000.0);
        Anim { start: now.checked_sub(t).unwrap_or(now), path }
    }

    fn ms(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.start).as_secs_f32() * 1000.0
    }

    fn at(&self, now: Instant) -> f32 {
        interp(self.path, self.ms(now))
    }

    fn done(&self, now: Instant) -> bool {
        self.path.last().is_none_or(|l| self.ms(now) >= l.0)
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
        let w = px_size(self.src.w as u32, k);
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
    /// Gösterilen kademe (1 = asıl boyut).
    k: f32,
    held: bool,
}

impl State {
    fn animate(&mut self, seq: &'static [(f32, f32)], now: Instant) {
        let from = if self.press.is_some() && self.k > 0.0 { self.k } else { 1.0 };
        self.anim = Some(Anim::new(seq, from, now));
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
                s.k = 1.0;
            }
            s.animate(DOWN, now);
            s.held = true;
            step(s, now);
            clock::start(hwnd, clock::CLICK);
        } else if s.held && (flags & up != 0 || unsafe { GetAsyncKeyState(vk.0 as i32) } >= 0) {
            // Bırakma kaçırıldıysa (ör. güvenli masaüstü) tuşun durumu düzeltir.
            s.held = false;
            s.animate(UP, now);
            step(s, now);
            clock::start(hwnd, clock::CLICK);
        }
    });
}

/// Şu anki kareyi gösterir; canlandırma bittiyse `true`. Bırakma bitince
/// asıl imleç geri konur.
fn step(s: &mut State, now: Instant) -> bool {
    let (Some(p), Some(a)) = (s.press.as_mut(), s.anim) else { return true };
    let k = a.at(now);
    p.show(k);
    s.k = k;
    if a.done(now) {
        s.anim = None;
        if !s.held {
            s.press = None;
            s.k = 1.0;
        }
        return true;
    }
    false
}

/// `FRAME`: canlandırmayı ilerletir; geri büyüme bitince asıl imleç döner.
pub fn tick() {
    clock::done();
    STATE.with_borrow_mut(|s| {
        if step(s, Instant::now()) {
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

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn her_piksel_boyutu_hazir() {
        assert_eq!(sizes(32), (24..32).collect::<Vec<_>>());
    }

    #[test]
    fn kademelerden_akarak_gecer() {
        let now = Instant::now();
        let ms = |n| now + Duration::from_millis(n);
        let down = Anim::new(DOWN, 1.0, now);
        assert!(near(down.at(now), 1.0));
        assert!(near(down.at(ms(10)), 0.95));
        assert!(near(down.at(ms(20)), 0.9));
        assert!(near(down.at(ms(40)), 0.8));
        assert!(near(down.at(ms(60)), PRESSED));
        assert!(down.done(ms(60)));
        let up = Anim::new(UP, PRESSED, now);
        assert!(near(up.at(ms(25)), 0.8));
        assert!(near(up.at(ms(60)), 0.9));
        assert!(near(up.at(ms(200)), 1.0));
    }

    #[test]
    fn yarida_birakilinca_oradan_devam() {
        let now = Instant::now();
        // %90'dayken bırakıldı: geri küçülmeden %90'dan büyür.
        let up = Anim::new(UP, 0.9, now);
        assert!(near(up.at(now), 0.9));
        // %90'a dönerken yeniden basıldı: %90'dan küçülür.
        assert!(near(Anim::new(DOWN, 0.9, now).at(now), 0.9));
    }
}
