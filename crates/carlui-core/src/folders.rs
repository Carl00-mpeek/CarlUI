//! Bu modül "klasörler Gezgin yerine Carl Dosyalar'da açılsın" ayarını şu
//! yöntemle çözüyor: HKCU\Software\Classes altında Directory ve Drive için
//! "CarlFiles" adlı bir fiil yazılır ve shell'in varsayılan fiili o yapılır.
//! Yönetici izni gerekmez, yalnız bu kullanıcıyı etkiler; kapatınca yazılan
//! her şey silinir ve Gezgin eski hâline döner.

use std::path::Path;
use windows::{
    core::*,
    Win32::{
        System::Registry::*,
        UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST},
    },
};

const VERB: &str = "CarlFiles";
const CLASSES: [&str; 2] = [r"Software\Classes\Directory\shell", r"Software\Classes\Drive\shell"];

fn get(key: &str, name: &str) -> Option<String> {
    get_in(HKEY_CURRENT_USER, key, name)
}

fn get_in(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)) };
    if r.is_err() {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

fn set(key: &str, name: &str, val: &str) -> bool {
    let w: Vec<u16> = val.encode_utf16().chain(Some(0)).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(w.as_ptr() as _), (w.len() * 2) as u32).is_ok() }
}

/// Klasörler şu an Carl Dosyalar'da mı açılıyor?
pub fn is_default() -> bool {
    CLASSES.iter().all(|c| get(c, "").as_deref() == Some(VERB) && get(&format!(r"{c}\{VERB}\command"), "").is_some())
}

/// Ayarı açar ya da kapatır. `exe`: carlui-files.exe'nin tam yolu.
pub fn set_default(exe: &Path, on: bool) -> bool {
    let mut ok = true;
    for c in CLASSES {
        let verb = format!(r"{c}\{VERB}");
        if on {
            let exe = exe.display();
            ok &= set(&verb, "", "Carl Dosyalar'da aç");
            ok &= set(&verb, "Icon", &format!("{exe},0"));
            ok &= set(&format!(r"{verb}\command"), "", &format!("\"{exe}\" \"%1\""));
            ok &= set(c, "", VERB);
        } else {
            // Varsayılan fiil başkasınınsa dokunulmaz.
            if get(c, "").as_deref() == Some(VERB) {
                unsafe {
                    let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(c), w!(""));
                }
            }
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(verb.as_str()));
            }
        }
    }
    if !on {
        ok = !is_default();
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    crate::info!("klasör varsayılanı Carl Dosyalar: {on} (ok={ok})");
    ok
}

// ------------------------------------------------------------------ arşivler

/// Carl Dosyalar'a yönlendirilebilen arşiv türleri.
pub const ARCHIVES: [&str; 8] = [".zip", ".rar", ".7z", ".tar", ".gz", ".tgz", ".bz2", ".xz"];
const ARC_PROG: &str = "CarlUI.Files.Archive";
/// Açmadan önce uzantının HKCU'daki varsayılanı (kapatınca geri yazılır).
const PREV: &str = r"Software\CarlUI\Files\PrevAssoc";

fn prog(ext: &str) -> String {
    format!("{ARC_PROG}{ext}")
}

/// Uzantı için Windows'ta kullanıcının "Her zaman bununla aç" seçimi.
fn user_choice(ext: &str) -> Option<String> {
    get(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"), "ProgId").filter(|p| !p.is_empty())
}

/// Arşivler şu an Carl Dosyalar'da mı açılıyor (.zip ile bakılır)?
pub fn archives_default() -> bool {
    get(r"Software\Classes\.zip", "").as_deref() == Some(prog(".zip").as_str())
}

/// Windows'ta başka bir uygulama "her zaman" seçilmiş olduğu için bu ayarın
/// geçemediği uzantılar. Bunlar Varsayılan uygulamalar'dan elle değiştirilir.
pub fn archives_blocked() -> Vec<&'static str> {
    ARCHIVES.iter().copied().filter(|e| user_choice(e).is_some_and(|p| p != prog(e))).collect()
}

