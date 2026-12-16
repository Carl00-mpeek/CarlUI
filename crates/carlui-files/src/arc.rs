//! Arşivler. Zip kendi kodumuzla okunur ve yazılır: içine girilir, seçilen
//! öğeler çıkarılır, sürüklenen dosyalar eklenir. Rar resmî UnRAR koduyla,
//! 7z saf Rust çözücüyle; tar, gz, iso, cab… Windows'un `tar.exe`'siyle
//! (libarchive) açılır: arşiv geçici klasöre bir kez çıkarılır ve salt okunur
//! gezilir. 7z oluşturmak `tar.exe` ile.
//!
//! Güvenlik kuralları (arşiv içeriğine hiç güvenilmez):
//! - Yol kaçışı: mutlak yol, sürücü harfi, `..` ve `\` ile hedefin dışına
//!   çıkan adlar çıkarılmaz (zip slip).
//! - Windows'a özgü tuzaklar: `:` (gizli veri akışı), aygıt adları (CON, NUL,
//!   COM1…), sonu boşluk ya da nokta ile biten adlar (WinRAR CVE-2023-38831),
//!   yazı yönünü ters çeviren karakterler ("exe.pdf" gibi görünen
//!   "fdp.exe") ve denetim karakterleri reddedilir.
//! - Bağlantılar: arşivdeki sembolik bağlantılar ve bağlantı noktaları
//!   çıkarılmaz; hedef klasördeki bir bağlantının içinden yazılmaz.
//! - Zip bombası: çıkarılacak boyut boş alandan büyükse ya da sıkıştırma oranı
//!   olağan dışıysa başlanmaz; açılan boyut bildirileni aşarsa öğe kesilir;
//!   `tar.exe` çıkarırken disk dolmak üzereyse durdurulur.
//! - İnternetten inen arşivin "Web işareti" (Zone.Identifier) çıkan her
//!   dosyaya kopyalanır: Windows SmartScreen ve Office korumalı görünüm
//!   çalışmaya devam eder.
//! - `tar.exe` hep boş bir ara klasöre çıkarır; denetimden geçen öğeler sonra
//!   hedefe taşınır.

use crate::fsx::{self, Entry, Progress, Report, ATTR_REPARSE};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::Ordering,
};

const NO_WINDOW: u32 = 0x0800_0000;
/// Bir arşivde en çok bu kadar öğe işlenir.
const MAX_ENTRIES: usize = 1_000_000;
/// Bu orandan fazla sıkışmış ve 1 GB'tan büyük arşiv zip bombası sayılır.
const MAX_RATIO: u64 = 1000;
const GB: u64 = 1 << 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// İçine girilir, düzenlenebilir.
    Zip,
    /// `tar.exe` ile çıkarılır, salt okunur.
    Other,
}

pub fn kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let ext = name.rsplit('.').next().unwrap_or("");
    match ext {
        "zip" | "jar" | "apk" | "xpi" | "epub" | "cbz" | "nupkg" | "vsix" => Some(Kind::Zip),
        "rar" | "cbr" | "7z" | "cb7" | "tar" | "tgz" | "tbz" | "tbz2" | "txz" | "gz" | "bz2" | "xz" | "lzma" | "z" | "iso" | "cab" | "lzh" | "lha" | "ar" | "cpio" | "xar" | "zst" | "tzst" => Some(Kind::Other),
        _ => None,
    }
}

// ---------------------------------------------------------------- ad denetimi

fn reserved(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$") {
        return true;
    }
    let b = stem.as_bytes();
    // COM1…COM9, LPT1…LPT9 ve üst simge rakamlı biçimleri (COM¹).
    (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4 && stem.chars().nth(3).is_some_and(|c| matches!(c, '1'..='9' | '¹' | '²' | '³')) && b.len() >= 4
}

/// Yazı yönünü değiştiren görünmez karakterler (uzantı gizleme hilesi).
fn bidi(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{061C}')
}

fn safe_part(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars().count() <= 255
        && !s.ends_with(' ')
        && !s.ends_with('.')
        && !s.chars().any(|c| c.is_control() || bidi(c) || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        && !reserved(s)
}

/// Arşiv içi yol ("/" ile ayrılmış) Windows'ta güvenle çıkarılabilir mi.
pub fn safe(rel: &str) -> bool {
    !rel.is_empty() && rel.len() <= 1024 && rel.split('/').all(safe_part)
}

fn norm(name: &str) -> String {
    name.replace('\\', "/").trim_end_matches('/').to_string()
}

/// Çift tıklayınca çalışan (kod yürüten) dosya türleri.
pub fn risky(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe" | "com" | "bat" | "cmd" | "msi" | "msp" | "scr" | "pif" | "cpl" | "ps1" | "psm1" | "vbs" | "vbe" | "js" | "jse" | "wsf" | "wsh" | "hta" | "lnk" | "url" | "reg" | "jar" | "msc" | "scf" | "appx" | "msix" | "appref-ms" | "library-ms" | "settingcontent-ms" | "chm" | "iso" | "img" | "vhd" | "vhdx" | "xll" | "application"
    )
}

