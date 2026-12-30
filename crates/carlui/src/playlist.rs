//! Playlist Aktarıcı'nın arka plan eşitlemesi. Açık eşleme varken aktarıcı
//! veri klasöründe `playlist-sync.on` dosyasını tutar ve her çalışmada
//! tazeler; dosya bir saatten eskiyse eşitlemeyi ayrı süreç olarak başlatırız.

use carlui_core::{info, paths, warn};
use std::{
    path::Path,
    time::{Duration, SystemTime},
};

/// Denetim aralığı.
pub const CHECK_MS: u32 = 5 * 60 * 1000;
const EVERY: Duration = Duration::from_secs(60 * 60);

fn due(flag: &Path, now: SystemTime) -> bool {
    match flag.metadata().and_then(|m| m.modified()) {
        // Saat geri alındıysa dosya gelecekte görünür: beklemeden çalıştır.
        Ok(t) => now.duration_since(t).map_or(true, |d| d >= EVERY),
        Err(_) => false,
    }
}

pub fn tick() {
    if !due(&paths::data_dir().join("playlist-sync.on"), SystemTime::now()) {
        return;
    }
    let exe = paths::sibling_exe("carlui-playlist.exe");
    if !exe.exists() {
        return;
    }
    match std::process::Command::new(&exe).arg("--sync").spawn() {
        Ok(_) => info!("çalma listesi eşitlemesi başlatıldı"),
        Err(e) => warn!("{} açılamadı: {e}", exe.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saatte_bir() {
        let f = std::env::temp_dir().join(format!("carlui-sync-{}", std::process::id()));
        assert!(!due(&f, SystemTime::now()));
        std::fs::write(&f, "").unwrap();
        assert!(!due(&f, SystemTime::now()));
        assert!(due(&f, SystemTime::now() + Duration::from_secs(3700)));
        let _ = std::fs::remove_file(f);
    }
}