/// Arşivleri Carl Dosyalar'a yönlendirir ya da eski hâline getirir. Simge,
/// uzantının Windows'taki simgesi olarak kalır (yoksa sıkıştırılmış klasör).
pub fn set_archives(exe: &Path, on: bool) -> bool {
    let mut ok = true;
    let zipfldr = format!(r"{}\System32\zipfldr.dll", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
    for ext in ARCHIVES {
        let p = prog(ext);
        let own = format!(r"Software\Classes\{ext}");
        if on {
            let cur = get(&own, "");
            if cur.as_deref() != Some(p.as_str()) {
                ok &= set(PREV, ext, cur.as_deref().unwrap_or(""));
            }
            // Şimdiki türün adı ve simgesi korunur.
            let old = user_choice(ext).or_else(|| get_in(HKEY_CLASSES_ROOT, ext, "")).filter(|o| !o.is_empty() && *o != p);
            let icon = old.as_deref().and_then(|o| get_in(HKEY_CLASSES_ROOT, &format!(r"{o}\DefaultIcon"), "")).filter(|i| !i.is_empty() && !i.contains("%1")).unwrap_or_else(|| zipfldr.clone());
            let name = old.as_deref().and_then(|o| get_in(HKEY_CLASSES_ROOT, o, "")).filter(|n| !n.is_empty()).unwrap_or_else(|| crate::t!("Arşiv", "Archive").into());
            let key = format!(r"Software\Classes\{p}");
            let exe = exe.display();
            ok &= set(&key, "", &name);
            ok &= set(&format!(r"{key}\DefaultIcon"), "", &icon);
            // Sağ tık menüsü değişmesin: üstteki eylem Windows'un kendi "Aç"ı
            // kalır (kendi etiketi yok) ve "Birlikte aç" listesine eklenmez.
            ok &= set(&format!(r"{key}\shell\open\command"), "", &format!("\"{exe}\" \"%1\""));
            ok &= set(&own, "", &p);
        } else {
            if get(&own, "").as_deref() == Some(p.as_str()) {
                match get(PREV, ext).filter(|v| !v.is_empty()) {
                    Some(v) => ok &= set(&own, "", &v),
                    None => unsafe {
                        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(own.as_str()), w!(""));
                    },
                }
            }
            unsafe {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"{own}\OpenWithProgids")), &HSTRING::from(p.as_str()));
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"Software\Classes\{p}")));
            }
        }
    }
    if !on {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(PREV));
        }
        ok = !archives_default();
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    crate::info!("arşiv varsayılanı Carl Dosyalar: {on} (ok={ok})");
    ok
}

// ------------------------------------------------- Gezgin'de "sıkıştır" menüsü

const COMPRESS: [&str; 2] = [r"Software\Classes\*\shell\CarlCompress", r"Software\Classes\Directory\shell\CarlCompress"];

/// Gezgin'in sağ tık menüsünde "Carl Dosyalar ile sıkıştır" var mı?
pub fn compress_menu() -> bool {
    COMPRESS.iter().all(|c| get(&format!(r"{c}\shell\1zip\command"), "").is_some())
}

/// Dosya ve klasörlerin sağ tık menüsüne ZIP / 7z / RAR alt menüsünü ekler ya
/// da kaldırır. Yalnız bu kullanıcı için; yönetici izni gerekmez.
pub fn set_compress_menu(exe: &Path, on: bool) -> bool {
    let mut ok = true;
    for c in COMPRESS {
        // Önceki hâlinden artık satır kalmasın.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(c));
        }
        if !on {
            continue;
        }
        let exe = exe.display();
        ok &= set(c, "MUIVerb", crate::t!("Carl Dosyalar ile sıkıştır", "Compress with Carl Files"));
        ok &= set(c, "Icon", &format!("{exe},0"));
        // Boş SubCommands: alt menü bu anahtarın "shell" dalından okunur.
        ok &= set(c, "SubCommands", "");
        // Olağan sınır 15 öğedir; çok seçimde de görünsün.
        ok &= set(c, "MultiSelectModel", "Player");
        for (key, name, fmt) in [("1zip", "ZIP", "zip"), ("27z", "7z", "7z"), ("3rar", "RAR", "rar")] {
            let k = format!(r"{c}\shell\{key}");
            ok &= set(&k, "MUIVerb", name);
            ok &= set(&k, "MultiSelectModel", "Player");
            ok &= set(&format!(r"{k}\command"), "", &format!("\"{exe}\" --compress {fmt} \"%1\""));
        }
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    crate::info!("sağ tık sıkıştırma menüsü: {on} (ok={ok})");
    ok
}

/// Kurulu WinRAR'ın komut satırı aracı.
pub fn rar_exe() -> Option<std::path::PathBuf> {
    const APP: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\WinRAR.exe";
    let reg = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().filter_map(|r| get_in(r, APP, "")).filter_map(|p| Path::new(p.trim_matches('"')).parent().map(Path::to_path_buf));
    let dirs = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(std::env::var_os).map(|d| Path::new(&d).join("WinRAR"));
    reg.chain(dirs).map(|d| d.join("Rar.exe")).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerçek kayıt defterine yazar; elle çalıştırılır (`--ignored`).
    #[test]
    #[ignore]
    fn on_then_off() {
        let exe = Path::new(r"C:\X\carlui-files.exe");
        assert!(set_default(exe, true));
        assert!(is_default());
        assert_eq!(get(&format!(r"{}\{VERB}\command", CLASSES[0]), "").as_deref(), Some(r#""C:\X\carlui-files.exe" "%1""#));
        assert!(set_default(exe, false));
        assert!(!is_default());
        assert_eq!(get(CLASSES[0], ""), None);
    }

    #[test]
    #[ignore]
    fn archives_on_then_off() {
        let exe = Path::new(r"C:\X\carlui-files.exe");
        assert!(set_archives(exe, true));
        assert!(archives_default());
        assert!(get(r"Software\Classes\CarlUI.Files.Archive.zip\DefaultIcon", "").is_some_and(|i| i.to_lowercase().contains("zipfldr")));
        assert!(set_archives(exe, false));
        assert!(!archives_default());
        assert_eq!(get(r"Software\Classes\.zip", ""), None);
        assert_eq!(get(r"Software\Classes\CarlUI.Files.Archive.zip", ""), None);
    }
}
