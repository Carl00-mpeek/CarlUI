//! Bu modül "pencere her açılışta ortada ve ilk boyutunda geliyor" sorununu
//! çözüyor: uygulama pencerelerinin yeri, boyutu ve ekranı kaplaması
//! kapanırken (ve taşıma bitince) yazılır, sonraki açılışta geri verilir.
//! Pencerenin kaldığı ekran artık yoksa ana ekranda, sığacak boyutta açılır.
//!
//! Kayıt pencere başına ayrı dosyadır (`%LOCALAPPDATA%\CarlUI\windows`);
//! ayrı süreçler birbirinin kaydını ezmez.

use std::path::PathBuf;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::GetDpiForWindow, Shell::*, WindowsAndMessaging::*},
    },
};

const ID: usize = 0x504C_4143;
/// Başlıktan tutulabilmesi için ekranda kalması gereken en az genişlik.
const GRAB: i32 = 120;
/// Üst üste binen ikinci pencerenin kayma payı.
const STEP: i32 = 32;

/// Ekran koordinatında (fiziksel piksel) pencere yeri.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    max: bool,
    dpi: i32,
}

impl Place {
    fn text(&self) -> String {
        format!("{} {} {} {} {} {}", self.x, self.y, self.w, self.h, i32::from(self.max), self.dpi)
    }

    fn parse(s: &str) -> Option<Self> {
        let n: Vec<i32> = s.split_whitespace().map(|v| v.parse().ok()).collect::<Option<_>>()?;
        let [x, y, w, h, max, dpi] = n[..] else { return None };
        let sane = |v: i32| (-100_000..=100_000).contains(&v);
        (sane(x) && sane(y) && (50..=100_000).contains(&w) && (50..=100_000).contains(&h) && (48..=960).contains(&dpi)).then_some(Self { x, y, w, h, max: max != 0, dpi })
    }
}

/// Başlık bu çalışma alanlarından birinde tutulabiliyorsa yer aynen kalır;
/// yoksa (ekran çıkarılmış) `main`in ortasına, ona sığacak boyutta alınır.
fn fit(p: Place, areas: &[RECT], main: RECT) -> Place {
    let seen = areas.iter().any(|a| p.y >= a.top - 8 && p.y <= a.bottom - 40 && (p.x + p.w).min(a.right) - p.x.max(a.left) >= GRAB.min(p.w));
    if seen {
        return p;
    }
    let (aw, ah) = (main.right - main.left, main.bottom - main.top);
    let (w, h) = (p.w.min(aw), p.h.min(ah));
    Place { x: main.left + (aw - w) / 2, y: main.top + (ah - h) / 2, w, h, ..p }
}

fn file(key: &str) -> PathBuf {
    carlui_core::paths::data_dir().join("windows").join(format!("{key}.txt"))
}

unsafe fn monitor_info(m: HMONITOR) -> Option<MONITORINFO> {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    GetMonitorInfoW(m, &mut mi).as_bool().then_some(mi)
}

unsafe extern "system" fn add_monitor(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
    if let Some(mi) = monitor_info(m) {
        (*(lp.0 as *mut Vec<MONITORINFO>)).push(mi);
    }
    TRUE
}

unsafe fn current(hwnd: HWND) -> Option<Place> {
    // Tam ekran (çerçevesiz) kipin boyutu pencerenin kendi boyutu değildir.
    if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0 {
        return None;
    }
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    GetWindowPlacement(hwnd, &mut wp).ok()?;
    let small = IsIconic(hwnd).as_bool();
    let max = IsZoomed(hwnd).as_bool() || (small && wp.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0);
    let mut r = wp.rcNormalPosition;
    if max || small {
        // Bu alan ekran değil çalışma alanı koordinatındadır.
        if let Some(mi) = monitor_info(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)) {
            let _ = OffsetRect(&mut r, mi.rcWork.left - mi.rcMonitor.left, mi.rcWork.top - mi.rcMonitor.top);
        }
    } else {
        // Kenara yaslanmış pencerede asıl boyut buradadır.
        GetWindowRect(hwnd, &mut r).ok()?;
    }
    Some(Place { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, max, dpi: GetDpiForWindow(hwnd).max(96) as i32 })
}

unsafe fn save(hwnd: HWND, key: &str) {
    let Some(p) = current(hwnd) else { return };
    let f = file(key);
    let text = p.text();
    if std::fs::read_to_string(&f).is_ok_and(|old| old == text) {
        return;
    }
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = std::fs::write(&f, text) {
        carlui_core::warn!("pencere yeri yazılamadı ({key}): {e}");
    }
}

