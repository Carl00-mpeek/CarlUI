//! Bu modül "dosya adıyla arama, ama her tuşta diski taramadan" sorununu
//! çözüyor: kullanıcı klasörlerinin (Masaüstü, Belgeler, İndirilenler,
//! Resimler, Videolar, Müzik, OneDrive) dosya adları başlatıcı ilk açıldığında
//! arka planda bir kez listelenir. Sonraki aramalar bu bellek içi listede
//! yapılır. Liste 5 dakikadan eskiyse bir sonraki açılışta tazelenir.
//! Gizli/sistem klasörleri, `node_modules`, `.git` gibi kalabalık klasörler atlanır.

use carlui_core::info;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Üst klasörü olmayan (kök) öğe.
const ROOT: u32 = u32::MAX;

/// Adlar `List::text` içinde arka arkaya durur: `at..at+name` asıl ad,
/// hemen ardından `key` bayt arama için normalleştirilmiş ad.
struct Entry {
    at: u32,
    parent: u32,
    name: u16,
    key: u16,
    dir: bool,
}

/// Dosya listesi. Her öğe yalnızca kendi adını ve üst klasörünün sırasını
/// tutar; tam yol istenince kurulur. Tam yolu her öğede ayrı saklamak çok
/// dosyalı bilgisayarlarda listeyi onlarca MB yapıyordu.
#[derive(Default)]
struct List {
    text: Vec<u8>,
    items: Vec<Entry>,
}

impl List {
    /// Öğeyi ekler, sırasını döndürür. Sığmayacak kadar uzun ad atlanır.
    fn push(&mut self, name: &OsStr, parent: u32, dir: bool) -> Option<u32> {
        let key = crate::search::norm(&name.to_string_lossy());
        let raw = name.as_encoded_bytes();
        let e = Entry { at: u32::try_from(self.text.len()).ok()?, parent, name: u16::try_from(raw.len()).ok()?, key: u16::try_from(key.len()).ok()?, dir };
        self.text.extend_from_slice(raw);
        self.text.extend_from_slice(key.as_bytes());
        self.items.push(e);
        Some(self.items.len() as u32 - 1)
    }

    fn bytes(&self) -> usize {
        self.text.capacity() + self.items.capacity() * std::mem::size_of::<Entry>()
    }

    fn key(&self, e: &Entry) -> &str {
        let a = e.at as usize + e.name as usize;
        std::str::from_utf8(&self.text[a..a + e.key as usize]).unwrap_or("")
    }

    /// Tam yolun uzunluğu; yolu kurmadan sıralamak için.
    fn path_len(&self, e: &Entry) -> usize {
        let mut n = e.name as usize;
        let mut p = e.parent;
        while p != ROOT {
            let up = &self.items[p as usize];
            n += up.name as usize + 1;
            p = up.parent;
        }
        n
    }

    fn path(&self, e: &Entry) -> PathBuf {
        let mut parts = vec![e];
        let mut p = e.parent;
        while p != ROOT {
            let up = &self.items[p as usize];
            parts.push(up);
            p = up.parent;
        }
        parts
            .iter()
            .rev()
            .map(|e| {
                let a = e.at as usize;
                // SAFETY: bu aralık `push` içinde tek bir OsStr'nin tamamı olarak yazıldı.
                unsafe { OsStr::from_encoded_bytes_unchecked(&self.text[a..a + e.name as usize]) }
            })
            .collect()
    }
}

#[derive(Default)]
struct State {
    list: Arc<List>,
    built: Option<Instant>,
    building: bool,
}

#[derive(Clone, Default)]
pub struct Files {
    st: Arc<Mutex<State>>,
}

const MAX_ENTRIES: usize = 400_000;
const MAX_DEPTH: usize = 8;
const SKIP: &[&str] = &["node_modules", ".git", ".svn", "target", "__pycache__", ".vs", ".idea", "bin", "obj", "$recycle.bin", "appdata", ".cache", ".gradle", ".npm"];

fn roots() -> Vec<PathBuf> {
    let home = std::env::var("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    let mut v: Vec<PathBuf> = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"].iter().map(|d| home.join(d)).collect();
    if let Ok(od) = std::env::var("OneDrive") {
        v.push(PathBuf::from(od));
    }
    // Yerelleştirilmiş/taşınmış klasörler için shell'in bildiği yolları da ekle.
    for p in crate::index::places().into_iter().take(6) {
        let pb = PathBuf::from(p.1);
        if !v.contains(&pb) {
            v.push(pb);
        }
    }
    v.retain(|p| p.is_dir());
    v
}

