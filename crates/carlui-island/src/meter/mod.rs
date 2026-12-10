//! Bu modül "medya ekolayzırı sese göre değil, ezbere zıplıyor" sorununu
//! çözüyor: medya çalarken hoparlöre giden ses dinlenir (bkz. `capture.rs`),
//! bas/orta/tiz seviyelerine ayrılır (bkz. `bands.rs`) ve saniyede ~30 kez
//! adaya iletilir. Çubuklar bu değerleri compositor'de yumuşakça izler.
//! Hoparlöre giden ses karışıktır (Discord, oyun…); yalnızca medya
//! uygulamasının payı geçirilir (bkz. `mix.rs`, `sessions.rs`).
//! Medya durunca yakalama kapanır; boşta CPU harcanmaz. Ses yakalanamazsa
//! (aygıt yok, biçim desteklenmiyor) `live` false olur ve çubuklar eski
//! ezbere animasyona döner.

mod bands;
mod capture;
mod mix;
mod sessions;
#[cfg(test)]
mod tests;

use bands::Bands;
use capture::Capture;
use mix::Smooth;
use sessions::Sessions;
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
/// Varsayılan aygıt bu kadar adımda bir denetlenir (~2 sn).
const DEVICE_EVERY: u32 = 60;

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
        let mut cap: Option<(Capture, Bands)> = None;
        let mut last = usize::MAX;
        let mut tick = 0u32;
        let mut at = Instant::now();
        // Ses oturumları ve hangi medya kimliği için tarandıkları.
        let mut sess: Option<(String, Sessions)> = None;
        let mut share = Smooth::default();
        loop {
            std::thread::sleep(TICK);
            let Some(app) = wanted() else {
                cap = None;
                sess = None;
                share = Smooth::default();
                continue;
            };
            tick = tick.wrapping_add(1);
            if cap.as_ref().is_some_and(|(c, _)| tick.is_multiple_of(DEVICE_EVERY) && capture::default_id().is_some_and(|id| id != c.device)) {
                cap = None;
            }
            // Yeni açılan uygulamalar ve aygıt değişimi için arada bir yeniden tara.
            if tick.is_multiple_of(DEVICE_EVERY) || sess.as_ref().is_none_or(|(a, _)| *a != app) {
                sess = Some((app.clone(), Sessions::scan(&app)));
            }
            if cap.is_none() {
                match Capture::open() {
                    Ok(c) => {
                        let b = Bands::new(c.rate);
                        cap = Some((c, b));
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
            let Some((c, b)) = cap.as_mut() else { continue };
            let g = sess.as_ref().map_or(1.0, |(_, s)| {
                let l = s.read();
                mix::gain(share.update(mix::share(l.media, l.other)), l.volume)
            });
            if c.read(|x| b.push(x * g)).is_err() {
                cap = None;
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