/// "fatura.pdf.exe" gibi gerçek türü gizleyen ad.
pub fn deceptive(name: &str) -> bool {
    if name.chars().any(bidi) {
        return true;
    }
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() >= 3 && risky(name) && {
        let inner = parts[parts.len() - 2].to_ascii_lowercase();
        matches!(inner.as_str(), "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "jpg" | "jpeg" | "png" | "gif" | "mp3" | "mp4" | "avi" | "zip" | "rar" | "rtf" | "csv" | "html")
    }
}

// ------------------------------------------------------- bağlantı ve Web işareti

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & ATTR_REPARSE != 0)
}

/// `out` ile `dest` arasındaki klasörlerden biri bağlantı mı (bağlantının
/// içinden yazmak dosyayı hedefin dışına çıkarır).
fn through_link(dest: &Path, out: &Path) -> bool {
    let mut p = out.parent();
    while let Some(d) = p {
        if d == dest || !d.starts_with(dest) {
            break;
        }
        if is_link(d) {
            return true;
        }
        p = d.parent();
    }
    false
}

fn ads(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    PathBuf::from(s)
}

/// Arşivin Web işareti (internetten indiyse).
pub fn zone(archive: &Path) -> Option<Vec<u8>> {
    std::fs::read(ads(archive)).ok().filter(|z| !z.is_empty())
}

fn mark(file: &Path, zone: Option<&[u8]>) {
    if let Some(z) = zone {
        let _ = std::fs::write(ads(file), z);
    }
}

/// Çıkarılmış ağacı denetler: bağlantıları siler, dosyalara Web işaretini
/// koyar. Kaldırılan öğeler rapora yazılır.
fn sanitize(root: &Path, zone: Option<&[u8]>, rep: &mut Report) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            let attr = m.file_attributes();
            let name = e.file_name().to_string_lossy().into_owned();
            let bad_name = !safe_part(&name);
            if attr & ATTR_REPARSE != 0 || bad_name {
                // Bağlantının kendisi silinir, gösterdiği yer değil.
                let r = if attr & 0x10 != 0 { std::fs::remove_dir(&p) } else { std::fs::remove_file(&p) };
                let why = if bad_name { t!("güvensiz ad, çıkarılmadı", "unsafe name, not extracted") } else { t!("bağlantı (symlink), güvenlik için çıkarılmadı", "link (symlink), not extracted for safety") };
                if r.is_err() && bad_name && attr & 0x10 != 0 {
                    let _ = std::fs::remove_dir_all(&p);
                }
                rep.fail(&p, why);
                continue;
            }
            if attr & 0x10 != 0 {
                stack.push(p);
            } else {
                mark(&p, zone);
            }
        }
    }
}

// ------------------------------------------------------------------- tar.exe

/// System32'deki tar.exe (bsdtar); Windows 10 1803'ten beri vardır.
fn tar() -> PathBuf {
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    sys.join("System32").join("tar.exe")
}

/// Disk bu kadarın altına inerse çıkarma durur (bomba ya da yetersiz alan).
fn reserve(total: u64) -> u64 {
    (total / 20).clamp(256 << 20, GB)
}

fn run_tar(args: &[&std::ffi::OsStr], prog: &Progress, watch: Option<&Path>) -> Result<(), String> {
    let mut child = Command::new(tar()).args(args).creation_flags(NO_WINDOW).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| format!("tar.exe: {e}"))?;
    // stderr ayrı iş parçacığında okunur: dolarsa tar beklemede kalmasın.
    let mut err = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_end(&mut s);
        }
        s
    });
    let stop = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    let mut n = 0u32;
    loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            let msg = String::from_utf8_lossy(&reader.join().unwrap_or_default()).trim().to_string();
            return if st.success() {
                Ok(())
            } else {
                Err(if msg.is_empty() { t!("arşiv açılamadı", "couldn't open the archive").to_string() } else { msg.lines().last().unwrap_or("").to_string() })
            };
        }
        if prog.cancelled() {
            stop(&mut child);
            return Err(t!("iptal edildi", "cancelled").into());
        }
        n += 1;
        if let (Some(w), true) = (watch, n.is_multiple_of(8)) {
            if let Some((free, total)) = fsx::space(w) {
                if free < reserve(total) {
                    stop(&mut child);
                    return Err(t!("disk dolmak üzere, çıkarma durduruldu (arşiv bombası olabilir)", "disk almost full, extraction stopped (possible archive bomb)").into());
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

fn tar_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    // bsdtar, -P verilmedikçe mutlak yolları ve ".."yu zaten reddeder.
    run_tar(&["-xf".as_ref(), file.as_os_str(), "-C".as_ref(), stage.as_os_str()], prog, Some(stage))
}

// ------------------------------------------------------------- rar ve 7z

/// Çıkarırken ara sıra: iptal ve disk dolmak üzere mi (bomba).
fn keep_going(prog: &Progress, stage: &Path) -> Result<(), String> {
    if prog.cancelled() {
        return Err(t!("iptal edildi", "cancelled").into());
    }
    if let Some((free, total)) = fsx::space(stage) {
        if free < reserve(total) {
            return Err(t!("disk dolmak üzere, çıkarma durduruldu (arşiv bombası olabilir)", "disk almost full, extraction stopped (possible archive bomb)").into());
        }
    }
    Ok(())
}

/// Rar: resmî UnRAR koduyla (RAR 1.5–7, WinRAR 7'nin yeni biçimi dahil).
/// Windows'un tar.exe'si RAR 7'yi tanımaz ("Truncated data in huffman tables").
fn rar_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    let mut a = unrar::Archive::new(file).open_for_processing().map_err(|e| e.to_string())?;
    while let Some(h) = a.read_header().map_err(|e| e.to_string())? {
        keep_going(prog, stage)?;
        let e = h.entry();
        if e.is_encrypted() {
            return Err(t!("şifreli arşiv, açılamıyor", "encrypted archive, can't open").into());
        }
        let (name, size, file) = (e.filename.to_string_lossy().into_owned(), e.unpacked_size, e.is_file());
        a = if file {
            prog.set_current(&name);
            // UnRAR mutlak yolları ve ".."yu atar; geri kalanı `sanitize` denetler.
            let next = h.extract_with_base(stage).map_err(|e| format!("{name}: {e}"))?;
            prog.done.fetch_add(size, Ordering::Relaxed);
            next
        } else {
            h.skip().map_err(|e| e.to_string())?
        };
    }
    Ok(())
}

/// 7z: saf Rust çözücüyle (LZMA, LZMA2, PPMd, BZip2, Deflate, BCJ…).
/// Windows'un tar.exe'si LZMA'yı bilmez; 7-Zip'in varsayılanı da LZMA2.
fn sz_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    let mut n = 0u32;
    sevenz_rust2::decompress_file_with_extract_fn(file, stage, |entry, data, path| {
        n += 1;
        if n.is_multiple_of(16) || entry.size() > 64 << 20 {
            keep_going(prog, stage).map_err(std::io::Error::other)?;
        }
        if entry.is_directory() {
            std::fs::create_dir_all(path)?;
            return Ok(true);
        }
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        prog.set_current(entry.name());
        let mut w = std::fs::File::create(path)?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if prog.cancelled() {
                return Err(std::io::Error::other(t!("iptal edildi", "cancelled").to_string()).into());
            }
            let k = data.read(&mut buf)?;
            if k == 0 {
                break;
            }
            w.write_all(&buf[..k])?;
            prog.done.fetch_add(k as u64, Ordering::Relaxed);
        }
        Ok(true)
    })
    .map_err(|e| e.to_string())
}

