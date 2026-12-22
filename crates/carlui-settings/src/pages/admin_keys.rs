//! Bu modül "yönetici uygulaması öndeyken Win tuşu Windows'un Başlat'ını
//! açıyor" sorununun ayarı. Anahtar, dock'un küçük yönetici yardımcısının
//! görevini kurar/siler (`carlui-dock.exe --admin-keys-install/-uninstall`,
//! yönetici izniyle). Durum ayar dosyasında değil, yardımcının kendisinde:
//! çalışıyorsa açık görünür. İş arka planda yürür; pencere donmaz.

use crate::{ui::{Flow, P}, Act, App};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::InvalidateRect,
        System::Threading::{GetExitCodeProcess, OpenMutexW, WaitForSingleObject, SYNCHRONIZATION_SYNCHRONIZE},
        UI::{
            Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
};

static BUSY: AtomicBool = AtomicBool::new(false);
static NOTE: Mutex<Option<String>> = Mutex::new(None);

/// Yardımcı çalışıyor mu? Yönetici sürecin nesnesine yetkisiz süreç
/// erişemez; "erişim reddedildi" de var demektir.
fn running() -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\CarlUI.AdminKeys")) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

pub fn paint(_app: &App, p: &mut P, f: &mut Flow) {
    let on = running();
    let sub = if BUSY.load(Ordering::Relaxed) {
        t!("Bekleniyor… yönetici iznini onayla.", "Waiting… approve the admin prompt.").to_string()
    } else {
        NOTE.lock().ok().and_then(|n| n.clone()).unwrap_or_else(|| t!("Önerilir · bir kez yönetici izni ister", "Recommended · asks for admin rights once").to_string())
    };
    f.toggle_act(
        p,
        t!("Yönetici uygulamalarında da çalış", "Work over admin apps too"),
        t!(
            "Windows, yönetici olarak çalışan bir uygulama öndeyken tuşları CarlUI'ye göstermez. Win tuşu o zaman Windows'un Başlat'ını açar, bazı kısayollar çalışmaz. Bu ayar yalnızca Win tuşunu, Win+1…9 ve Win+V kısayollarını dinleyen küçük bir parçayı yönetici olarak başlatır; CarlUI'nin geri kalanı ve ondan açtığın uygulamalar yönetici olmaz.",
            "Windows hides keys from CarlUI while an app running as admin is in front. The Win key then opens the Windows Start menu and some shortcuts don't work. This starts only a small part that listens for the Win key, Win+1…9 and Win+V as admin; the rest of CarlUI and the apps you open from it stay normal."
        ),
        &sub,
        on,
        Act::AdminKeys(!on),
    );
}

/// Görevi kurar (`true`) ya da siler; arka planda, bitince yeniden çizer.
pub fn set(owner: HWND, on: bool) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let h = owner.0 as isize;
    let r = std::thread::Builder::new().name("admin-keys".into()).spawn(move || {
        let note = run(HWND(h as _), on);
        if let Ok(mut n) = NOTE.lock() {
            *n = note;
        }
        // Yardımcının kalkması / kapanması bir an sürer.
        std::thread::sleep(std::time::Duration::from_millis(600));
        BUSY.store(false, Ordering::SeqCst);
        unsafe {
            let _ = InvalidateRect(HWND(h as _), None, false);
        }
    });
    if r.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}

fn run(owner: HWND, on: bool) -> Option<String> {
    match elevate(owner, "carlui-dock.exe", if on { w!("--admin-keys-install") } else { w!("--admin-keys-uninstall") }) {
        Ok(0) => None,
        Ok(_) => Some(t!("Görev kaydedilemedi; dock-admin günlüğüne bak.", "Couldn't register the task; check the dock-admin log.").to_string()),
        Err(e) => Some(e),
    }
}

/// Yandaki `exe`yi yönetici izniyle çalıştırıp çıkış kodunu bekler.
pub(super) fn elevate(owner: HWND, exe: &str, args: PCWSTR) -> std::result::Result<u32, String> {
    let file = HSTRING::from(carlui_core::paths::sibling_exe(exe).as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: owner,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: args,
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(if e.code() == ERROR_CANCELLED.to_hresult() { t!("Yönetici izni verilmedi.", "Admin rights were declined.").to_string() } else { e.message().to_string() });
        }
        if info.hProcess.is_invalid() {
            return Ok(0);
        }
        WaitForSingleObject(info.hProcess, 60_000);
        let mut code = 0u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Ok(code)
    }
}
