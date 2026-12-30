//! YouTube'da şarkı arama. Hesapsız uç çok sık istekte ağı bir süre engeller
//! (403, "automated queries"). Bu yüzden aramalar tek tek ve aralıklı yapılır,
//! bulunanlar `playlist-found.json`'da saklanır. Engel gelince o uca bir süre
//! hiç gidilmez; hesap bağlıysa resmî arama kullanılır (günde 100 arama).

use crate::{accounts, google, model::Track, net::Stop, sync::now, youtube};
use carlui_core::paths;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Hesapsız iki arama arası en az süre.
const GAP: Duration = Duration::from_millis(1000);
/// Engelden sonra hesapsız uca gidilmeyen süre (saniye).
const REST: u64 = 60 * 60;
/// Şarkı başına saklanan aday ve en çok şarkı.
const KEEP: usize = 5;
const MAX: usize = 3000;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memo {
    /// Hesapsız arama bu ana kadar kapalı (Unix saniyesi).
    rest_until: u64,
    found: BTreeMap<String, Vec<Track>>,
}

impl Memo {
    fn resting(&self, now: u64) -> bool {
        // Saat geri alındıysa sonsuza kadar kapalı kalmasın.
        self.rest_until > now && self.rest_until - now <= REST
    }

    fn keep(&mut self, query: &str, tracks: &[Track]) {
        if self.found.len() >= MAX {
            self.found.clear();
        }
        self.found.insert(query.into(), tracks.iter().take(KEEP).cloned().collect());
    }
}

struct State {
    memo: Memo,
    last: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn file() -> PathBuf {
    paths::data_dir().join("playlist-found.json")
}

/// Sorgunun adayları. Kilit arama boyunca tutulur: istekler üst üste binmez.
pub fn search(query: &str) -> Result<Vec<Track>, Stop> {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(|| State { memo: std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(), last: None });
    if let Some(t) = s.memo.found.get(query) {
        return Ok(t.clone());
    }
    let mut r = Err(Stop::Blocked);
    if !s.memo.resting(now()) {
        if let Some(wait) = s.last.and_then(|l| GAP.checked_sub(l.elapsed())) {
            std::thread::sleep(wait);
        }
        r = youtube::search(query);
        s.last = Some(Instant::now());
        if r == Err(Stop::Blocked) {
            warn!("YouTube aramayı geçici olarak engelledi");
            s.memo.rest_until = now() + REST;
            accounts::write(&file(), &s.memo);
        }
    }
    if r == Err(Stop::Blocked) && google::connected() {
        r = google::search(query);
    }
    if let Ok(t) = &r {
        if !t.is_empty() {
            s.memo.keep(query, t);
            accounts::write(&file(), &s.memo);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dinlenme_ve_saklama() {
        let mut m = Memo { rest_until: 1000 + REST, ..Default::default() };
        assert!(m.resting(1000) && !m.resting(1000 + REST) && !m.resting(10));
        let t: Vec<Track> = (0..9).map(|i| Track { id: i.to_string(), ..Default::default() }).collect();
        m.keep("a", &t);
        assert_eq!(m.found["a"].len(), KEEP);
    }
}
