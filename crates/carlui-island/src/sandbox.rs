//! Geliştirici deneme adası (`CARLUI_SHOT_SANDBOX=1`): çalışan CarlUI'ye
//! dokunmadan yalnız ekran alıntısını denemek için ikinci bir ada açar.
//! Ortam değişkeni yoksa hiçbir davranışı değiştirmez.
//!
//! Deneme adası ayrı sınıf adı ve ayrı tek kopya kilidi kullanır; olay yoluna
//! bağlanmaz, kısayol almaz, hizmet başlatmaz, ada penceresini göstermez.
//! Panoya dokunmaz: resimler geçici klasördeki `carlui-deneme` içine yazılır.
//! Alıntı, pencereye `WM_APP + 60` gönderilerek açılır (wParam 1: metin seçme,
//! 2: klasördeki `duzenle.png` düzenlenir).

use carlui_core::config::{Config, ShotAction};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Deneme adası mı (süreç boyunca sabit).
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("CARLUI_SHOT_SANDBOX").is_ok_and(|v| v.trim() == "1"))
}

/// Ayarlar yalnız bellekte değişir; dosyaya yazılmaz.
pub fn tweak(cfg: &mut Config) {
    cfg.notify.enabled = false;
    cfg.shots.action = ShotAction::Save;
    cfg.shots.select_in_fullscreen = true;
}

/// Resimlerin yazıldığı klasör.
pub fn dir() -> PathBuf {
    let d = std::env::temp_dir().join("carlui-deneme");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Deneme ölçeği: klasördeki `olcek.txt` (ör. `1.5`) Windows'un ölçeğinin yerine geçer.
pub fn scale() -> Option<f32> {
    if !on() {
        return None;
    }
    std::fs::read_to_string(dir().join("olcek.txt")).ok()?.trim().parse().ok().filter(|s| (0.5..=4.0).contains(s))
}
