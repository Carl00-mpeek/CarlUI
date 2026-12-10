//! Yan dosya (`<yarım dosya>.json`): duraklatılan ya da kopan parçalı
//! indirmenin nerede kaldığı. Yalnızca adres, boyut ve sürüm (ETag) aynıysa
//! ve yarım dosya beklenen boyuttaysa kullanılır; yoksa baştan inilir.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Side {
    pub url: String,
    pub total: u64,
    pub validator: String,
    /// (done, end) çiftleri: indirilmesi kalan aralıklar.
    pub segs: Vec<(u64, u64)>,
}

pub fn path_of(part: &Path) -> PathBuf {
    PathBuf::from(format!("{}.json", part.display()))
}

/// Atomik yazar: önce geçici dosya, sonra yeniden adlandırma.
pub fn save(part: &Path, s: &Side) {
    let p = path_of(part);
    let tmp = PathBuf::from(format!("{}.tmp", p.display()));
    if let Ok(text) = serde_json::to_string(s) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// Bu indirmeye uyan kayıt; uymuyorsa `None`.
pub fn load(part: &Path, total: u64, validator: &str) -> Option<Side> {
    let s: Side = serde_json::from_str(&std::fs::read_to_string(path_of(part)).ok()?).ok()?;
    let len = std::fs::metadata(part).ok()?.len();
    let fits = s.total == total && len == total && s.validator == validator && s.segs.iter().all(|&(d, e)| d <= e && e <= total);
    fits.then_some(s)
}

pub fn remove(part: &Path) {
    let _ = std::fs::remove_file(path_of(part));
}
