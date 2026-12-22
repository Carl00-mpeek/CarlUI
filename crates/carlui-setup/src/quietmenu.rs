//! Bu modül "CarlUI sağ tık menüsüne hiçbir şey eklemesin" sorununu, eski
//! sürümlerin ve Windows'un bıraktığı izleri temizleyerek çözüyor. Kurulum
//! artık "Birlikte aç" listelerine yazmıyor; bu modül önceki kurulumlardan
//! kalanları siler (kullanıcının Ayarlar'dan açtığı "Carl Dosyalar ile sıkıştır"
//! menüsüne dokunmaz):
//!
//! - Office, Fotoğraflar ve arşiv ProgID'lerinin uzantıların `OpenWithProgids`
//!   listelerindeki kayıtları ve `Applications\<exe>\SupportedTypes`,
//! - arşivlerdeki "Carl Dosyalar'da aç" etiketi (üstteki eylem "Aç" olur),
//! - Gezgin'in uzantı başına "son kullanılanlar" listesindeki (FileExts\
//!   OpenWithList / OpenWithProgids) CarlUI uygulamaları.
//!
//! Dosyaların CarlUI'da açılması (varsayılan uygulama seçimi) değişmez;
//! yalnızca HKCU'daki, CarlUI'a ait değerler silinir.

use crate::{office, photos, shell};
use windows::{
    core::*,
    Win32::{Foundation::*, System::Registry::*, UI::Shell::*},
};

const FILE_EXTS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts";
const ARC_PROG: &str = "CarlUI.Files.Archive";

fn classes(sub: &str) -> String {
    format!(r"Software\Classes\{sub}")
}

/// HKCU altındaki bir anahtarın alt anahtar adları.
fn subkeys(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), 0, KEY_READ, &mut k) != ERROR_SUCCESS {
            return out;
        }
        let mut i = 0;
        loop {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            if RegEnumKeyExW(k, i, PWSTR(buf.as_mut_ptr()), &mut len, None, PWSTR::null(), None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            i += 1;
        }
        let _ = RegCloseKey(k);
    }
    out
}

/// HKCU altındaki bir anahtarın değer adları.
fn value_names(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), 0, KEY_READ, &mut k) != ERROR_SUCCESS {
            return out;
        }
        let mut i = 0;
        loop {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            if RegEnumValueW(k, i, PWSTR(buf.as_mut_ptr()), &mut len, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            i += 1;
        }
        let _ = RegCloseKey(k);
    }
    out
}

/// "carlui-photos.exe" gibi bir CarlUI uygulaması mı?
fn is_carlui_exe(v: &str) -> bool {
    let v = v.trim().to_ascii_lowercase();
    let name = v.rsplit(['\\', '/']).next().unwrap_or(&v);
    name.starts_with("carlui") && name.ends_with(".exe")
}

/// `MRUList` ("cba") içinden silinen harfleri çıkarır.
fn without_letters(mru: &str, gone: &[String]) -> String {
    mru.chars().filter(|c| !gone.iter().any(|g| g.len() == 1 && g.starts_with(*c))).collect()
}

/// Gezgin'in bir uzantı için tuttuğu "Birlikte aç" geçmişinden CarlUI'ı siler.
fn clean_history(ext: &str) {
    let progids = format!(r"{FILE_EXTS}\{ext}\OpenWithProgids");
    for name in value_names(&progids) {
        if name.to_ascii_lowercase().starts_with("carlui.") {
            shell::reg_delete_value(&progids, &name);
        }
    }
    let list = format!(r"{FILE_EXTS}\{ext}\OpenWithList");
    let gone: Vec<String> = value_names(&list)
        .into_iter()
        .filter(|n| n != "MRUList" && shell::reg_get(HKEY_CURRENT_USER, &list, n).is_some_and(|v| is_carlui_exe(&v)))
        .collect();
    if gone.is_empty() {
        return;
    }
    for n in &gone {
        shell::reg_delete_value(&list, n);
    }
    if let Some(mru) = shell::reg_get(HKEY_CURRENT_USER, &list, "MRUList") {
        let _ = shell::reg_set(&list, &[("MRUList", shell::Val::Str(&without_letters(&mru, &gone)))]);
    }
}

/// CarlUI'ın sağ tık menüsündeki tüm izlerini temizler.
pub fn clean() {
    for (ext, prog, _, _) in office::TYPES {
        shell::reg_delete_value(&classes(&format!(r"{ext}\OpenWithProgids")), prog);
    }
    for ext in photos::EXTS {
        shell::reg_delete_value(&classes(&format!(r"{ext}\OpenWithProgids")), photos::PROG);
    }
    shell::reg_delete_key(&classes(&format!(r"Applications\{}\SupportedTypes", office::EXE)));
    shell::reg_delete_key(&classes(&format!(r"Applications\{}\SupportedTypes", photos::EXE)));
    for ext in carlui_core::folders::ARCHIVES {
        let prog = format!("{ARC_PROG}{ext}");
        shell::reg_delete_value(&classes(&format!(r"{ext}\OpenWithProgids")), &prog);
        // Varsayılan değeri (etiketi) silinir; komut kalır.
        shell::reg_delete_value(&classes(&format!(r"{prog}\shell\open")), "");
    }
    for ext in subkeys(FILE_EXTS) {
        clean_history(&ext);
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carlui_exe_tanir() {
        assert!(is_carlui_exe("carlui-vault.exe"));
        assert!(is_carlui_exe(r"C:\x\CarlUI-Photos.EXE"));
        assert!(!is_carlui_exe("notepad.exe"));
        assert!(!is_carlui_exe("carlui.dll"));
    }

    #[test]
    fn mru_harfleri() {
        assert_eq!(without_letters("cab", &["a".into()]), "cb");
        assert_eq!(without_letters("ab", &["a".into(), "b".into()]), "");
        assert_eq!(without_letters("ab", &[]), "ab");
    }
}
