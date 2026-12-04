//! Geri Dönüşüm Kutusu: her sürücüdeki `X:\$Recycle.Bin\<kullanıcı SID>`
//! klasörü. Silinen her öğe için iki kayıt vardır: `$Rxxxxxx.uzantı` öğenin
//! kendisi, `$Ixxxxxx.uzantı` ise eski yolu, boyutu ve silinme zamanı.
//! Geri yükleme `$R`'yi eski yerine taşır (kutu aynı birimde olduğundan
//! yalnızca yeniden adlandırma) ve `$I`'yı siler.

use crate::fsx::{self, Entry, Report};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER},
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
        UI::Shell::*,
    },
};

/// Bu kullanıcının SID'i metin olarak ("S-1-5-21-…").
fn sid() -> Option<&'static str> {
    static S: OnceLock<Option<String>> = OnceLock::new();
    S.get_or_init(|| unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut len);
        // u64 tampon: TOKEN_USER hizası için.
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let ok = len > 0 && GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), len, &mut len).is_ok();
        let _ = CloseHandle(tok);
        if !ok {
            return None;
        }
        // SAFETY: GetTokenInformation başarılı; tamponun başında TOKEN_USER var
        // ve Sid aynı tamponun içini gösterir.
        let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        if sid.0.is_null() {
            return None;
        }
        let mut p = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut p).ok()?;
        let s = p.to_string().ok();
        let _ = LocalFree(HLOCAL(p.0 as _));
        s
    })
    .as_deref()
}

/// Kutunun bulunabileceği klasörler (sabit ve çıkarılabilir sürücüler).
fn bins() -> Vec<PathBuf> {
    let Some(sid) = sid() else { return Vec::new() };
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let root = format!("{}:\\", (b'A' + i as u8) as char);
            let kind = unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) };
            matches!(kind, 2 | 3).then(|| PathBuf::from(root).join("$Recycle.Bin").join(sid))
        })
        .filter(|p| p.is_dir())
        .collect()
}

/// `$I` dosyasının içeriği: (boyut, silinme zamanı, eski yol).
fn parse_info(b: &[u8]) -> Option<(u64, u64, PathBuf)> {
    let u64_at = |o: usize| b.get(o..o + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap()));
    let version = u64_at(0)?;
    let size = u64_at(8)?;
    let when = u64_at(16)?;
    let units: Vec<u16> = match version {
        // Windows Vista–8.1: 260 karakterlik sabit alan.
        1 => b.get(24..24 + 520)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(),
        // Windows 10+: önce karakter sayısı (sondaki sıfır dahil).
        2 => {
            let n = u32::from_le_bytes(b.get(24..28)?.try_into().ok()?) as usize;
            b.get(28..28 + n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
        }
        _ => return None,
    };
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    if end == 0 {
        return None;
    }
    Some((size, when, PathBuf::from(String::from_utf16_lossy(&units[..end]))))
}

/// `$Rxxx.ext` → `$Ixxx.ext`.
fn info_of(r: &Path) -> Option<PathBuf> {
    let name = r.file_name()?.to_string_lossy();
    let rest = name.strip_prefix("$R")?;
    Some(r.with_file_name(format!("$I{rest}")))
}

/// Kutudaki öğeler. `path` diskteki `$R` öğesi, `orig` eski yolu, `mtime`
/// silinme zamanıdır.
pub fn list() -> std::result::Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for bin in bins() {
        let Ok(rd) = std::fs::read_dir(&bin) else { continue };
        for e in rd.flatten() {
            let r = e.path();
            if !e.file_name().to_string_lossy().starts_with("$R") {
                continue;
            }
            let Some((size, when, orig)) = info_of(&r).and_then(|i| std::fs::read(i).ok()).and_then(|b| parse_info(&b)) else { continue };
            let dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let name = orig.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| orig.display().to_string());
            out.push(Entry { name, path: r, dir, size, mtime: when, orig: Some(orig), ..Default::default() });
        }
    }
    Ok(out)
}

