//! Yardımcının zamanlanmış görevi: oturum açılışında, en yüksek yetkiyle.
//! Kurmak da silmek de yönetici izni ister (ayarlar `runas` ile çağırır).

use carlui_core::info;
use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
use windows::Win32::{
    Foundation::CloseHandle,
    System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE},
};

pub const TASK: &str = "CarlUI Admin Keys";
const NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> bool {
    let root = std::env::var_os("SystemRoot").filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
    let exe = PathBuf::from(root).join("System32").join("schtasks.exe");
    Command::new(exe).args(args).creation_flags(NO_WINDOW).status().map(|s| s.success()).unwrap_or(false)
}

/// Görevin çalıştıracağı komut.
pub fn command(exe: &str) -> String {
    format!("\"{exe}\" --admin-keys")
}

/// Görevi kaydeder ve hemen başlatır.
pub fn install() -> bool {
    let exe = std::env::current_exe().unwrap_or_default().display().to_string();
    let ok = schtasks(&["/Create", "/F", "/TN", TASK, "/TR", &command(&exe), "/SC", "ONLOGON", "/RL", "HIGHEST", "/IT"]);
    info!("yönetici tuş görevi kaydı: {ok}");
    if ok {
        schtasks(&["/Run", "/TN", TASK]);
    }
    ok
}

/// Çalışan yardımcıyı kapatır ve görevi siler.
pub fn uninstall() -> bool {
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, super::QUIT) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
    schtasks(&["/End", "/TN", TASK]);
    let ok = schtasks(&["/Delete", "/F", "/TN", TASK]);
    info!("yönetici tuş görevi silindi: {ok}");
    ok
}