unsafe extern "system" fn watch(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, data: usize) -> LRESULT {
    let key = &*(data as *const String);
    match msg {
        WM_DESTROY | WM_EXITSIZEMOVE => save(hwnd, key),
        WM_ENDSESSION if wp.0 != 0 => save(hwnd, key),
        // Tam ekrana geçmeden hemen önceki yer; tam ekrandayken kapanırsa bu kalır.
        WM_STYLECHANGING if wp.0 as i32 == GWL_STYLE.0 => {
            if (*(lp.0 as *const STYLESTRUCT)).styleNew & WS_CAPTION.0 != WS_CAPTION.0 {
                save(hwnd, key);
            }
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(watch), ID);
            let r = DefSubclassProc(hwnd, msg, wp, lp);
            drop(Box::from_raw(data as *mut String));
            return r;
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

/// Aynı uygulamanın görünen başka bir penceresi tam bu noktada mı?
unsafe fn taken(hwnd: HWND, x: i32, y: i32) -> bool {
    let mut class = [0u16; 128];
    if GetClassNameW(hwnd, &mut class) == 0 {
        return false;
    }
    let mut h = HWND::default();
    while let Ok(next) = FindWindowExW(None, h, PCWSTR(class.as_ptr()), None) {
        if next.is_invalid() {
            break;
        }
        h = next;
        let mut r = RECT::default();
        if h != hwnd && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && (r.left, r.top) == (x, y) {
            return true;
        }
    }
    false
}

/// Henüz gösterilmemiş pencereye son yerini verir ve bundan sonrasını izler.
/// `sizable` değilse yalnızca konum geri gelir. Dönen komutla gösterilir.
pub fn restore(hwnd: HWND, key: &str, sizable: bool) -> SHOW_WINDOW_CMD {
    unsafe {
        let saved = std::fs::read_to_string(file(key)).ok().and_then(|s| Place::parse(&s));
        let mut cmd = SW_SHOW;
        if let Some(mut p) = saved {
            if !sizable {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                (p.w, p.h, p.max) = (r.right - r.left, r.bottom - r.top, false);
                p.dpi = GetDpiForWindow(hwnd).max(96) as i32;
            }
            let mut all: Vec<MONITORINFO> = Vec::new();
            let _ = EnumDisplayMonitors(None, None, Some(add_monitor), LPARAM(&mut all as *mut _ as isize));
            let areas: Vec<RECT> = all.iter().map(|m| m.rcWork).collect();
            // MONITORINFOF_PRIMARY = 1
            if let Some(main) = all.iter().find(|m| m.dwFlags & 1 != 0).or(all.first()).map(|m| m.rcWork) {
                p = fit(p, &areas, main);
                for _ in 0..8 {
                    if !taken(hwnd, p.x, p.y) {
                        break;
                    }
                    (p.x, p.y) = (p.x + STEP, p.y + STEP);
                }
                p = fit(p, &areas, main);
                let put = |w, h| {
                    let _ = SetWindowPos(hwnd, None, p.x, p.y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                };
                put(p.w, p.h);
                // Ekranın ölçeği kayıttakinden farklıysa boyut ona çevrilir;
                // ikinci yerleştirme DPI değişiminin önerdiği boyutu da ezer.
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                put(p.w * dpi / p.dpi, p.h * dpi / p.dpi);
                if p.max {
                    cmd = SW_SHOWMAXIMIZED;
                }
            }
        }
        let data = Box::into_raw(Box::new(key.to_string()));
        if !SetWindowSubclass(hwnd, Some(watch), ID, data as usize).as_bool() {
            drop(Box::from_raw(data));
        }
        cmd
    }
}

/// Zaten açık pencereyi öne alır. Yalnızca simge durumundaysa geri yüklenir;
/// ekranı kaplayan pencere küçülmez.
pub fn reveal(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
    const SECOND: RECT = RECT { left: 1920, top: 0, right: 4480, bottom: 1400 };

    fn at(x: i32, y: i32, w: i32, h: i32) -> Place {
        Place { x, y, w, h, max: false, dpi: 96 }
    }

    #[test]
    fn text_round_trips_and_rejects_junk() {
        let p = Place { max: true, ..at(-1500, 20, 900, 700) };
        assert_eq!(Place::parse(&p.text()), Some(p));
        for bad in ["", "1 2 3", "a b c d e f", "0 0 0 0 0 96", "0 0 900 700 0 0"] {
            assert_eq!(Place::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn stays_where_it_was_while_the_screen_exists() {
        for p in [at(100, 100, 900, 700), at(-7, 0, 974, 1047), at(2200, 50, 1240, 760), at(1500, 50, 1240, 760)] {
            assert_eq!(fit(p, &[MAIN, SECOND], MAIN), p);
        }
    }

    #[test]
    fn missing_second_screen_moves_to_main_and_fits() {
        assert_eq!(fit(at(2200, 50, 1240, 760), &[MAIN], MAIN), at(340, 140, 1240, 760));
        assert_eq!(fit(at(1920, 0, 2560, 1400), &[MAIN], MAIN), at(0, 0, 1920, 1040));
        // Kaplama bilgisi korunur: ana ekranı kaplayarak açılır.
        assert!(fit(Place { max: true, ..at(2200, 50, 1240, 760) }, &[MAIN], MAIN).max);
        // Başlığı ekranın altında ya da üstünde kalan pencere de kurtarılır.
        assert_eq!(fit(at(100, 1100, 800, 600), &[MAIN], MAIN), at(560, 220, 800, 600));
        assert_eq!(fit(at(100, -900, 800, 600), &[MAIN], MAIN), at(560, 220, 800, 600));
    }
}