fn walk(dir: &Path, at: u32, depth: usize, out: &mut List) {
    use std::os::windows::fs::MetadataExt;
    if depth > MAX_DEPTH || out.items.len() >= MAX_ENTRIES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        let attrs = md.file_attributes();
        // gizli (2), sistem (4), yeniden ayrıştırma noktası (0x400: bağlantılar, çevrim dışı OneDrive yer tutucuları hariç)
        if attrs & 0x6 != 0 {
            continue;
        }
        let raw = e.file_name();
        let name = raw.to_string_lossy();
        let dir = md.is_dir();
        if dir && (name.starts_with('.') || SKIP.contains(&name.to_lowercase().as_str()) || attrs & 0x400 != 0) {
            continue;
        }
        let Some(id) = out.push(&raw, at, dir) else { continue };
        if dir {
            walk(&e.path(), id, depth + 1, out);
        }
        if out.items.len() >= MAX_ENTRIES {
            return;
        }
    }
}

fn build(roots: &[PathBuf]) -> List {
    let mut out = List::default();
    for r in roots {
        // Kökün kendisi sonuç değildir; yalnızca yol kurmak için tutulur (anahtarı boş).
        let raw = r.as_os_str().as_encoded_bytes();
        let (Ok(at), Ok(name)) = (u32::try_from(out.text.len()), u16::try_from(raw.len())) else { continue };
        out.text.extend_from_slice(raw);
        out.items.push(Entry { at, parent: ROOT, name, key: 0, dir: true });
        let id = out.items.len() as u32 - 1;
        walk(r, id, 0, &mut out);
    }
    out.text.shrink_to_fit();
    out.items.shrink_to_fit();
    out
}

impl Files {
    /// Liste yoksa ya da eskiyse arka planda kur; bitince `done`.
    pub fn ensure(&self, done: impl FnOnce() + Send + 'static) {
        {
            let mut s = self.st.lock().unwrap_or_else(|e| e.into_inner());
            let fresh = s.built.is_some_and(|t| t.elapsed() < Duration::from_secs(300));
            if fresh || s.building {
                return;
            }
            s.building = true;
        }
        let st = self.st.clone();
        std::thread::Builder::new()
            .name("file-index".into())
            .spawn(move || {
                let t = Instant::now();
                let out = build(&roots());
                info!("dosya listesi: {} öğe, {} KB, {} ms", out.items.len(), out.bytes() / 1024, t.elapsed().as_millis());
                {
                    let mut s = st.lock().unwrap_or_else(|e| e.into_inner());
                    s.list = Arc::new(out);
                    s.built = Some(Instant::now());
                    s.building = false;
                }
                done();
            })
            .ok();
    }

    pub fn ready(&self) -> bool {
        self.st.lock().map(|s| s.built.is_some()).unwrap_or(false)
    }

    /// Ada göre en iyi `limit` sonuç: (puan, yol, klasör mü).
    pub fn search(&self, q: &str, limit: usize) -> Vec<(i32, PathBuf, bool)> {
        let list = self.st.lock().map(|s| s.list.clone()).unwrap_or_default();
        let q = crate::search::norm(q);
        if q.chars().count() < 2 {
            return Vec::new();
        }
        let mut hits: Vec<(i32, usize, &Entry)> = list
            .items
            .iter()
            .filter(|e| e.parent != ROOT)
            .filter_map(|e| {
                let s = crate::search::score(list.key(e), &q);
                (s >= 400).then(|| (s, list.path_len(e), e))
            })
            .collect();
        // Aynı puanda kısa yol (daha üst klasör) önce.
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        // Tam yol yalnızca gösterilecek sonuçlar için kurulur.
        hits.into_iter().take(limit).map(|(s, _, e)| (s, list.path(e), e.dir)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yollar_geri_kurulur() {
        let root = std::env::temp_dir().join(format!("carlui-files-{}", std::process::id()));
        let sub = root.join("İç Klasör");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("üst.txt"), b"x").unwrap();
        std::fs::write(sub.join("Şema Raporu.pdf"), b"x").unwrap();
        let f = Files::default();
        {
            let mut s = f.st.lock().unwrap();
            s.list = Arc::new(build(std::slice::from_ref(&root)));
            s.built = Some(Instant::now());
        }
        let hit = f.search("şema raporu", 6);
        assert_eq!(hit.iter().map(|h| (h.1.clone(), h.2)).collect::<Vec<_>>(), [(sub.join("Şema Raporu.pdf"), false)]);
        assert!(f.search("iç klasör", 6).iter().any(|h| h.1 == sub && h.2));
        // Kök klasörün kendisi sonuç olarak çıkmaz.
        assert!(f.search("carlui-files", 6).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