/// Öğeleri eski yerlerine taşır; yer doluysa "ad (2)" gibi yeni ad alır.
pub fn restore(items: &[Entry]) -> Report {
    let mut rep = Report::default();
    for e in items {
        let Some(orig) = &e.orig else { continue };
        if let Some(par) = orig.parent() {
            if let Err(err) = std::fs::create_dir_all(par) {
                rep.fail(orig, err);
                continue;
            }
        }
        let dest = if orig.exists() { fsx::unique(orig) } else { orig.clone() };
        match std::fs::rename(&e.path, &dest) {
            Ok(()) => {
                if let Some(i) = info_of(&e.path) {
                    let _ = std::fs::remove_file(i);
                }
                notify(&dest, e.dir);
                rep.made.push(dest);
                rep.ok += 1;
            }
            Err(err) => rep.fail(orig, err),
        }
    }
    rep
}

/// Öğeleri kalıcı olarak siler.
pub fn purge(items: &[Entry]) -> Report {
    let mut rep = Report::default();
    for e in items {
        let res = if e.dir { std::fs::remove_dir_all(&e.path) } else { std::fs::remove_file(&e.path) };
        match res {
            Ok(()) => {
                if let Some(i) = info_of(&e.path) {
                    let _ = std::fs::remove_file(i);
                }
                rep.ok += 1;
            }
            Err(err) => rep.fail(e.orig.as_deref().unwrap_or(&e.path), err),
        }
    }
    rep
}

/// Kutuyu boşaltır (tüm sürücülerde).
pub fn empty() -> Report {
    let mut rep = Report::default();
    let n = list().map(|v| v.len()).unwrap_or(0);
    let r = unsafe { SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
    match r {
        Ok(()) => rep.ok = n,
        // Zaten boşsa da hata dönebilir.
        Err(e) if n > 0 => rep.fail(Path::new("$Recycle.Bin"), e),
        Err(_) => {}
    }
    rep
}

/// Gezgin ve masaüstü yeni öğeyi hemen görsün.
fn notify(p: &Path, dir: bool) {
    let h = HSTRING::from(p.as_os_str());
    unsafe { SHChangeNotify(if dir { SHCNE_MKDIR } else { SHCNE_CREATE }, SHCNF_PATHW, Some(h.as_ptr() as _), None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v2(path: &str, size: u64, when: u64) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(2u64.to_le_bytes());
        b.extend(size.to_le_bytes());
        b.extend(when.to_le_bytes());
        let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
        b.extend((w.len() as u32).to_le_bytes());
        for c in w {
            b.extend(c.to_le_bytes());
        }
        b
    }

    #[test]
    fn parses_v2() {
        let (s, t, p) = parse_info(&v2(r"C:\Users\a\Masaüstü\not.txt", 42, 7)).unwrap();
        assert_eq!((s, t), (42, 7));
        assert_eq!(p, PathBuf::from(r"C:\Users\a\Masaüstü\not.txt"));
    }

    #[test]
    fn parses_v1() {
        let mut b = Vec::new();
        b.extend(1u64.to_le_bytes());
        b.extend(5u64.to_le_bytes());
        b.extend(9u64.to_le_bytes());
        let mut w: Vec<u16> = r"D:\x.bin".encode_utf16().collect();
        w.resize(260, 0);
        for c in w {
            b.extend(c.to_le_bytes());
        }
        assert_eq!(parse_info(&b).unwrap(), (5, 9, PathBuf::from(r"D:\x.bin")));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_info(&[0; 10]).is_none());
        assert!(parse_info(&v2("", 1, 1)).is_none());
        let mut b = v2(r"C:\a", 1, 1);
        b.truncate(30);
        assert!(parse_info(&b).is_none());
    }

    #[test]
    fn info_name() {
        assert_eq!(info_of(Path::new(r"C:\$Recycle.Bin\S\$RAB12CD.txt")).unwrap(), PathBuf::from(r"C:\$Recycle.Bin\S\$IAB12CD.txt"));
        assert!(info_of(Path::new(r"C:\x\a.txt")).is_none());
    }
}
