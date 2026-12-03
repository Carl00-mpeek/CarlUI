//! Genel arama: kökten başlayıp klasörleri gezer, adı sorguya uyan dosya ve
//! klasörleri parti parti bildirir. Büyük/küçük harf ve Türkçe karakterler
//! fark etmez ("cay" → "Çay.txt"); `*` ve `?` joker olarak kullanılabilir,
//! boşlukla ayrılan kelimelerin hepsi adda geçmelidir.

use crate::fsx::{self, Entry, ATTR_REPARSE};
use std::{
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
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

    /// İçerik araması yalnızca kelimeyle yapılır (jokerle değil).
    pub fn words(&self) -> bool {
        !self.terms.is_empty()
    }

    /// Dosyanın metninde bütün kelimeler geçiyor mu.
    pub fn inside(&self, path: &Path, size: u64) -> bool {
        if !self.words() || size == 0 {
            return false;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let text = if text_ext(&ext) && size <= MAX_TEXT {
            std::fs::read(path).ok().map(|b| decode(&b))
        } else if office_ext(&ext) && size <= MAX_TEXT * 4 {
            office_text(path)
        } else {
            None
        };
        text.is_some_and(|t| {
            let t = fold(&t);
            self.terms.iter().all(|w| t.contains(w.as_str()))
        })
    }

    pub fn hit(&self, name: &str) -> bool {
        let n = fold(name);
        match &self.wild {
            Some(p) => wild(p, &n.chars().collect::<Vec<_>>()),
            None => self.terms.iter().all(|t| n.contains(t.as_str())),
        }
    }
}

/// İçinde aranan metin dosyası en çok bu boyutta olur.
const MAX_TEXT: u64 = 8 << 20;

fn text_ext(e: &str) -> bool {
    matches!(
        e,
        "txt" | "md" | "log" | "csv" | "tsv" | "json" | "xml" | "html" | "htm" | "css" | "js" | "ts" | "tsx" | "jsx" | "rs" | "py" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "kt" | "go" | "php" | "rb" | "lua" | "sh" | "ps1" | "psm1" | "bat" | "cmd" | "ini" | "cfg" | "conf" | "toml" | "yaml" | "yml" | "sql" | "srt" | "rtf" | "tex" | "vue" | "svelte" | "nfo" | "reg"
    )
}

fn office_ext(e: &str) -> bool {
    matches!(e, "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp")
}

/// UTF-16 (BOM'lu) ya da UTF-8; bozuk baytlar yer tutucuya döner.
fn decode(b: &[u8]) -> String {
    let utf16 = |be: bool| {
        let v: Vec<u16> = b[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&v)
    };
    match b {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

/// Office belgesinin (zip içindeki XML) düz metni. Her parça sınırlı
/// okunur: bozuk ya da şişirilmiş arşiv belleği dolduramaz.
fn office_text(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let mut out = String::new();
    let mut budget = MAX_TEXT * 2;
    for i in 0..z.len().min(400) {
        let Ok(f) = z.by_index(i) else { continue };
        let Ok(n) = f.name().map(|s| s.to_ascii_lowercase()) else { continue };
        let want = n == "word/document.xml" || n == "xl/sharedstrings.xml" || (n.starts_with("ppt/slides/slide") && n.ends_with(".xml")) || n == "content.xml";
        if !want || budget == 0 {
            continue;
        }
        let mut s = String::new();
        let _ = f.take(budget).read_to_string(&mut s);
        budget = budget.saturating_sub(s.len() as u64);
        // Etiketler atılır; paragraf sonları boşluk olur.
        let mut tag = false;
        for c in s.chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                _ if !tag => out.push(c),
                _ => {}
            }
        }
        out.push(' ');
    }
    Some(out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'"))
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

/// Arar; `emit(parti, bitti_mi)` sonuçları gönderir. İlk `content` kökte
/// adı uymayan dosyaların içine de bakılır (AppData gibi uygulama
/// klasörleri hariç).
pub fn run(roots: Vec<PathBuf>, q: &Query, content: usize, stop: Arc<AtomicBool>, mut emit: impl FnMut(Vec<Entry>, bool)) {
    let mut batch = Vec::new();
    let mut last = Instant::now();
    let mut found = 0usize;
    let mut done: Vec<String> = Vec::new();
    'roots: for (ri, root) in roots.into_iter().enumerate() {
        let look_inside = ri < content && q.words();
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
                let by_name = q.hit(&name);
                let by_text = !by_name && look_inside && !isdir && attr & ATTR_REPARSE == 0 && q.inside(&e.path(), m.file_size());
                if by_name || by_text {
                    batch.push(Entry { name: name.clone(), path: e.path(), dir: isdir, size: if isdir { 0 } else { m.file_size() }, mtime: m.last_write_time(), hidden: attr & 0x6 != 0, inside: by_text, ..Default::default() });
                    found += 1;
                    if found >= LIMIT {
                        break 'roots;
                    }
                }
                if isdir && attr & ATTR_REPARSE == 0 && !skip(&name) && !(look_inside && name.eq_ignore_ascii_case("AppData")) {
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
        run(vec![d.clone()], &Query::new("ozet"), 0, Arc::new(AtomicBool::new(false)), |v, _| all.extend(v));
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Özet.md");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod inside_tests {
    use super::*;

    #[test]
    fn contents() {
        let d = std::env::temp_dir().join(format!("carlui-files-c-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("AppData")).unwrap();
        std::fs::write(d.join("not.txt"), "Toplantı ÇARŞAMBA günü").unwrap();
        let mut u16 = vec![0xFF, 0xFE];
        u16.extend("bütçe çarşamba".encode_utf16().flat_map(|c| c.to_le_bytes()));
        std::fs::write(d.join("geniş.txt"), u16).unwrap();
        std::fs::write(d.join("resim.png"), "carsamba").unwrap();
        std::fs::write(d.join("AppData/x.txt"), "carsamba").unwrap();
        let mut all = Vec::new();
        run(vec![d.clone()], &Query::new("carsamba"), 1, Arc::new(AtomicBool::new(false)), |v, _| all.extend(v));
        let mut names: Vec<_> = all.iter().filter(|e| e.inside).map(|e| e.name.clone()).collect();
        names.sort();
        assert_eq!(names, ["geniş.txt", "not.txt"]);
        // İçerik araması kapalıyken yalnızca ad.
        let mut none = Vec::new();
        run(vec![d.clone()], &Query::new("carsamba"), 0, Arc::new(AtomicBool::new(false)), |v, _| none.extend(v));
        assert!(none.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
