//! Bu modül "kullanıcının seçtiği pencereyi aç ve öne getir" sorununu çözüyor.
//! Dock, ada ve arama aynı yolu kullanır.
//!
//! Küçültülmüş pencere önce büyür, sonra öne alınır. Daha küçükken öne geçerse
//! Discord'da Windows'un uyarı sesi çalar ve pencere takılarak açılır. Büyümenin
//! ne kadar süreceği bilgisayara göre değişir; süre tahmin edilmez, beklenir.
//!
//! Sahte tuş gönderilmez: son girdiyi (tıklama, Enter) zaten CarlUI aldığı için
//! Windows öne geçmeye izin verir.

use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
    System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::WindowsAndMessaging::*,
};

/// Son açma isteğinin sırası: yenisi gelince eskisi beklemeyi bırakır.
static LAST: AtomicU32 = AtomicU32::new(0);
const POLL: Duration = Duration::from_millis(10);
/// Bu sürede büyümeyen pencere yanıt vermiyordur. Zorlanmaz: geri yükleme isteği
/// kuyruğundadır, kendine gelince açılır.
const GIVE_UP: Duration = Duration::from_secs(10);

/// Pencereyi öne getirir, küçültülmüşse önce geri yükler. Beklemeden döner.
pub fn open(hwnd: HWND) {
    let turn = LAST.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    unsafe {
        if !IsIconic(hwnd).as_bool() {
            to_front(hwnd);
            return;
        }
        // Yönetici olarak çalışan pencereye geri yükleme isteğimiz ulaşmaz;
        // onu yalnızca Alt+Tab'ın yolu açar.
        if elevated(hwnd) {
            SwitchToThisWindow(hwnd, true);
            return;
        }
        // Büyürken kendisi öne geçebilsin.
        let _ = AllowSetForegroundWindow(pid_of(hwnd));
        let before = GetForegroundWindow().0 as isize;
        // Büyütülmüş (ekranı kaplayan) hâli de korur.
        let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        let raw = hwnd.0 as isize;
        std::thread::spawn(move || {
            let hwnd = HWND(raw as _);
            if wait_restored(hwnd, turn) && !user_moved_on(hwnd, HWND(before as _)) {
                to_front(hwnd);
            }
        });
    }
}

/// Pencere simge durumundan çıkana kadar bekler. Kapandıysa, yanıt vermiyorsa ya
/// da kullanıcı bu arada başka pencere açtıysa false.
fn wait_restored(hwnd: HWND, turn: u32) -> bool {
    let start = Instant::now();
    while start.elapsed() < GIVE_UP {
        std::thread::sleep(POLL);
        if LAST.load(Ordering::SeqCst) != turn || !unsafe { IsWindow(hwnd) }.as_bool() {
            return false;
        }
        if !unsafe { IsIconic(hwnd) }.as_bool() {
            return true;
        }
    }
    false
}

/// Beklerken öne, istenen uygulamanın dışında başka bir pencere mi geldi?
/// İstek kendi penceremizden (arama, ada) geldiyse sayılmaz: o kapanınca
/// Windows arkadakini kendiliğinden öne alır.
fn user_moved_on(hwnd: HWND, before: HWND) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    !fg.is_invalid() && fg != before && pid_of(before) != std::process::id() && pid_of(fg) != pid_of(hwnd)
}

/// Açık pencereyi öne alır. Açık bir iletişim kutusu varsa (giriş ekranı vb.) o öne gelir.
fn to_front(hwnd: HWND) {
    unsafe {
        let popup = GetLastActivePopup(hwnd);
        let target = if !popup.is_invalid() && IsWindowVisible(popup).as_bool() { popup } else { hwnd };
        if GetForegroundWindow() == target {
            return;
        }
        let _ = SetForegroundWindow(target);
        if GetForegroundWindow() != target {
            SwitchToThisWindow(target, true);
        }
    }
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// Pencerenin süreci yönetici yetkisiyle mi çalışıyor? Belirtecini okuyamıyorsak
/// (yönetici süreçlerinde normal kullanıcıya erişim verilmez) evet sayılır.
pub fn elevated(hwnd: HWND) -> bool {
    unsafe {
        let pid = pid_of(hwnd);
        if pid == 0 {
            return false;
        }
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut tok = HANDLE::default();
        let opened = OpenProcessToken(proc, TOKEN_QUERY, &mut tok).is_ok();
        let _ = CloseHandle(proc);
        if !opened {
            return true;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(tok, TokenElevation, Some(&mut e as *mut _ as _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
        let _ = CloseHandle(tok);
        ok && e.TokenIsElevated != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    fn pump(ms: u64) {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Elle: `cargo test -p carlui-core uc_pencere -- --ignored`. Aynı uygulamanın
    /// üç penceresi (kendi test pencerelerimiz, 2. ekranda) küçültülmüşken her
    /// biri ayrı ayrı öne gelip açılmalı.
    #[test]
    #[ignore]
    fn uc_pencere_kucultulmusken_acilir() {
        unsafe {
            let wins: Vec<HWND> = (0..3)
                .map(|i| CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("CarlUI test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 2000 + i * 260, 200, 240, 160, None, None, None, None).unwrap())
                .collect();
            pump(200);
            for &h in &wins {
                let _ = ShowWindow(h, SW_MINIMIZE);
            }
            pump(300);
            for (i, &h) in wins.iter().enumerate() {
                assert!(IsIconic(h).as_bool());
                open(h);
                pump(400);
                assert!(!IsIconic(h).as_bool(), "{i}. pencere açılmadı");
                assert_eq!(GetForegroundWindow(), h, "{i}. pencere öne gelmedi");
                let _ = ShowWindow(h, SW_MINIMIZE);
                pump(300);
            }
            for h in wins {
                let _ = DestroyWindow(h);
            }
        }
    }
}