fn ext_of(file: &Path) -> String {
    file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Arşivi `stage`e açar: rar ve 7z önce kendi çözücümüzle; olmazsa (ya da
/// diğer biçimlerde) `tar.exe` ile. Uzantısı yanlış dosya da böylece açılır.
fn unpack_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    let own: Option<fn(&Path, &Path, &Progress) -> Result<(), String>> = match ext_of(file).as_str() {
        "rar" | "cbr" => Some(rar_into),
        "7z" | "cb7" => Some(sz_into),
        _ => None,
    };
    let Some(own) = own else { return tar_into(file, stage, prog) };
    match own(file, stage, prog) {
        Ok(()) => Ok(()),
        Err(e) if prog.cancelled() => Err(e),
        Err(e) => {
            warn!("arşiv: kendi çözücü başaramadı ({e}), tar.exe deneniyor");
            let _ = std::fs::remove_dir_all(stage);
            let _ = std::fs::create_dir_all(stage);
            prog.done.store(0, Ordering::Relaxed);
            // tar da başaramazsa ilk (daha anlamlı) hata gösterilir.
            tar_into(file, stage, prog).map_err(|_| e)
        }
    }
}

/// Boş ara klasöre çıkarır, denetler, sonra hedefe taşır.
fn tar_extract(file: &Path, dest: &Path, prog: &Progress) -> Report {
    let mut rep = Report::default();
    let zone = zone(file);
    let stage = dest.join(format!(".carlui-{:x}", std::process::id() as u64 ^ (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0))));
    if let Err(e) = std::fs::create_dir_all(&stage) {
        rep.fail(dest, e);
        return rep;
    }
    prog.set_current(&file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let r = unpack_into(file, &stage, prog);
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&stage);
        rep.fail(file, e);
        rep.cancelled = prog.cancelled();
        return rep;
    }
    sanitize(&stage, zone.as_deref(), &mut rep);
    if let Ok(rd) = std::fs::read_dir(&stage) {
        for e in rd.flatten() {
            let to = fsx::unique(&dest.join(e.file_name()));
            match std::fs::rename(e.path(), &to) {
                Ok(()) => {
                    rep.ok += 1;
                    rep.made.push(to);
                }
                Err(err) => rep.fail(&e.path(), err),
            }
        }
    }
    let _ = std::fs::remove_dir_all(&stage);
    rep.cancelled = prog.cancelled();
    rep
}

// ----------------------------------------------------------------------- zip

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
fn check_room(items: &[&Item], dest: &Path) -> Result<(), String> {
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

fn set_mtime(path: &Path, ft: u64) {
    // 1601'den Unix çağına: 11644473600 saniye.
    let secs = (ft / 10_000_000).saturating_sub(11_644_473_600);
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(t);
    }
}

fn options(mtime: u64) -> zip::write::SimpleFileOptions {
    let mut o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(false);
    if let Some((y, mo, d, h, mi, s)) = fsx::local_parts(mtime) {
        if let Ok(dt) = zip::DateTime::from_date_and_time(y, mo, d, h, mi, s) {
            o = o.last_modified_time(dt);
        }
    }
    o
}

