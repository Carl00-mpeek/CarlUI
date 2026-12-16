//! Adadaki ses çubuğunun hatırladığı uygulama sesleri: `island-volumes.json`.
//! Her değişiklik (çubuktan, Spotify'ın kendisinden ya da Windows ses
//! karıştırıcısından) yüzde olarak kaydedilir. Bir uygulama yeniden çalmaya
//! başlayınca sesi farklıysa kaydedilen değere getirilir.
//!
//! Spotify (masaüstü ve Soloist) tek kayıttır ("spotify") ve Spotify'ın kendi
//! ses düzeyini tutar; Spotify bunu zaten kendisi hatırladığı için geri
//! yüklenmez, yalnızca kaydedilir.

use carlui_core::{paths, warn};
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};

static CACHE: Mutex<Option<BTreeMap<String, u8>>> = Mutex::new(None);

fn file() -> PathBuf {
    paths::data_dir().join("island-volumes.json")
}

/// Kayıt anahtarı: Spotify'ın her biçimi tek ad, diğerleri küçük harf kimlik.
pub fn key(app: &str) -> String {
    if crate::media::is_spotify(app) || app.eq_ignore_ascii_case(crate::media::SOLOIST_APP) {
        "spotify".into()
    } else {
        app.to_lowercase()
    }
}

fn pct(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 100.0).round() as u8
}

fn with<T>(f: impl FnOnce(&mut BTreeMap<String, u8>) -> T) -> T {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(|| {
        std::fs::read(file())
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.as_object().cloned())
            .map(|o| o.into_iter().filter_map(|(k, v)| Some((k, u8::try_from(v.as_u64()?).ok().filter(|p| *p <= 100)?))).collect())
            .unwrap_or_default()
    });
    f(map)
}

fn write(map: &BTreeMap<String, u8>) {
    let path = file();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = path.with_extension("json.tmp");
    let Ok(body) = serde_json::to_vec_pretty(map) else { return };
    if !(std::fs::write(&tmp, body).is_ok() && std::fs::rename(&tmp, &path).is_ok()) {
        let _ = std::fs::remove_file(&tmp);
        warn!("island-volumes.json yazılamadı");
    }
}

/// Kaydedilmiş ses (0–1).
pub fn get(app: &str) -> Option<f32> {
    if app.is_empty() {
        return None;
    }
    let k = key(app);
    with(|m| m.get(&k).map(|p| *p as f32 / 100.0))
}

/// Sesi kaydeder; öncekiyle aynıysa diske yazmaz.
pub fn save(app: &str, v: f32) {
    if app.is_empty() {
        return;
    }
    let (k, p) = (key(app), pct(v));
    with(|m| {
        if m.get(&k) != Some(&p) {
            m.insert(k, p);
            write(m);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotify_tek_kayit() {
        assert_eq!(key("Spotify.exe"), "spotify");
        assert_eq!(key("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "spotify");
        assert_eq!(key("soloist.exe"), "spotify");
        assert_eq!(key("Chrome"), "chrome");
        assert_eq!((pct(0.424), pct(1.5), pct(-1.0)), (42, 100, 0));
    }
}
