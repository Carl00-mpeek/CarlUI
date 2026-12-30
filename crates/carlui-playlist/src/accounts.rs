//! `playlist-accounts.json`: Google ve Apple bağlantıları. Sırlar DPAPI ile
//! şifrelidir, yalnızca bu Windows kullanıcısında çözülür. Spotify'ınki
//! `carlui-spotify`'dadır (ayarlardakiyle aynı bağlantı).

use carlui_core::paths;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Google {
    pub client_id: String,
    /// Şifreli istemci sırrı (Google masaüstü istemcilerinde de ister).
    pub secret: String,
    /// Şifreli yenileme anahtarı; boşsa bağlı değil.
    pub refresh: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Apple {
    pub team: String,
    pub key_id: String,
    /// Şifreli .p8 anahtarı.
    pub key: String,
    /// Şifreli Music-User-Token; boşsa bağlı değil.
    pub user: String,
    /// Ülke mağazası ("tr").
    pub store: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Accounts {
    pub google: Google,
    pub apple: Apple,
}

pub fn load() -> Accounts {
    std::fs::read(paths::data_dir().join("playlist-accounts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(a: &Accounts) -> bool {
    write(&paths::data_dir().join("playlist-accounts.json"), a)
}

/// Önce geçici dosyaya yazılır, sonra yerine taşınır.
pub fn write(path: &Path, v: &impl Serialize) -> bool {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = path.with_extension("json.tmp");
    let Ok(body) = serde_json::to_vec_pretty(v) else { return false };
    let ok = std::fs::write(&tmp, body).is_ok() && std::fs::rename(&tmp, path).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        warn!("{} yazılamadı", path.display());
    }
    ok
}
