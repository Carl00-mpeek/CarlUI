//! Hızlı Erişim: dock'taki yığın ile Carl Dosyalar'ın sol menüsü aynı listeyi
//! paylaşır. Öğeler `%APPDATA%\CarlUI\Hızlı Erişim` klasöründe kısayol (.lnk)
//! olarak durur; Gezgin'den sürükleyip bırakarak da düzenlenebilir. İlk
//! açılışta Masaüstü, Belgeler, İndirilenler ve Resimler kısayollarıyla dolar.
//! Dosyalar'da sabitlenen klasör buraya kısayol olarak eklenir, dock'a eklenen
//! klasör de Dosyalar'ın sol menüsünde görünür.

use std::path::{Path, PathBuf};
use windows::{
    core::*,
    Win32::{
        Storage::FileSystem::WIN32_FIND_DATAW,
        System::Com::*,
        UI::Shell::{Common::ITEMIDLIST, *},
    },
};

/// Hızlı Erişim klasörü; yoksa oluşturulur ve varsayılan klasörlerle doldurulur.
pub fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?.join("CarlUI");
    let d = base.join(t!("Hızlı Erişim", "Quick Access"));
    if !d.is_dir() {
        std::fs::create_dir_all(&d).ok()?;
        for name in ["desktop", "documents", "downloads", "pictures"] {
            if let Some(p) = crate::win::stack_dir(name) {
                add_to(&d, &p.display().to_string());
            }
        }
    }
    Some(d)
}

/// Bir klasörü, dosyayı ya da uygulamayı (exe, .lnk ya da
/// `shell:AppsFolder\<AUMID>`) Hızlı Erişim'e ekler. Başarılıysa true.
pub fn add(target: &str) -> bool {
    dir().is_some_and(|d| add_to(&d, target))
}

fn add_to(d: &Path, target: &str) -> bool {
    if target.is_empty() {
        return false;
    }
    // Hazır kısayol: kopyalanır (simgesi ve argümanlarıyla).
    if target.to_lowercase().ends_with(".lnk") {
        let p = Path::new(target);
        let Some(name) = p.file_name() else { return false };
        return std::fs::copy(p, unique(d, &name.to_string_lossy())).is_ok();
    }
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(target), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
            return false;
        }
        let name = SHCreateItemFromIDList::<IShellItem>(pidl)
            .and_then(|i| i.GetDisplayName(SIGDN_NORMALDISPLAY))
            .map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            })
            .unwrap_or_default();
        let ok = (|| -> Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetIDList(pidl)?;
            let name = if name.is_empty() { Path::new(target).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Kısayol".into()) } else { name };
            let file = unique(d, &format!("{}.lnk", clean(&name)));
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(file.as_os_str()), true)
        })()
        .is_ok();
        CoTaskMemFree(Some(pidl as _));
        ok
    }
}

/// Dosya adında olamayacak karakterleri atar.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect::<String>().trim().to_string()
}

/// Aynı adlı dosya varsa "ad (2).lnk" gibi boş bir ad bulur.
fn unique(d: &Path, file: &str) -> PathBuf {
    let p = d.join(file);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match file.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (file.to_string(), String::new()),
    };
    (2..100).map(|n| d.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(p)
}

/// Hızlı Erişim'deki öğeler, ada göre (kullanıcının düzeni; zamana göre değil).
pub fn items(d: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(d) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| !n.to_string_lossy().eq_ignore_ascii_case("desktop.ini")))
        .collect();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    v.truncate(40);
    v
}

/// Kısayolun (.lnk) gösterdiği dosya sistemi yolu (uygulama kısayolunda boş olabilir).
/// COM'un bu iş parçacığında açılmış olması gerekir.
pub fn target(lnk: &Path) -> Option<PathBuf> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        let mut fd = WIN32_FIND_DATAW::default();
        link.GetPath(&mut buf, &mut fd, SLGP_RAWPATH.0 as u32).ok()?;
        let s = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
        if s.is_empty() {
            return None;
        }
        Some(PathBuf::from(expand(&s)))
    }
}

/// `%USERPROFILE%\Desktop` gibi yollardaki ortam değişkenlerini açar.
fn expand(s: &str) -> String {
    let parts: Vec<&str> = s.split('%').collect();
    if parts.len() < 3 {
        return s.to_string();
    }
    let mut out = String::from(parts[0]);
    let mut i = 1;
    while i < parts.len() {
        // Tek kalan parça kapanmamış bir yüzde: olduğu gibi kalır.
        if i + 1 >= parts.len() {
            out.push('%');
            out.push_str(parts[i]);
            break;
        }
        match std::env::var(parts[i]) {
            Ok(v) if !parts[i].is_empty() => out.push_str(&v),
            _ => {
                out.push('%');
                out.push_str(parts[i]);
                out.push('%');
            }
        }
        out.push_str(parts[i + 1]);
        i += 2;
    }
    out
}

/// Hızlı Erişim'deki klasörler (kısayolların hedefleri), dock'taki sırayla.
pub fn folders() -> Vec<PathBuf> {
    let Some(d) = dir() else { return Vec::new() };
    items(&d)
        .into_iter()
        .filter_map(|p| if p.is_dir() { Some(p) } else if is_lnk(&p) { target(&p).filter(|t| t.is_dir()) } else { None })
        .collect()
}

/// Bir klasörü Hızlı Erişim'den çıkarır: onu gösteren kısayollar silinir.
/// Biri silindiyse true.
pub fn remove(folder: &Path) -> bool {
    let Some(d) = dir() else { return false };
    let mut any = false;
    for p in items(&d) {
        if is_lnk(&p) && target(&p).is_some_and(|t| same(&t, folder)) {
            any |= std::fs::remove_file(&p).is_ok();
        }
    }
    any
}

/// Klasör Hızlı Erişim'de mi (kısayolu var mı)?
pub fn contains(folder: &Path) -> bool {
    folders().iter().any(|t| same(t, folder))
}

fn is_lnk(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// İki yol aynı yeri mi gösteriyor (büyük/küçük harf ve sondaki ayraç önemsiz).
fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    n(a) == n(b)
}
