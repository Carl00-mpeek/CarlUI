//! Bu modül "medya ekolayzırı sese göre değil, ezbere zıplıyor" sorununu
//! çözüyor: medya çalarken onu çalan uygulamanın sesi dinlenir (bkz. `source.rs`),
//! bastan tize yedi banda ayrılır (bkz. `bands.rs`) ve ekranın yenileme
//! hızında adaya iletilir. Çubuklar bu değerleri compositor'de yumuşakça izler.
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

/// Ekran hızı okunamazsa seviye iletilerinin aralığı (60 Hz).
const TICK: Duration = Duration::from_micros(16_667);
/// Ses ~10 ms'lik paketlerle gelir; daha sık iletmek yeni bilgi taşımaz.
const MIN_TICK: Duration = Duration::from_millis(7);
/// Çıkış aygıtı, ses oturumları ve ekran hızı bu arayla denetlenir.
const CHECK_EVERY: Duration = Duration::from_secs(2);

/// Adanın bulunduğu ekranın bir karesi: seviyeler ekran hızında iletilir.
fn frame(hwnd: isize) -> Duration {
    use windows::Win32::Graphics::Gdi::*;
    let hz = unsafe {
        let mon = MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi as *mut _ as *mut MONITORINFO).as_bool()
            && EnumDisplaySettingsW(windows::core::PCWSTR(mi.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
        {
            dm.dmDisplayFrequency
        } else {
            0
        }
    };
    // 0 ve 1 "donanım varsayılanı" demek.
    if hz < 24 { TICK } else { Duration::from_secs_f64(1.0 / hz as f64).max(MIN_TICK) }
}

/// Çalan medyanın kimliği; çalmıyorsa `None`.
static WANT: Mutex<Option<String>> = Mutex::new(None);

/// Çalan medya uygulamasının kimliği: yalnızca çalarken ses dinlenir.
pub fn want(app: Option<String>) {
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = app;
}

fn wanted() -> Option<String> {
    WANT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub use bands::N as BANDS;

// Yedi bant × 8 bit + 1 bit tek `WPARAM`'a sığmalı.
const _: () = assert!(usize::BITS > BANDS as u32 * 8);

/// Bantlar (0..1) ve "ses gerçekten dinleniyor" bilgisini tek sayıya sığdırır.
pub fn pack(v: [f32; BANDS], live: bool) -> usize {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as usize;
    v.iter().enumerate().fold((live as usize) << (BANDS * 8), |acc, (i, &x)| acc | b(x) << (i * 8))
}

pub fn unpack(code: usize) -> ([f32; BANDS], bool) {
    (std::array::from_fn(|i| ((code >> (i * 8)) & 0xFF) as f32 / 255.0), code >> (BANDS * 8) & 1 == 1)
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
        let mut tick = frame(hwnd);
        let mut checked = Instant::now();
        let mut at = Instant::now();
        loop {
            std::thread::sleep(tick);
            let Some(app) = wanted() else {
                src = None;
                continue;
            };
            let check = checked.elapsed() >= CHECK_EVERY;
            if check {
                checked = Instant::now();
                tick = frame(hwnd);
            }
            if src.as_mut().is_some_and(|(a, s, _)| *a != app || (check && !s.refresh(&app))) {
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
                        let code = pack([0.0; BANDS], false);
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
