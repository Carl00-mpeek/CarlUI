//! İndirme listesi ve geçmişi: `veri klasörü\downloads.json`. Ada yazar,
//! İndirmeler uygulaması okur. Çerezler (istek başlıkları) diske yazılmaz.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Geçmişte tutulan en çok kayıt.
pub const KEEP: usize = 500;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl State {
    pub fn live(self) -> bool {
        matches!(self, State::Running | State::Paused)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Item {
    pub id: u64,
    pub name: String,
    pub url: String,
    /// Bitmiş dosyanın ya da inecek dosyanın yolu (boşsa henüz bilinmiyor).
    pub path: String,
    pub total: u64,
    pub got: u64,
    pub speed: f64,
    pub conns: u32,
    pub state: State,
    /// Eklenme zamanı (Unix saniyesi).
    pub added: u64,
    pub error: String,
}

pub fn file() -> PathBuf {
    carlui_core::paths::data_dir().join("downloads.json")
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn load() -> Vec<Item> {
    std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Atomik yazar; en yeni `KEEP` kayıt tutulur (sürenler hiç atılmaz).
pub fn save(items: &[Item]) {
    let items = trim(items);
    let p = file();
    let tmp = p.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string(&items) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// Sırayı korur; fazlaysa en eski bitmiş kayıtlar atılır.
pub fn trim(items: &[Item]) -> Vec<Item> {
    let extra = items.len().saturating_sub(KEEP);
    let mut drop = extra;
    let mut out = Vec::with_capacity(items.len() - extra.min(items.len()));
    // Liste eskiden yeniye: baştan, bitmişleri atarak.
    for it in items {
        if drop > 0 && !it.state.live() {
            drop -= 1;
            continue;
        }
        out.push(it.clone());
    }
    out
}
