//! Arşivler. Zip kendi kodumuzla okunur ve yazılır: içine girilir, seçilen
//! öğeler çıkarılır, sürüklenen dosyalar eklenir. Rar resmî UnRAR koduyla,
//! 7z saf Rust çözücüyle; tar, gz, iso, cab… Windows'un `tar.exe`'siyle
//! (libarchive) açılır: arşiv geçici klasöre bir kez çıkarılır ve salt okunur
//! gezilir. 7z oluşturmak `tar.exe` ile; rar oluşturmak yalnızca kurulu
//! WinRAR'ın `Rar.exe`'siyle (biçim kapalı, başka sıkıştırıcısı yok).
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
//! - `zip_write`: zip yazma: yeni arşiv, var olana ekleme ve öğe yenileme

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
    prog.set_current(&out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let mut args: Vec<std::ffi::OsString> = vec!["-a".into(), "-cf".into(), out.into()];
    // Masaüstü iki klasörü birleştirir: öğeler farklı yerlerden gelebilir.
    let mut at = None;
    for p in files {
        let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else { continue };
        if at != Some(dir) {
            args.extend(["-C".into(), dir.into()]);
            at = Some(dir);
        }
        // "-x" seçenek, "@x" arşiv sayılmasın.
        let odd = name.to_string_lossy().starts_with(['-', '@']);
        args.push(if odd { Path::new(".").join(name).into() } else { name.to_os_string() });
    }
    if at.is_none() {
        return rep;
    }
    let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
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

pub fn no_rar() -> &'static str {
    t!(
        "RAR oluşturmak için WinRAR kurulu olmalı. RAR kapalı bir biçimdir; yalnızca WinRAR sıkıştırabilir. ZIP ya da 7z kullanabilirsiniz.",
        "Creating RAR files needs WinRAR installed. RAR is a closed format that only WinRAR can write. You can use ZIP or 7z instead."
    )
}

/// Rar oluşturur (kurulu WinRAR'ın komut satırı aracıyla).
fn create_rar(out: &Path, files: &[PathBuf], prog: &Progress) -> Report {
    let mut rep = Report::default();
    let Some(exe) = carlui_core::folders::rar_exe() else {
        rep.failed.push(no_rar().into());
        return rep;
    };
    prog.set_current(&out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let mut cmd = Command::new(exe);
    // -ep1: üst klasörler arşive yazılmaz; -idq: sessiz; -y: soru sorma.
    cmd.args(["a", "-ep1", "-idq", "-y", "--"]).arg(out).args(files);
    match run_child(cmd, "Rar.exe", prog, Some(out)) {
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

/// Uzantısına göre yeni arşiv oluşturur.
pub fn create(out: &Path, files: &[PathBuf], prog: &Progress) -> Report {
    match ext_of(out).as_str() {
        "zip" => create_zip(out, files, prog),
        "rar" => create_rar(out, files, prog),
        _ => create_with_tar(out, files, prog),
    }
}

/// `dir` içinde kullanılmayan arşiv adı: tek öğede onun, çoklu seçimde klasörün adı.
pub fn new_name(dir: &Path, files: &[PathBuf], ext: &str) -> PathBuf {
    let text = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty());
    let stem = match files {
        // Klasör adındaki nokta uzantı değildir ("v1.2").
        [one] if one.is_dir() => text(one.file_name()),
        [one] => text(one.file_stem()),
        _ => text(dir.file_name()),
    };
    fsx::unique(&dir.join(format!("{}.{ext}", stem.unwrap_or_else(|| "arsiv".into()))))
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
    // Farklı klasörlerdeki aynı adlı dosyalar birbirinin üstüne yazmasın.
    let dir = temp_for(file).join("tek").join(format!("{:016x}", fnv(inner)));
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
    std::env::temp_dir().join("CarlUI-files").join(format!("{:016x}", fnv(&key)))
}

/// FNV-1a: kararlı ve bağımlılıksız.
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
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
