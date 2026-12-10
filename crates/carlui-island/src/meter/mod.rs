//! Bu modül "medya ekolayzırı sese göre değil, ezbere zıplıyor" sorununu
//! çözüyor: medya çalarken onu çalan uygulamanın sesi dinlenir (bkz. `source.rs`),
//! bas/orta/tiz seviyelerine ayrılır (bkz. `bands.rs`) ve saniyede ~30 kez
//! adaya iletilir. Çubuklar bu değerleri compositor'de yumuşakça izler.
//! Medya durunca yakalama kapanır; boşta CPU harcanmaz. Ses yakalanamazsa
//! (aygıt yok, biçim desteklenmiyor) `live` false olur ve çubuklar eski
//! ezbere animasyona döner.

mod app_client;
mod bands;
mod capture;
mod mix;
mod sessions;
mod source;
#[cfg(test)]
mod tests;

use bands::Bands;
use source::Source;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    System::Com::*,
    UI::WindowsAndMessaging::PostMessageW,
};

/// Seviye iletilerinin aralığı.
const TICK: Duration = Duration::from_millis(33);
/// Çıkış aygıtı ve ses oturumları bu kadar adımda bir denetlenir (~2 sn).
const CHECK_EVERY: u32 = 60;

/// Çalan medyanın kimliği; çalmıyorsa `None`.
static WANT: Mutex<Option<String>> = Mutex::new(None);

/// Çalan medya uygulamasının kimliği: yalnızca çalarken ses dinlenir.
pub fn want(app: Option<String>) {
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = app;
}

fn wanted() -> Option<String> {
    WANT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Üç bant (0..1) ve "ses gerçekten dinleniyor" bilgisini tek sayıya sığdırır.
pub fn pack(v: [f32; 3], live: bool) -> usize {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as usize;
    b(v[0]) | b(v[1]) << 8 | b(v[2]) << 16 | (live as usize) << 24
}

pub fn unpack(code: usize) -> ([f32; 3], bool) {
    let b = |s: u32| ((code >> s) & 0xFF) as f32 / 255.0;
    ([b(0), b(8), b(16)], code >> 24 & 1 == 1)
}

pub fn start(hwnd: isize, msg: u32) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let post = |code: usize| unsafe {
            let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(code), LPARAM(0));
        };
        let mut src: Option<(String, Source, Bands)> = None;
        let mut last = usize::MAX;
        let mut tick = 0u32;
        let mut at = Instant::now();
        loop {
            std::thread::sleep(TICK);
            let Some(app) = wanted() else {
                src = None;
                continue;
            };
            tick = tick.wrapping_add(1);
            if src.as_mut().is_some_and(|(a, s, _)| *a != app || (tick.is_multiple_of(CHECK_EVERY) && !s.refresh(&app))) {
                src = None;
            }
            if src.is_none() {
                match Source::open(&app) {
                    Ok(s) => {
                        let b = Bands::new(s.rate());
                        src = Some((app, s, b));
                        at = Instant::now();
                    }
                    Err(_) => {
                        // Bir süre sonra yeniden dene; o sırada ezbere animasyon.
                        let code = pack([0.0; 3], false);
                        if code != last {
                            post(code);
                            last = code;
                        }
                        std::thread::sleep(Duration::from_secs(3));
                        continue;
                    }
                }
            }
            let Some((_, s, b)) = src.as_mut() else { continue };
            if s.read(|x| b.push(x)).is_err() {
                src = None;
                continue;
            }
            let now = Instant::now();
            let v = b.take(now.duration_since(at).as_secs_f32());
            at = now;
            let code = pack(v, true);
            if code != last {
                post(code);
                last = code;
            }
        }
    });
}
