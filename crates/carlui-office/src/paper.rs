//! Bu modül "tablo ve belge isteyene koyu kâğıtta görünsün" sorununu çözüyor.
//! Seçim `%LOCALAPPDATA%\CarlUI\office-dark-paper` dosyasında tutulur (varsa
//! açık). Yalnızca ekrandaki görünüş değişir; dosyadaki renkler olduğu gibi kalır.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

static DARK: AtomicBool = AtomicBool::new(false);
static LOAD: Once = Once::new();

fn file() -> std::path::PathBuf {
    carlui_core::paths::data_dir().join("office-dark-paper")
}

pub fn dark() -> bool {
    LOAD.call_once(|| DARK.store(file().exists(), Ordering::Relaxed));
    DARK.load(Ordering::Relaxed)
}

/// Koyu kâğıdı aç/kapat ve seçimi kaydet; yeni durumu döner.
pub fn toggle() -> bool {
    let on = !dark();
    DARK.store(on, Ordering::Relaxed);
    if on {
        let _ = std::fs::write(file(), b"1");
    } else {
        let _ = std::fs::remove_file(file());
    }
    on
}

/// Belge içeriğini çizer: renkler gerçek kalır, koyu kâğıt açıksa çevrilir.
pub fn scope<T>(f: impl FnOnce() -> T) -> T {
    carlui_ui::tone::night(dark(), f)
}