/// Sıkıştırmaya değer mi? Uzantıya değil içeriğe bakılır: dosyanın birkaç
/// yerinden alınan örnekler hızlıca sıkıştırılır. Belirgin küçülmüyorsa
/// (jpg, mp4, 7z, zip… ya da rastgele veri) dosya zaten sıkışıktır;
/// yeniden sıkıştırmak yalnız zaman alır, arşive olduğu gibi (Stored) konur.
/// Adı ".7z" olup içi düz metin olan dosya yine küçültülür.
fn worth_compressing(path: &Path, len: u64) -> bool {
    // Testte eski davranışla karşılaştırmak için (her şey Deflate).
    #[cfg(test)]
    if std::env::var_os("CARLUI_ZIP_OLD").is_some() {
        return true;
    }
    use std::io::Seek;
    /// Örnek başına okunan; küçük dosyalar denenmeden sıkıştırılır.
    const SAMPLE: u64 = 128 * 1024;
    if len < 4096 {
        return true;
    }
    let Ok(mut f) = std::fs::File::open(path) else { return true };
    // Büyük dosyada baş, iki ara ve son bölgeden; küçükte bütünü.
    let spots: Vec<u64> = if len <= SAMPLE * 4 { vec![0] } else { (0..4).map(|i| (len - SAMPLE) * i / 3).collect() };
    let mut z = flate2::write::DeflateEncoder::new(std::io::sink(), flate2::Compression::fast());
    let mut buf = vec![0u8; SAMPLE.min(len) as usize];
    let mut read = 0u64;
    for at in spots {
        if f.seek(std::io::SeekFrom::Start(at)).is_err() {
            return true;
        }
        let n = match f.read(&mut buf) {
            Ok(n) => n,
            Err(_) => return true,
        };
        read += n as u64;
        if z.write_all(&buf[..n]).is_err() {
            return true;
        }
    }
    let _ = z.flush();
    let out = z.total_out();
    // %5'ten az kazanç: sıkıştırmaya değmez.
    read == 0 || (out as f64) < read as f64 * 0.95
}

/// Öğenin seçenekleri: sıkışmayan içerik saklanır, diğerleri Deflate.
fn file_options(path: &Path, mtime: u64, len: u64) -> zip::write::SimpleFileOptions {
    let o = options(mtime);
    if worth_compressing(path, len) {
        o
    } else {
        o.compression_method(zip::CompressionMethod::Stored)
    }
}

/// Arşive girecek öğe (ağaç önce gezilir, sonra sırayla yazılır).
enum Node {
    Dir { path: PathBuf, name: String, mtime: u64 },
    File { path: PathBuf, name: String, mtime: u64, len: u64 },
}

/// Bundan büyük dosyalar belleğe alınmadan, sırayla akıtılarak sıkıştırılır.
const BIG: u64 = 32 << 20;
/// Paralel sıkıştırılan bir öbekteki en çok ham veri (bellek sınırı).
const BATCH: u64 = 256 << 20;

