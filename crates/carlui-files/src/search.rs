//! Genel arama: kökten başlayıp klasörleri gezer, adı sorguya uyan dosya ve
//! klasörleri parti parti bildirir. Büyük/küçük harf ve Türkçe karakterler
//! fark etmez ("cay" → "Çay.txt"); `*` ve `?` joker olarak kullanılabilir,
//! boşlukla ayrılan kelimelerin hepsi adda geçmelidir.

use crate::fsx::{self, Entry, ATTR_REPARSE};
use std::{
    os::windows::fs::MetadataExt,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// En çok bu kadar sonuç gösterilir.
pub const LIMIT: usize = 5000;

pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'ı' | 'İ' | 'I' => vec!['i'],
            'ş' | 'Ş' => vec!['s'],
            'ğ' | 'Ğ' => vec!['g'],
            'ü' | 'Ü' => vec!['u'],
            'ö' | 'Ö' => vec!['o'],
            'ç' | 'Ç' => vec!['c'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

pub struct Query {
    terms: Vec<String>,
    wild: Option<Vec<char>>,
}

impl Query {
    pub fn new(q: &str) -> Self {
        let f = fold(q.trim());
        if f.contains('*') || f.contains('?') {
            Self { terms: Vec::new(), wild: Some(f.chars().collect()) }
        } else {
            Self { terms: f.split_whitespace().map(str::to_string).collect(), wild: None }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && self.wild.is_none()
    }

    pub fn hit(&self, name: &str) -> bool {
        let n = fold(name);
        match &self.wild {
            Some(p) => wild(p, &n.chars().collect::<Vec<_>>()),
            None => self.terms.iter().all(|t| n.contains(t.as_str())),
        }
    }
}

/// `*` ve `?` eşleşmesi (geri izlemeli, doğrusal).
fn wild(p: &[char], s: &[char]) -> bool {
    let (mut i, mut j) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while j < s.len() {
        if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(st) = star {
            i = st + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

/// Gürültülü ya da çok büyük sistem klasörleri atlanır.
fn skip(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(n.as_str(), "$recycle.bin" | "system volume information" | "winsxs" | "$windows.~bt" | "$windows.~ws" | "$winreagent" | "node_modules" | ".git" | "__pycache__")
}

/// Her yerde: önce kullanıcı klasörü (sonuçlar en çok orada), sonra tüm sabit diskler.
pub fn everywhere() -> Vec<PathBuf> {
    let mut v = vec![fsx::home()];
    v.extend(fsx::drives().into_iter().filter(|d| d.drive == 3).map(|d| d.path));
    v
}

/// Arar; `emit(parti, bitti_mi)` sonuçları gönderir.
pub fn run(roots: Vec<PathBuf>, q: &Query, stop: Arc<AtomicBool>, mut emit: impl FnMut(Vec<Entry>, bool)) {
    let mut batch = Vec::new();
    let mut last = Instant::now();
    let mut found = 0usize;
    let mut done: Vec<String> = Vec::new();
    'roots: for root in roots {
        let key = root.to_string_lossy().to_lowercase();
        let key = key.trim_end_matches('\\').to_string();
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let dk = dir.to_string_lossy().to_lowercase();
            // Kullanıcı klasörü sürücü taramasında ikinci kez gezilmez.
            if done.contains(&dk) {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let Ok(m) = e.metadata() else { continue };
                let attr = m.file_attributes();
                let isdir = attr & 0x10 != 0;
                let name = e.file_name().to_string_lossy().into_owned();
                if q.hit(&name) {
                    batch.push(Entry { name: name.clone(), path: e.path(), dir: isdir, size: if isdir { 0 } else { m.file_size() }, mtime: m.last_write_time(), hidden: attr & 0x6 != 0, ..Default::default() });
                    found += 1;
                    if found >= LIMIT {
                        break 'roots;
                    }
                }
                if isdir && attr & ATTR_REPARSE == 0 && !skip(&name) {
                    stack.push(e.path());
                }
            }
            if !batch.is_empty() && (batch.len() >= 300 || last.elapsed() > Duration::from_millis(150)) {
                emit(std::mem::take(&mut batch), false);
                last = Instant::now();
            }
        }
        done.push(key);
    }
    emit(batch, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        let q = Query::new("cay");
        assert!(q.hit("Çay Tarifi.txt"));
        let q = Query::new("ISIK rapor");
        assert!(q.hit("ışık_raporu.docx"));
        assert!(!q.hit("ışık.docx"));
        let q = Query::new("*.pdf");
        assert!(q.hit("Fatura.PDF") && !q.hit("pdf.txt"));
        let q = Query::new("a?c*");
        assert!(q.hit("abc") && q.hit("aXcdef") && !q.hit("ac"));
        assert!(Query::new("   ").is_empty());
    }

    #[test]
    fn walk() {
        let d = std::env::temp_dir().join(format!("carlui-files-s-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bir/iki/node_modules")).unwrap();
        std::fs::write(d.join("bir/iki/Özet.md"), "").unwrap();
        std::fs::write(d.join("bir/iki/node_modules/ozet.js"), "").unwrap();
        let mut all = Vec::new();
        run(vec![d.clone()], &Query::new("ozet"), Arc::new(AtomicBool::new(false)), |v, _| all.extend(v));
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Özet.md");
        let _ = std::fs::remove_dir_all(&d);
    }
}
