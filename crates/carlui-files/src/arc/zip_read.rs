//! zip okuma: listeleme ve çıkarma.

use super::*;

/// Zip içindeki bir öğe. `path` "/" ile ayrılır, sonunda "/" yoktur.
#[derive(Clone, Debug)]
pub struct Item {
    pub path: String,
    pub dir: bool,
    pub size: u64,
    pub packed: u64,
    pub mtime: u64,
    pub encrypted: bool,
    /// Arşivdeki sırası (yalnızca yoldan türetilmiş ara klasörde None).
    pub index: Option<usize>,
}

pub struct Listing {
    pub items: Vec<Item>,
    /// Güvensiz adı ya da bağlantı olduğu için gösterilmeyen öğeler.
    pub rejected: Vec<String>,
}

pub fn zip_scan(file: &Path) -> Result<Listing, String> {
    let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
    if z.len() > MAX_ENTRIES {
        return Err(t!("arşivde çok fazla öğe var", "the archive has too many entries").into());
    }
    let mut map: BTreeMap<String, Item> = BTreeMap::new();
    let mut rejected = Vec::new();
    for i in 0..z.len() {
        let Ok(e) = z.by_index_raw(i) else { continue };
        let Ok(name) = e.name() else { continue };
        let path = norm(&name);
        if e.is_symlink() || !safe(&path) {
            warn!("zip: güvensiz öğe atlandı: {path:?}");
            rejected.push(name.into_owned());
            continue;
        }
        let mtime = e.last_modified().map(|d| fsx::filetime_local(d.year(), d.month(), d.day(), d.hour(), d.minute(), d.second())).unwrap_or(0);
        let dir = e.is_dir();
        // Ara klasörler çoğu zip'te ayrıca yazılmaz: yoldan türetilir.
        if let Some((parents, _)) = path.rsplit_once('/') {
            let mut acc = String::new();
            for part in parents.split('/') {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                map.entry(acc.clone()).or_insert(Item { path: acc.clone(), dir: true, size: 0, packed: 0, mtime: 0, encrypted: false, index: None });
            }
        }
        // Aynı ad iki kez (büyük/küçük harf farkıyla bile) yazılmaz: ilki kalır.
        if map.get(&path).is_some_and(|it| it.index.is_some()) {
            rejected.push(name.into_owned());
            continue;
        }
        let encrypted = e.encrypted();
        map.insert(path.clone(), Item { path, dir, size: if dir { 0 } else { e.size() }, packed: e.compressed_size(), mtime, encrypted, index: Some(i) });
    }
    Ok(Listing { items: map.into_values().collect(), rejected })
}

pub fn zip_list(file: &Path) -> Result<Vec<Item>, String> {
    zip_scan(file).map(|l| l.items)
}

/// `inner` klasörünün doğrudan çocukları ("" = kök).
pub fn children(items: &[Item], inner: &str) -> Vec<Entry> {
    let pre = if inner.is_empty() { String::new() } else { format!("{inner}/") };
    items
        .iter()
        .filter(|it| it.path.starts_with(&pre) && it.path.len() > pre.len() && !it.path[pre.len()..].contains('/'))
        .map(|it| Entry { name: it.path[pre.len()..].to_string(), path: PathBuf::from(&it.path), dir: it.dir, size: it.size, mtime: it.mtime, ..Default::default() })
        .collect()
}

/// Çıkarmaya başlamadan bomba ve yer denetimi.
pub(super) fn check_room(items: &[&Item], dest: &Path) -> Result<(), String> {
    let size: u64 = items.iter().map(|i| i.size).sum();
    let packed: u64 = items.iter().map(|i| i.packed).sum::<u64>().max(1);
    if size > GB && size / packed > MAX_RATIO {
        return Err(t!(
            format!("olağan dışı sıkıştırma oranı ({}:1), zip bombası olabilir; çıkarılmadı", size / packed),
            format!("abnormal compression ratio ({}:1), possible zip bomb; not extracted", size / packed)
        ));
    }
    if let Some((free, total)) = fsx::space(dest) {
        if size.saturating_add(reserve(total)) > free {
            return Err(t!(format!("yeterli boş alan yok ({} gerekli)", fsx::human(size)), format!("not enough free space ({} needed)", fsx::human(size))));
        }
    }
    Ok(())
}

