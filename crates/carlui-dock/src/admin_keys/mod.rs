//! Bu modül "yönetici yetkisiyle çalışan bir pencere öndeyken Win tuşu
//! Windows'un Başlat'ını açıyor" sorununu çözüyor. Windows, yetkisiz bir
//! sürecin klavye kancasına yönetici pencerelerine giden tuşları göstermez;
//! dock'un kancası o sırada kördür. Burası dock'un küçük bir kopyası değil,
//! yalnızca bu boşluğu dolduran bir yardımcıdır: zamanlanmış görevle yönetici
//! olarak başlar (`carlui-dock.exe --admin-keys`), yalnızca öndeki pencere
//! yöneticiyken tek başına basılan Win'i, uygulama numaralarını (Win+1…9) ve
//! Win'li pano kısayolunu yakalayıp işi CarlUI'nin yetkisiz modüllerine iletir.
//! Başka hiçbir şey yapmaz; uygulama başlatmaz, ayar yazmaz.

mod hook;
pub mod task;
#[cfg(test)]
mod tests;

use carlui_core::{info, log, warn};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::Threading::{CreateEventW, CreateMutexW},
        UI::WindowsAndMessaging::*,
    },
};

/// Yardımcı çalışıyor mu (ayarlar penceresi aynı adla bakar: pages/admin_keys.rs).
pub const MUTEX: PCWSTR = w!("Local\\CarlUI.AdminKeys");
/// Kapatma isteği (görev silinirken).
pub const QUIT: PCWSTR = w!("Local\\CarlUI.AdminKeys.Quit");

/// Yardımcının ana döngüsü: kancayı kurar, kapatma isteğine kadar bekler.
pub fn run() {
    log::init("dock-admin");
    unsafe {
        let Ok(_m) = CreateMutexW(None, true, MUTEX) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let Ok(quit) = CreateEventW(None, true, false, QUIT) else { return };
        let Some(h) = hook::install() else {
            warn!("yönetici klavye kancası kurulamadı");
            return;
        };
        info!("yönetici klavye yardımcısı çalışıyor");
        let mut msg = MSG::default();
        loop {
            let r = windows::Win32::UI::WindowsAndMessaging::MsgWaitForMultipleObjects(Some(&[quit]), false, u32::MAX, QS_ALLINPUT);
            if r.0 == 0 {
                break;
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    let _ = UnhookWindowsHookEx(h);
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let _ = UnhookWindowsHookEx(h);
        let _ = CloseHandle(quit);
        info!("yönetici klavye yardımcısı kapandı");
    }
}
