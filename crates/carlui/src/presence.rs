//! Görev Yöneticisi'nde tek grup: "CarlUI Bileşenleri".
//!
//! Windows 10 Görev Yöneticisi alt süreçleri yalnızca "uygulama" saydığı bir
//! sürecin altında gruplar. Uygulama sayılmak için görev çubuğuna girebilecek
//! türden (araç penceresi olmayan, sahipsiz) görünür bir pencere gerekir.
//! carlui.exe'nin diğer pencereleri araç penceresi olduğundan modüller (dock,
//! ada, tepsi…) arka plan işlemlerinde tek tek listeleniyordu.
//!
//! Bu pencere o koşulu sağlar ama kullanıcıya hiç görünmez: DWM ile gizlenir
//! (cloak), ekran dışında ve 1×1 boyuttadır. Bu tek başına yetmez: Alt+Tab,
//! kendi kendini gizleyen pencereyi boş bir kutu olarak gösterir. Onu listeden
//! `WS_EX_NOACTIVATE` çıkarır; `WS_EX_TOOLWINDOW` kullanılmaz, çünkü o zaman
//! pencere "uygulama" sayılmaz ve grup bozulur.
//! Görev Yöneticisi'nde grubu "Görevi sonlandır" ile kapatmak bu pencereye
//! WM_CLOSE gönderir; o da CarlUI'yi düzgünce kapatır (görev çubuğu geri gelir).

use carlui_core::warn;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

const CLASS: PCWSTR = w!("CarlUI.Presence");

/// Kapatma isteğinin iletileceği ana pencere.
static HOST: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                let host = HOST.load(std::sync::atomic::Ordering::SeqCst);
                if host != 0 {
                    let _ = PostMessageW(HWND(host as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Gizli uygulama penceresini oluşturur. `host` ana penceredir; aynı iş
/// parçacığında çağrılmalı (mesaj döngüsü onu da işler).
pub fn create(host: HWND) {
    HOST.store(host.0 as isize, std::sync::atomic::Ordering::SeqCst);
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: CLASS, ..Default::default() });
        // Grup başlığı exe açıklamasından ("CarlUI Bileşenleri") gelir; bu
        // başlık grubun içindeki ana süreç satırının adıdır. Koruyucu süreç
        // (carlui.exe --guard) penceresiz olduğundan açıklamayla listelenir.
        let title = w!("CarlUI");
        let hwnd = match CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE, CLASS, title, WS_POPUP, -32000, -32000, 1, 1, None, None, inst, None) {
            Ok(h) => h,
            Err(e) => {
                warn!("görev yöneticisi penceresi oluşturulamadı: {e}");
                return;
            }
        };
        // Görünür yapmadan önce gizle: ekranda bir kare bile belirmesin.
        let on: BOOL = TRUE;
        if let Err(e) = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &on as *const BOOL as *const _, std::mem::size_of::<BOOL>() as u32) {
            // Gizlenemezse görünür yapma: grup olmaz ama ekranda pencere de olmaz.
            warn!("görev yöneticisi penceresi gizlenemedi: {e}");
            let _ = DestroyWindow(hwnd);
            return;
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}
