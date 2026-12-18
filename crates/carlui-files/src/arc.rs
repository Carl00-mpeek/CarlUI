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
//!
//! Dosyalar:
//! - `names`: Arşivdeki adların denetimi: güvensiz yol, riskli ve yanıltıcı uzantı
//! - `webmark`: Bağlantı denetimi ve Web işareti (Zone.Identifier) aktarımı
//! - `external`: zip dışındaki arşivler: tar.exe, rar ve 7z
//! - `zip_read`: zip okuma: listeleme ve çıkarma
//! - `zip_write`: zip yazma: yeni arşiv ve var olana ekleme

use crate::fsx::{self, Entry, Progress, Report, ATTR_REPARSE};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::Ordering,
};

mod external;
mod names;
mod webmark;
mod zip_read;
mod zip_write;
use external::*;
pub use names::*;
pub use webmark::*;
pub use zip_read::*;
pub use zip_write::*;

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
mod tests;
