//! Bu modül "CarlUI Fotoğraflar resimleri açabilsin, ama kullanıcının
//! seçtiği görüntüleyici ezilmesin" sorununu yönetici izni istemeden çözüyor.
//! Resim türleri HKCU\Software\Classes altına tek bir ProgID ile yazılır, her
//! uzantının "Birlikte aç" listesine eklenir ve Varsayılan uygulamalar
//! sayfasına tanıtılır. Varsayılan yalnızca uzantının hiç açanı yoksa
//! (Windows 10'da çoğu zaman .dds, .jxl) CarlUI Fotoğraflar olur. Kaldırırken
//! yalnızca kendi yazdıkları silinir.

use crate::shell::{self, Val};
use std::path::Path;
use windows::Win32::{
    System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER},
    UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST},
};

pub const EXE: &str = "carlui-photos.exe";
pub const LINK: &str = "CarlUI Photos.lnk";
const PROG: &str = "CarlUI.Photos.Image";
const CAPS: &str = r"Software\CarlUI\Photos\Capabilities";
const REGISTERED: &str = r"Software\RegisteredApplications";
const APP_NAME: &str = "CarlUI Photos";

const EXTS: [&str; 39] = [".jpg", ".jpeg", ".jpe", ".jfif", ".png", ".bmp", ".dib", ".gif", ".tif", ".tiff", ".ico", ".webp", ".heic", ".heif", ".avif", ".jxr", ".wdp", ".hdp", ".dds", ".jxl", ".mp4", ".m4v", ".mov", ".mkv", ".webm", ".avi", ".wmv", ".mpg", ".mpeg", ".ts", ".m2ts", ".mts", ".3gp", ".mp3", ".wav", ".flac", ".m4a", ".aac", ".wma"];

fn classes(sub: &str) -> String {
    format!(r"Software\Classes\{sub}")
}

/// Resim türlerini kaydeder. Hepsi yazılabildiyse true.
pub fn register(dir: &Path) -> bool {
    let exe = dir.join(EXE).display().to_string();
    let icon = format!("{exe},0");
    let open = format!("\"{exe}\" \"%1\"");
    let name = carlui_core::t!("Resim, video ya da şarkı", "Image, video or song");
    let mut ok = shell::reg_set(&classes(PROG), &[("", Val::Str(name)), ("FriendlyTypeName", Val::Str(name))]);
    ok &= shell::reg_set(&classes(&format!(r"{PROG}\DefaultIcon")), &[("", Val::Str(&icon))]);
    ok &= shell::reg_set(&classes(&format!(r"{PROG}\shell\open\command")), &[("", Val::Str(&open))]);
    for ext in EXTS {
        ok &= shell::reg_set(&classes(&format!(r"{ext}\OpenWithProgids")), &[(PROG, Val::Str(""))]);
        if shell::reg_get(HKEY_CLASSES_ROOT, ext, "").is_none_or(|v| v.is_empty()) {
            ok &= shell::reg_set(&classes(ext), &[("", Val::Str(PROG))]);
        }
        ok &= shell::reg_set(&format!(r"{CAPS}\FileAssociations"), &[(ext, Val::Str(PROG))]);
        ok &= shell::reg_set(&classes(&format!(r"Applications\{EXE}\SupportedTypes")), &[(ext, Val::Str(""))]);
    }
    let desc = carlui_core::t!("Hızlı fotoğraf, video ve müzik görüntüleyici: JPEG, PNG, HEIC, WebP, JPEG XL, DDS, GIF, MP4, MP3 ve daha fazlası", "Fast photo, video and music viewer: JPEG, PNG, HEIC, WebP, JPEG XL, DDS, GIF, MP4, MP3 and more");
    ok &= shell::reg_set(CAPS, &[("ApplicationName", Val::Str(APP_NAME)), ("ApplicationDescription", Val::Str(desc)), ("ApplicationIcon", Val::Str(&icon))]);
    ok &= shell::reg_set(REGISTERED, &[(APP_NAME, Val::Str(CAPS))]);
    ok &= shell::reg_set(&classes(&format!(r"Applications\{EXE}")), &[("FriendlyAppName", Val::Str(APP_NAME))]);
    ok &= shell::reg_set(&classes(&format!(r"Applications\{EXE}\shell\open\command")), &[("", Val::Str(&open))]);
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    ok
}

/// Kurucunun yazdığı resim türü kayıtlarını siler.
pub fn unregister() {
    for ext in EXTS {
        shell::reg_delete_value(&classes(&format!(r"{ext}\OpenWithProgids")), PROG);
        if shell::reg_get(HKEY_CURRENT_USER, &classes(ext), "").is_some_and(|v| v == PROG) {
            shell::reg_delete_value(&classes(ext), "");
        }
    }
    shell::reg_delete_key(&classes(PROG));
    shell::reg_delete_key(&classes(&format!(r"Applications\{EXE}")));
    shell::reg_delete_value(REGISTERED, APP_NAME);
    shell::reg_delete_key(r"Software\CarlUI\Photos");
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