/// Seçilen öğeleri (`picks`, arşiv içi yollar; "" = hepsi) `dest`e çıkarır;
/// yollar `base` klasörüne göre kısaltılır ("a/b" içinden "a/b/c" → dest\c).
pub fn zip_extract(file: &Path, picks: &[String], base: &str, dest: &Path, clash: fsx::Clash, prog: &Progress) -> Report {
    let mut rep = Report::default();
    let zone = zone(file);
    let res = (|| -> Result<(), String> {
        let listing = zip_scan(file)?;
        let wanted: Vec<&Item> = listing.items.iter().filter(|it| picks.iter().any(|p| p.is_empty() || it.path == *p || it.path.starts_with(&format!("{p}/")))).collect();
        for r in &listing.rejected {
            if picks.iter().any(|p| p.is_empty() || norm(r).starts_with(p.as_str())) {
                rep.fail(Path::new(r), t!("güvensiz ad ya da bağlantı, çıkarılmadı", "unsafe name or link, not extracted"));
            }
        }
        check_room(&wanted, dest)?;
        prog.total.store(wanted.iter().map(|i| i.size).sum(), Ordering::Relaxed);
        let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
        let pre = if base.is_empty() { String::new() } else { format!("{base}/") };
        // Üst düzey öğeler için "ikisini de tut" adı bir kez seçilir.
        let mut renamed: BTreeMap<String, PathBuf> = BTreeMap::new();
        let mut buf = vec![0u8; 256 * 1024];
        for it in wanted {
            if prog.cancelled() {
                break;
            }
            let rel = it.path.strip_prefix(&pre).unwrap_or(&it.path);
            let (top, rest) = match rel.split_once('/') {
                Some((t, r)) => (t, Some(r)),
                None => (rel, None),
            };
            let top_dst = renamed
                .entry(top.to_string())
                .or_insert_with(|| {
                    let d = dest.join(top);
                    if clash == fsx::Clash::KeepBoth && d.exists() {
                        fsx::unique(&d)
                    } else {
                        d
                    }
                })
                .clone();
            let out = match rest {
                Some(r) => top_dst.join(r.replace('/', "\\")),
                None => top_dst,
            };
            // `safe` ile denetlendi; yine de son bir kez: hedefin içinde mi.
            if !out.starts_with(dest) || through_link(dest, &out) || is_link(&out) {
                rep.fail(&out, t!("hedef klasörün dışına yazmaya çalışıyor, çıkarılmadı", "tries to write outside the target folder, not extracted"));
                continue;
            }
            if it.dir {
                if let Err(e) = std::fs::create_dir_all(&out) {
                    rep.fail(&out, e);
                }
                continue;
            }
            if out.exists() && clash == fsx::Clash::Skip {
                continue;
            }
            let Some(i) = it.index else { continue };
            if it.encrypted {
                rep.fail(Path::new(&it.path), t!("şifreli, çıkarılamadı", "encrypted, can't extract"));
                continue;
            }
            prog.set_current(&it.path);
            if let Some(parent) = out.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let r = (|| -> Result<(), String> {
                let mut e = z.by_index(i).map_err(|e| e.to_string())?;
                let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                let mut written = 0u64;
                loop {
                    if prog.cancelled() {
                        return Err(t!("iptal edildi", "cancelled").into());
                    }
                    let n = e.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    written += n as u64;
                    // Bildirilen boyutu aşan öğe: bozuk ya da bomba.
                    if written > it.size {
                        return Err(t!("bildirilen boyutu aşıyor, kesildi", "larger than declared, stopped").into());
                    }
                    w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    prog.done.fetch_add(n as u64, Ordering::Relaxed);
                }
                Ok(())
            })();
            match r {
                Ok(()) => {
                    rep.ok += 1;
                    if it.mtime != 0 {
                        set_mtime(&out, it.mtime);
                    }
                    mark(&out, zone.as_deref());
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&out);
                    rep.fail(Path::new(&it.path), e);
                }
            }
        }
        rep.made = renamed.into_values().filter(|p| p.exists()).collect();
        Ok(())
    })();
    if let Err(e) = res {
        rep.fail(file, e);
    }
    rep.cancelled = prog.cancelled();
    rep
}

pub(super) fn set_mtime(path: &Path, ft: u64) {
    // 1601'den Unix çağına: 11644473600 saniye.
    let secs = (ft / 10_000_000).saturating_sub(11_644_473_600);
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(t);
    }
}
