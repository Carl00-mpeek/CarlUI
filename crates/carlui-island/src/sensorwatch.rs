//! Bu modül "PawnIO CarlUI'den sonra kurulunca CPU sıcaklığı neden gelmiyor?"
//! sorununu çözüyor. Okuyucu görevini kurucu kaydeder; o an PawnIO yoksa bir
//! daha kaydeden olmaz. Burada dakikada bir bakılır: sürücü kurulu, işlemci
//! destekli ama okuyucu çalışmıyorsa adada bir kez bildirim çıkar; tıklanınca
//! Ayarlar'ın CPU sıcaklığı satırı açılır (Kur düğmesi orada).
//!
//! Bildirim bir kez gösterilir (işaret dosyası); okuyucu bir kez çalışınca
//! işaret silinir, sonra yeniden bozulursa yine haber verilir.

use crate::notify::Note;
use carlui_sys::temp;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};

/// Açılışta görev biraz geç başlayabilir; ilk bakıştan önce beklenir.
const FIRST: Duration = Duration::from_secs(45);
const EVERY: Duration = Duration::from_secs(60);
/// Bu kadar bakış üst üste okuyucu yoksa haber verilir (geçici kopmalar sayılmaz).
const NEED: u8 = 2;

fn marker() -> PathBuf {
    carlui_core::paths::data_dir().join("sensors-hint-shown")
}

/// Bir bakışın sonucu: bildirim gerekiyor mu? `misses` üst üste kaç kez okuyucu yoktu.
fn step(live: bool, ready: bool, shown: bool, misses: &mut u8) -> bool {
    if live || !ready {
        *misses = 0;
        return false;
    }
    *misses = misses.saturating_add(1);
    *misses == NEED && !shown
}

pub fn start(hwnd: isize, msg: u32, notes: Arc<Mutex<VecDeque<Note>>>) {
    let _ = std::thread::Builder::new().name("sensorwatch".into()).spawn(move || {
        std::thread::sleep(FIRST);
        let mut misses = 0u8;
        loop {
            let live = temp::reader_live();
            if live {
                let _ = std::fs::remove_file(marker());
            }
            let ready = !live && temp::supported() && temp::driver_installed();
            if step(live, ready, marker().exists(), &mut misses) {
                carlui_core::info!("PawnIO kurulu ama sıcaklık okuyucusu çalışmıyor; bildirim");
                let _ = std::fs::write(marker(), b"1");
                let n = Note {
                    app: "CarlUI".into(),
                    title: t!("CPU sıcaklığı açılabilir", "CPU temperature can be turned on").into(),
                    body: t!("PawnIO kurulu ama okuyucu çalışmıyor · kurmak için tıkla", "PawnIO is installed but the reader isn't running · click to set it up").into(),
                    settings: Some("sensors".into()),
                    ..Default::default()
                };
                if let Ok(mut q) = notes.lock() {
                    q.push_back(n);
                }
                unsafe {
                    let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0));
                }
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Ayarlar'ı belirli bir sayfada açar (yalnızca küçük harf ve tire).
pub fn open_settings(page: &str) {
    if page.is_empty() || page.len() > 24 || !page.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
        return;
    }
    let exe = carlui_core::paths::sibling_exe("carlui-settings.exe");
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows::Win32::UI::WindowsAndMessaging::ASFW_ANY);
    }
    if let Err(e) = std::process::Command::new(exe).args(["--page", page]).spawn() {
        carlui_core::warn!("ayarlar açılamadı: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_once_after_two_misses() {
        let mut m = 0;
        assert!(!step(false, true, false, &mut m));
        assert!(step(false, true, false, &mut m));
        assert!(!step(false, true, false, &mut m), "bir kez");
        // Okuyucu gelince sayaç sıfırlanır.
        assert!(!step(true, false, false, &mut m));
        assert_eq!(m, 0);
        // Daha önce gösterildiyse yeniden çıkmaz.
        let mut m = 0;
        step(false, true, true, &mut m);
        assert!(!step(false, true, true, &mut m));
        // Sürücü yoksa hiç çıkmaz.
        let mut m = 0;
        for _ in 0..5 {
            assert!(!step(false, false, false, &mut m));
        }
    }
}