/// Dosyayı tek başına, bellekteki küçük bir zip'e sıkıştırır (iş parçacığında).
fn pack_one(path: &Path, name: &str, mtime: u64, len: u64, prog: &Progress, buf: &mut [u8]) -> Result<Vec<u8>, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::with_capacity(len as usize / 2 + 256)));
    w.start_file(name, file_options(path, mtime, len)).map_err(|e| e.to_string())?;
    loop {
        if prog.cancelled() {
            return Err(t!("iptal edildi", "cancelled").into());
        }
        let n = f.read(buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        prog.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Dosya ve klasörleri yazara ekler; arşiv içi adları `inner/ad` olur.
/// Bağlantılara girilmez (döngü ve beklenmedik yerleri arşivleme olmasın).
///
/// Hız: küçük ve orta dosyalar öbekler hâlinde tüm çekirdeklerde aynı anda
/// sıkıştırılır, sonra sırayla (yeniden sıkıştırmadan) arşive kopyalanır;
/// büyük dosyalar akıtılır. Arşivdeki sıra ve içerik tek iş parçacığıyla
/// yazılanla aynıdır.
fn add_all<W: Write + std::io::Seek>(w: &mut zip::ZipWriter<W>, files: &[PathBuf], inner: &str, skip: &Path, prog: &Progress, rep: &mut Report) {
    let items = walk(files, inner, skip, prog, rep);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
    // Testte karşılaştırma için iş parçacığı sayısı değiştirilebilir.
    #[cfg(test)]
    let workers = std::env::var("CARLUI_ZIP_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(workers);
    let mut buf = vec![0u8; 256 * 1024];
    let mut i = 0;
    while i < items.len() {
        if prog.cancelled() {
            return;
        }
        if let Node::File { path, name, mtime, len } = &items[i] {
            if *len >= BIG {
                stream_one(w, path, name, *mtime, *len, prog, rep, &mut buf);
                i += 1;
                continue;
            }
        }
        // Öbek: büyük dosyaya ya da bellek sınırına kadar ardışık öğeler.
        let mut j = i;
        let mut raw = 0u64;
        while j < items.len() && raw < BATCH {
            match &items[j] {
                Node::File { len, .. } if *len >= BIG => break,
                Node::File { len, .. } => raw += len,
                Node::Dir { .. } => {}
            }
            j += 1;
        }
        let batch = &items[i..j];
        let out: Vec<std::sync::Mutex<Option<Result<Vec<u8>, String>>>> = batch.iter().map(|_| std::sync::Mutex::new(None)).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let files_in = batch.iter().filter(|it| matches!(it, Node::File { .. })).count();
        std::thread::scope(|s| {
            for _ in 0..workers.min(files_in.max(1)) {
                s.spawn(|| {
                    let mut buf = vec![0u8; 256 * 1024];
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some(it) = batch.get(k) else { break };
                        if let Node::File { path, name, mtime, len } = it {
                            if prog.cancelled() {
                                break;
                            }
                            prog.set_current(name);
                            let r = pack_one(path, name, *mtime, *len, prog, &mut buf);
                            *out[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                        }
                    }
                });
            }
        });
        for (it, res) in batch.iter().zip(out) {
            match it {
                Node::Dir { path, name, mtime } => {
                    if let Err(e) = w.add_directory(format!("{name}/"), options(*mtime)) {
                        rep.fail(path, e);
                    }
                }
                Node::File { path, .. } => {
                    let r = match res.into_inner().unwrap_or_else(|e| e.into_inner()) {
                        Some(Ok(bytes)) => (|| -> Result<(), String> {
                            let mut a = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
                            let f = a.by_index_raw(0).map_err(|e| e.to_string())?;
                            w.raw_copy_file(f).map_err(|e| e.to_string())
                        })(),
                        Some(Err(e)) => Err(e),
                        None => Err(t!("iptal edildi", "cancelled").into()),
                    };
                    match r {
                        Ok(()) => rep.ok += 1,
                        Err(e) => rep.fail(path, e),
                    }
                }
            }
        }
        i = j;
    }
}

/// Büyük dosyayı doğrudan arşive akıtır.
#[allow(clippy::too_many_arguments)]
fn stream_one<W: Write + std::io::Seek>(w: &mut zip::ZipWriter<W>, path: &Path, name: &str, mtime: u64, len: u64, prog: &Progress, rep: &mut Report, buf: &mut [u8]) {
    prog.set_current(name);
    let r = (|| -> Result<(), String> {
        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        w.start_file(name, file_options(path, mtime, len).large_file(len >= 0xFFFF_FFFF)).map_err(|e| e.to_string())?;
        loop {
            if prog.cancelled() {
                return Err(t!("iptal edildi", "cancelled").into());
            }
            let n = f.read(buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            prog.done.fetch_add(n as u64, Ordering::Relaxed);
        }
        Ok(())
    })();
    match r {
        Ok(()) => rep.ok += 1,
        Err(e) => rep.fail(path, e),
    }
}

/// Eklenecek ağacı sırayla gezer (klasör, ardından içindekiler, ada göre).
fn walk(files: &[PathBuf], inner: &str, skip: &Path, prog: &Progress, rep: &mut Report) -> Vec<Node> {
    let mut items = Vec::new();
    let mut stack: Vec<(PathBuf, String)> = files.iter().filter_map(|p| p.file_name().map(|n| (p.clone(), if inner.is_empty() { n.to_string_lossy().into_owned() } else { format!("{inner}/{}", n.to_string_lossy()) }))).collect();
    stack.reverse();
    while let Some((p, name)) = stack.pop() {
        if prog.cancelled() {
            break;
        }
        // Arşiv kendi içine eklenmesin.
        if p == skip {
            continue;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            rep.fail(&p, t!("bulunamadı", "not found"));
            continue;
        };
        let mtime = m.last_write_time();
        if m.file_attributes() & ATTR_REPARSE != 0 && m.file_attributes() & 0x10 != 0 {
            rep.fail(&p, t!("bağlantı klasörü atlandı", "linked folder skipped"));
            continue;
        }
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                let mut kids: Vec<_> = rd.flatten().map(|e| (e.path(), format!("{name}/{}", e.file_name().to_string_lossy()))).collect();
                kids.sort();
                kids.reverse();
                stack.extend(kids);
            }
            items.push(Node::Dir { path: p, name, mtime });
            continue;
        }
        items.push(Node::File { path: p, name, mtime, len: m.len() });
    }
    items
}

/// Yeni zip oluşturur.
pub fn create_zip(out: &Path, files: &[PathBuf], prog: &Progress) -> Report {
    let mut rep = Report::default();
    prog.total.store(fsx::measure(files, prog), Ordering::Relaxed);
    let res = (|| -> Result<(), String> {
        let f = std::fs::File::create(out).map_err(|e| e.to_string())?;
        let mut w = zip::ZipWriter::new(std::io::BufWriter::new(f));
        add_all(&mut w, files, "", out, prog, &mut rep);
        w.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = res {
        rep.fail(out, e);
    }
    if prog.cancelled() || rep.ok == 0 {
        let _ = std::fs::remove_file(out);
    } else {
        rep.made.push(out.to_path_buf());
    }
    rep.cancelled = prog.cancelled();
    rep
}

/// Var olan zip'e, içindeki `inner` klasörüne ekler. Aynı adlı öğe varsa
/// eklenmez (zip'te aynı ad iki kez olamaz). Yazma yarıda kalırsa arşiv
/// bozulmasın diye önce yedeği alınır.
pub fn zip_add(file: &Path, files: &[PathBuf], inner: &str, prog: &Progress) -> Report {
    let mut rep = Report::default();
    prog.total.store(fsx::measure(files, prog), Ordering::Relaxed);
    let backup = file.with_extension("carlui-yedek");
    let res = (|| -> Result<(), String> {
        let existing = zip_list(file)?;
        let mut keep = Vec::new();
        for p in files {
            let Some(n) = p.file_name() else { continue };
            let name = if inner.is_empty() { n.to_string_lossy().into_owned() } else { format!("{inner}/{}", n.to_string_lossy()) };
            if existing.iter().any(|it| it.path.to_lowercase() == name.to_lowercase()) {
                rep.fail(p, t!("arşivde aynı adlı öğe var", "the archive already has an item with this name"));
            } else {
                keep.push(p.clone());
            }
        }
        if keep.is_empty() {
            return Ok(());
        }
        std::fs::copy(file, &backup).map_err(|e| e.to_string())?;
        let f = std::fs::OpenOptions::new().read(true).write(true).open(file).map_err(|e| e.to_string())?;
        let mut w = zip::ZipWriter::new_append(f).map_err(|e| e.to_string())?;
        add_all(&mut w, &keep, inner, file, prog, &mut rep);
        w.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    let broken = res.is_err() || prog.cancelled() || zip_list(file).is_err();
    if let Err(e) = res {
        rep.fail(file, e);
    }
    if backup.exists() {
        if broken {
            let _ = std::fs::rename(&backup, file).or_else(|_| std::fs::copy(&backup, file).map(|_| ()));
        }
        let _ = std::fs::remove_file(&backup);
    }
    rep.cancelled = prog.cancelled();
    rep
}

/// 7z (ve tar ailesi) oluşturur: biçim uzantıdan seçilir.
pub fn create_with_tar(out: &Path, files: &[PathBuf], prog: &Progress) -> Report {
    let mut rep = Report::default();
    let Some(dir) = files.first().and_then(|p| p.parent()) else { return rep };
    prog.set_current(&out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let names: Vec<std::ffi::OsString> = files.iter().filter_map(|p| p.file_name().map(|n| n.to_os_string())).collect();
    let mut args: Vec<&std::ffi::OsStr> = vec!["-a".as_ref(), "-cf".as_ref(), out.as_os_str(), "-C".as_ref(), dir.as_os_str()];
    args.extend(names.iter().map(|n| n.as_os_str()));
    match run_tar(&args, prog, Some(out)) {
        Ok(()) => {
            rep.ok = files.len();
            rep.made.push(out.to_path_buf());
        }
        Err(e) => {
            let _ = std::fs::remove_file(out);
            rep.fail(out, e);
        }
    }
    rep.cancelled = prog.cancelled();
    rep
}

/// Arşivin tamamını `dest` klasörüne çıkarır (zip dahil).
pub fn extract_all(file: &Path, dest: &Path, prog: &Progress) -> Report {
    if kind(file) == Some(Kind::Zip) {
        return zip_extract(file, &[String::new()], "", dest, fsx::Clash::KeepBoth, prog);
    }
    if let Err(e) = std::fs::create_dir_all(dest) {
        let mut rep = Report::default();
        rep.fail(dest, e);
        return rep;
    }
    tar_extract(file, dest, prog)
}

/// Arşivden tek dosyayı açmak için geçici klasöre çıkarır.
pub fn zip_take(file: &Path, inner: &str, prog: &Progress) -> Result<PathBuf, String> {
    let dir = temp_for(file).join("tek");
    let _ = std::fs::create_dir_all(&dir);
    let base = inner.rsplit_once('/').map(|(b, _)| b).unwrap_or("");
    let rep = zip_extract(file, &[inner.to_string()], base, &dir, fsx::Clash::Overwrite, prog);
    match (rep.failed.first(), rep.made.first()) {
        (None, Some(p)) => Ok(p.clone()),
        (Some(e), _) => Err(e.clone()),
        _ => Err(t!("çıkarılamadı", "couldn't extract").into()),
    }
}

/// Salt okunur gezinti için geçici çıkarma yeri; aynı arşiv (ad, boyut, tarih)
/// ikinci kez açılınca yeniden çıkarılmaz.
pub fn temp_for(file: &Path) -> PathBuf {
    let m = std::fs::metadata(file).ok();
    let key = format!("{}|{}|{:?}", file.display().to_string().to_lowercase(), m.as_ref().map_or(0, |m| m.len()), m.and_then(|m| m.modified().ok()));
    // FNV-1a: kararlı ve bağımlılıksız.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    std::env::temp_dir().join("CarlUI-files").join(format!("{h:016x}"))
}

/// Geçici klasörde arşivin hazır içeriği (çıkarma tamamlandıysa).
pub fn unpacked(file: &Path) -> Option<PathBuf> {
    let t = temp_for(file);
    t.join("ok").exists().then(|| t.join("x"))
}

/// Arşivi gezinti için geçici klasöre açar; içerik klasörünü ve (varsa)
/// güvenlik için atlanan öğelerin raporunu döndürür.
pub fn unpack(file: &Path, prog: &Progress) -> Result<(PathBuf, Report), Report> {
    if let Some(x) = unpacked(file) {
        return Ok((x, Report::default()));
    }
    let t = temp_for(file);
    let _ = std::fs::remove_dir_all(&t);
    let x = t.join("x");
    let rep = extract_all(file, &x, prog);
    // Atlanan güvensiz öğeler hata değil, bilgi: kalan içerik gezilebilir.
    let fatal = rep.cancelled || (rep.ok == 0 && !rep.failed.is_empty());
    if fatal {
        let _ = std::fs::remove_dir_all(&t);
        Err(rep)
    } else {
        let _ = std::fs::write(t.join("ok"), b"");
        Ok((x, rep))
    }
}

/// Dışarı sürükleme için benzersiz, boş bir geçici klasör. Zip içindeki öğeler
/// diskte olmadığından, masaüstüne/Gezgin'e sürüklemeden önce buraya çıkarılır.
/// `sweep` bir günden eski olanları temizler.
pub fn drag_stage() -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let dir = std::env::temp_dir().join("CarlUI-files").join(format!("surukle-{:x}-{nanos:x}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Eski geçici çıkarmaları temizler (bir günden eski olanlar).
pub fn sweep() {
    let base = std::env::temp_dir().join("CarlUI-files");
    let Ok(rd) = std::fs::read_dir(&base) else { return };
    for e in rd.flatten() {
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 86_400);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("carlui-files-arc-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn zip_roundtrip() {
        let d = tmp("zip");
        std::fs::create_dir_all(d.join("src/klasör")).unwrap();
        std::fs::write(d.join("src/klasör/şiir.txt"), "ığüşöç").unwrap();
        std::fs::write(d.join("src/bir.txt"), "1").unwrap();
        let z = d.join("a.zip");
        let r = create_zip(&z, &[d.join("src/klasör"), d.join("src/bir.txt")], &Progress::default());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let items = zip_list(&z).unwrap();
        let root = children(&items, "");
        assert_eq!(root.len(), 2);
        assert!(root.iter().any(|e| e.name == "klasör" && e.dir));
        let inner = children(&items, "klasör");
        assert_eq!(inner[0].name, "şiir.txt");
        assert!(inner[0].mtime != 0);
        // Ekle.
        std::fs::write(d.join("yeni.txt"), "yeni").unwrap();
        let r = zip_add(&z, &[d.join("yeni.txt")], "klasör", &Progress::default());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let r = zip_add(&z, &[d.join("yeni.txt")], "klasör", &Progress::default());
        assert_eq!(r.failed.len(), 1);
        assert_eq!(children(&zip_list(&z).unwrap(), "klasör").len(), 2);
        assert!(!z.with_extension("carlui-yedek").exists());
        // Alt klasörden çıkar: yol kısaltılır.
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let r = zip_extract(&z, &["klasör/şiir.txt".into()], "klasör", &out, fsx::Clash::Skip, &Progress::default());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(std::fs::read_to_string(out.join("şiir.txt")).unwrap(), "ığüşöç");
        // Klasörü bütün olarak çıkar.
        let r = zip_extract(&z, &["klasör".into()], "", &out, fsx::Clash::Skip, &Progress::default());
        assert!(r.failed.is_empty());
        assert!(out.join("klasör/yeni.txt").exists());
        // Tek dosyayı açmak için.
        let one = zip_take(&z, "klasör/şiir.txt", &Progress::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "ığüşöç");
        let _ = std::fs::remove_dir_all(temp_for(&z));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Paralel öbekler, akıtılan büyük dosya ve saklanan (Stored) biçimler:
    /// sıra korunur, içerik bire bir geri çıkar.
    #[test]
    fn zip_parallel_and_stored() {
        let d = tmp("par");
        let src = d.join("src");
        for i in 0..40 {
            let sub = src.join(format!("d{:02}", i % 5));
            std::fs::create_dir_all(&sub).unwrap();
            std::fs::write(sub.join(format!("f{i:02}.txt")), format!("satır {i}\n").repeat(500 + i)).unwrap();
        }
        // İçerik belirler, ad değil: rastgele "foto" saklanır, metin dolu ".7z" küçültülür.
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let noise: Vec<u8> = (0..300_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        std::fs::write(src.join("foto.jpg"), &noise).unwrap();
        std::fs::write(src.join("sahte.7z"), "düz metin satırı\n".repeat(20_000)).unwrap();
        let big: Vec<u8> = (0..(BIG as usize + 4096)).map(|i| (i % 251) as u8).collect();
        std::fs::write(src.join("büyük.bin"), &big).unwrap();
        let z = d.join("a.zip");
        let r = create_zip(&z, std::slice::from_ref(&src), &Progress::default());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(r.ok, 43);
        let mut a = zip::ZipArchive::new(std::fs::File::open(&z).unwrap()).unwrap();
        let names: Vec<String> = (0..a.len()).map(|i| a.by_index_raw(i).unwrap().name().unwrap().to_string()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted, "sıra tek iş parçacıklı yazımla aynı olmalı");
        assert_eq!(a.by_name("src/foto.jpg").unwrap().compression(), zip::CompressionMethod::Stored);
        assert_eq!(a.by_name("src/sahte.7z").unwrap().compression(), zip::CompressionMethod::Deflated);
        assert_eq!(a.by_name("src/d00/f00.txt").unwrap().compression(), zip::CompressionMethod::Deflated);
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let r = zip_extract(&z, &[String::new()], "", &out, fsx::Clash::Skip, &Progress::default());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(std::fs::read(out.join("src/büyük.bin")).unwrap(), big);
        assert_eq!(std::fs::read(out.join("src/foto.jpg")).unwrap(), noise);
        assert_eq!(std::fs::read_to_string(out.join("src/d03/f13.txt")).unwrap(), "satır 13\n".repeat(513));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Elle ölçüm: `CARLUI_ZIP_BENCH=<klasör>` ve `CARLUI_ZIP_THREADS=1` ile karşılaştırın.
    #[test]
    #[ignore]
    fn zip_bench() {
        let Ok(src) = std::env::var("CARLUI_ZIP_BENCH") else { return };
        let z = std::env::temp_dir().join(format!("carlui-bench-{}.zip", std::process::id()));
        let t = std::time::Instant::now();
        let r = create_zip(&z, &[PathBuf::from(src)], &Progress::default());
        let size = std::fs::metadata(&z).map(|m| m.len()).unwrap_or(0);
        println!("ZIPBENCH {} öğe, {:.2} sn, {:.1} MB", r.ok, t.elapsed().as_secs_f64(), size as f64 / 1e6);
        let _ = std::fs::remove_file(&z);
    }

    /// Kötü niyetli adlar taşıyan zip: hiçbiri hedefin dışına ya da
    /// tehlikeli bir ada yazılmamalı, güvenli öğe yine çıkmalı.
    #[test]
    fn hostile_zip() {
        let d = tmp("evil");
        let z = d.join("kotu.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            for name in ["../kacti.txt", "..\\kacti2.txt", "/mutlak.txt", "C:/Windows/x.txt", "a/../../b.txt", "akis.txt:gizli", "CON.txt", "nul", "bosluk.pdf ", "nokta.", "fdp\u{202E}txt.exe", "iyi/dosya.txt"] {
                w.start_file(name, o).unwrap();
                w.write_all(b"x").unwrap();
            }
            w.finish().unwrap();
        }
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let r = extract_all(&z, &out, &Progress::default());
        assert_eq!(r.ok, 1, "{:?}", r);
        assert_eq!(r.failed.len(), 11, "{:?}", r.failed);
        assert!(out.join("iyi/dosya.txt").exists());
        assert!(!d.join("kacti.txt").exists() && !d.join("kacti2.txt").exists() && !d.join("b.txt").exists());
        let left: Vec<_> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn web_mark_follows() {
        let d = tmp("motw");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.txt"), "a").unwrap();
        let z = d.join("indirilen.zip");
        create_zip(&z, &[d.join("src/a.txt")], &Progress::default());
        let tag = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        std::fs::write(ads(&z), tag).unwrap();
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        extract_all(&z, &out, &Progress::default());
        assert_eq!(std::fs::read(ads(&out.join("a.txt"))).unwrap(), tag);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn seven_zip_via_tar() {
        if !tar().exists() {
            return;
        }
        let d = tmp("7z");
        std::fs::create_dir_all(d.join("src/iç")).unwrap();
        std::fs::write(d.join("src/iç/çay.txt"), "demli").unwrap();
        let out = d.join("a.7z");
        let r = create_with_tar(&out, &[d.join("src/iç")], &Progress::default());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let x = d.join("x");
        let r = extract_all(&out, &x, &Progress::default());
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(std::fs::read_to_string(x.join("iç/çay.txt")).unwrap(), "demli");
        // Ara klasör temizlendi.
        assert_eq!(std::fs::read_dir(&x).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 7-Zip kuruluysa onun varsayılanıyla (LZMA2) yapılmış 7z ve LZMA/BZip2
    /// zip'ler açılır. CARLUI_TEST_RAR verilirse o rar da denenir.
    #[test]
    fn foreign_archives() {
        let d = tmp("yabanci");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/çay.txt"), "demli çay\n".repeat(5000)).unwrap();
        let sz = Path::new(r"C:\Program Files\7-Zip\7z.exe");
        if sz.exists() {
            for (name, args) in [("a.7z", vec![]), ("p.7z", vec!["-m0=PPMd"]), ("l.zip", vec!["-tzip", "-mm=LZMA"]), ("b.zip", vec!["-tzip", "-mm=BZip2"])] {
                let out = d.join(name);
                let ok = Command::new(sz).arg("a").args(&args).arg(&out).arg(d.join("src").join("*")).creation_flags(NO_WINDOW).output().unwrap().status.success();
                assert!(ok, "{name}");
                let x = d.join(format!("x-{name}"));
                let r = extract_all(&out, &x, &Progress::default());
                assert!(r.failed.is_empty(), "{name}: {:?}", r.failed);
                assert_eq!(std::fs::read_to_string(x.join("çay.txt")).unwrap(), "demli çay\n".repeat(5000), "{name}");
            }
        }
        if let Some(rar) = std::env::var_os("CARLUI_TEST_RAR") {
            let x = d.join("x-rar");
            let r = extract_all(Path::new(&rar), &x, &Progress::default());
            assert!(r.failed.is_empty() && r.ok > 0, "{:?}", r.failed);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn names() {
        assert_eq!(kind(Path::new("a.ZIP")), Some(Kind::Zip));
        assert_eq!(kind(Path::new("a.tar.gz")), Some(Kind::Other));
        assert_eq!(kind(Path::new("a.rar")), Some(Kind::Other));
        assert_eq!(kind(Path::new("a.txt")), None);
        assert!(safe("a/b.txt") && safe("Türkçe klasör/çay (2).txt") && safe("COMPANY/conx.d/x"));
        for bad in ["../x", "/etc/x", "C:/x", "a/./b", "a:b", "con", "con.d/x", "Com1.txt", "LPT9", "x.txt ", "x.", "a//b", "x\u{202E}y"] {
            assert!(!safe(bad), "{bad}");
        }
        assert!(risky("kur.EXE") && risky("a.ps1") && !risky("a.pdf"));
        assert!(deceptive("fatura.pdf.exe") && deceptive("fdp\u{202E}txt.exe") && !deceptive("setup.1.2.exe"));
    }
}
