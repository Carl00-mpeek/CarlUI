//! Windows'un sağ tık menüsünde yuvarlak seçim: menu.dll'i explorer.exe'ye
//! yükler, Gezgin yeniden başlarsa bir daha yükler. Köşelerden ayrıdır; burada
//! olan hiçbir hata köşeleri kapatmaz, menü yalnız eski hâlinde kalır.

use crate::{
    anticheat::{self, Guard},
    dwm::{self, Target},
};
use carlui_core::{dwm_corners as shared, info, warn};
use std::{path::Path, time::Duration};

/// Kanca yüklüyken Gezgin çökünce bırakılır; ayar yeniden açılana kadar denenmez.
const CRASHED: &str = "menu-crashed.txt";

#[derive(Default)]
pub struct Selection {
    shell: Option<Target>,
    off: bool,
}

impl Selection {
    pub fn new() -> Self {
        Self { shell: None, off: shared::dir().join(CRASHED).exists() }
    }

    /// İzleyicinin her turunda çağrılır; yapacak iş yoksa hemen döner.
    pub fn step(&mut self, dll: &Path, bytes: &[u8]) {
        if self.off {
            return;
        }
        if let Some(t) = &self.shell {
            let Some(exit) = t.exited(Duration::ZERO) else { return };
            self.shell = None;
            // Çökme kodları 0xC… ile başlar; Görev Yöneticisi'nden yeniden başlatma 1 bırakır.
            if exit >= 0x8000_0000 {
                warn!("Gezgin çöktü ({exit:#x}); yuvarlak seçim kapatıldı");
                self.off = true;
                let _ = std::fs::write(shared::dir().join(CRASHED), format!("{exit:#x}"));
                return;
            }
        }
        if anticheat::running() != Guard::None {
            return;
        }
        match self.load(dll, bytes) {
            Ok(()) => {}
            Err(e) => {
                warn!("sağ tık menüsünün seçimi değiştirilemedi: {e}");
                self.off = true;
            }
        }
    }

    fn load(&mut self, dll: &Path, bytes: &[u8]) -> Result<(), String> {
        if !std::fs::read(dll).is_ok_and(|d| d == bytes) {
            return Err(format!("{} beklenen dosya değil", dll.display()));
        }
        // Gezgin henüz açılmadıysa bir sonraki turda bakılır.
        let Some(t) = dwm::open_shell().map_err(|e| e.to_string())? else { return Ok(()) };
        match dwm::enable(&t, dll).map_err(|e| e.to_string())? {
            1 => {
                info!("sağ tık menüsünde yuvarlak seçim açık");
                self.shell = Some(t);
                Ok(())
            }
            c => Err(format!("kanca yanıtı {c}")),
        }
    }
}

/// Ayar yeniden açılırken önceki çökme unutulur.
pub fn forget_crash() {
    let _ = std::fs::remove_file(shared::dir().join(CRASHED));
}
