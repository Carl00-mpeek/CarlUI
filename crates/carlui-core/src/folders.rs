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
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)) };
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
}
