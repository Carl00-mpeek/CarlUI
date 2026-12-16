//! Bu modül "başka bir uygulamanın Aç/Kaydet kutusunu dışarıdan doldurmak"
//! sorununu çözüyor: kutunun sürecine kod sokmadan pencere ağacındaki dosya
//! adı alanını (denetim kimliği 0x47C) ve onay düğmesini (IDOK) bulur.
//! Ana süreç kutunun yanına "Carl ile seç" düğmesini koymak, Carl Dosyalar da
//! seçilen yolu kutuya yazıp onaylamak için kullanır.

use crate::win::class_name;
use windows::{
    core::HSTRING,
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
};

/// cmb13: "Dosya adı" birleşik kutusu (klasör seçicide "Klasör" alanı).
const NAME_ID: i32 = 0x47C;
const OK_ID: i32 = 1;

fn find(root: HWND, pred: &dyn Fn(HWND) -> bool) -> Option<HWND> {
    struct S<'a> {
        pred: &'a dyn Fn(HWND) -> bool,
        out: Option<HWND>,
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: lp, aşağıda EnumChildWindows'a verilen `&mut s`; çağrı süresince geçerli.
        let s = &mut *(lp.0 as *mut S);
        if (s.pred)(h) {
            s.out = Some(h);
            return false.into();
        }
        true.into()
    }
    let mut s = S { pred, out: None };
    unsafe {
        let _ = EnumChildWindows(root, Some(each), LPARAM(&mut s as *mut S as isize));
    }
    s.out
}

/// Pencere Windows'un (Vista ve sonrası) Aç/Kaydet/Klasör seç kutusu mu?
pub fn is_file_dialog(h: HWND) -> bool {
    if class_name(h) != "#32770" {
        return false;
    }
    find(h, &|c| class_name(c) == "DUIViewWndClassName").is_some() && find(h, &|c| class_name(c) == "SHELLDLL_DefView").is_some() && name_edit(h).is_some() && ok_button(h).is_some()
}

/// Kutunun onay düğmesi (Aç / Kaydet / Klasör seç).
pub fn ok_button(dlg: HWND) -> Option<HWND> {
    find(dlg, &|c| unsafe { GetDlgCtrlID(c) == OK_ID && IsWindowVisible(c).as_bool() } && class_name(c) == "Button")
}

/// Dosya adının yazıldığı düzenleme kutusu.
fn name_edit(dlg: HWND) -> Option<HWND> {
    // Kaydet kutusunda alanın kimliği yoktur: FloatNotifySink > ComboBox > Edit.
    let Some(host) = find(dlg, &|c| unsafe { GetDlgCtrlID(c) == NAME_ID }) else {
        let parent = |h: HWND| unsafe { GetParent(h).ok() }.filter(|p| !p.is_invalid());
        return find(dlg, &|c| class_name(c) == "Edit" && parent(c).is_some_and(|p| class_name(p) == "ComboBox" && parent(p).is_some_and(|g| class_name(g) == "FloatNotifySink")));
    };
    if class_name(host) == "Edit" {
        return Some(host);
    }
    find(host, &|c| class_name(c) == "Edit")
}

/// Kutunun ne istediği.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    /// Bir ya da birkaç dosya aç.
    #[default]
    Open,
    /// Dosya adı ve yer seç (Farklı kaydet).
    Save,
    /// Klasör seç.
    Folder,
}

/// Kutudan dışarıdan okunabilenler.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub kind: Kind,
    /// Dosya türü süzgeci, küçük harfli uzantılar ("png"); boş = hepsi.
    pub exts: Vec<String>,
    /// Süzgecin kutuda görünen adı ("Resimler (*.png;*.jpg)").
    pub filter: String,
    /// Kutunun o an gösterdiği klasör.
    pub dir: Option<std::path::PathBuf>,
}

/// Başka süreçteki pencerenin yazısı (sistem taşır; askıdaysa boş).
fn text_of(h: HWND) -> String {
    unsafe {
        let mut n = 0usize;
        if SendMessageTimeoutW(h, WM_GETTEXTLENGTH, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, Some(&mut n as *mut usize)).0 == 0 || n == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; n + 1];
        let mut got = 0usize;
        let _ = SendMessageTimeoutW(h, WM_GETTEXT, WPARAM(buf.len()), LPARAM(buf.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 500, Some(&mut got as *mut usize));
        String::from_utf16_lossy(&buf[..got.min(n)])
    }
}

/// "Resimler (*.png;*.JPG)" → ["png", "jpg"]; "*" ya da "*.*" varsa boş (hepsi).
pub fn parse_exts(filter: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = filter;
    while let Some(i) = rest.find('*') {
        let tail = &rest[i + 1..];
        let Some(ext) = tail.strip_prefix('.') else {
            // Tek başına "*": her dosya.
            return Vec::new();
        };
        let e: String = ext.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '~')).collect();
        if e.is_empty() || ext.starts_with('*') {
            return Vec::new();
        }
        let e = e.to_lowercase();
        if !out.contains(&e) {
            out.push(e);
        }
        rest = tail;
    }
    out
}

/// Kutunun türünü, süzgecini ve bulunduğu klasörü okur.
pub fn info(dlg: HWND) -> Info {
    let visible = |c: HWND| unsafe { IsWindowVisible(c).as_bool() };
    let ty = find(dlg, &|c| unsafe { GetDlgCtrlID(c) == 0x470 } && class_name(c) == "ComboBox" && visible(c));
    let filter = ty.map(text_of).unwrap_or_default();
    let ok = ok_button(dlg).map(text_of).unwrap_or_default().replace('&', "").to_lowercase();
    let title = text_of(dlg).to_lowercase();
    let has = |s: &str, words: &[&str]| words.iter().any(|w| s.contains(w));
    const FOLDER: &[&str] = &["folder", "klasör", "ordner", "dossier", "carpeta", "cartella", "pasta", "папк"];
    const SAVE: &[&str] = &["save", "kaydet", "speichern", "enregistrer", "guardar", "salva", "сохран", "opslaan"];
    // Klasör seçicide dosya türü kutusu yoktur; düğme ya da başlık "klasör" der.
    let kind = if ty.is_none() && (has(&ok, FOLDER) || has(&title, FOLDER)) {
        Kind::Folder
    } else if find(dlg, &|c| unsafe { GetDlgCtrlID(c) == NAME_ID }).is_none() || has(&ok, SAVE) {
        Kind::Save
    } else {
        Kind::Open
    };
    // Adres çubuğu: "Adres: C:\Users\..." (önek dile göre değişir).
    let dir = find(dlg, &|c| class_name(c) == "ToolbarWindow32" && text_of(c).contains(":\\")).map(text_of).and_then(|t| {
        let i = t.find(":\\")?;
        let start = t[..i].rfind(|c: char| c.is_whitespace()).map_or(0, |j| j + 1);
        let p = std::path::PathBuf::from(t[start..].trim());
        p.is_dir().then_some(p)
    });
    Info { kind, exts: if kind == Kind::Folder { Vec::new() } else { parse_exts(&filter) }, filter, dir }
}

/// Dosya adı alanında şu an yazan (Kaydet'te uygulamanın önerdiği ad).
pub fn name_text(dlg: HWND) -> String {
    name_edit(dlg).map(text_of).unwrap_or_default()
}

/// Yolları kutuya yazar ve onaylar. Tek yol olduğu gibi yazılır (klasörse
/// kutu oraya gider); birden çok dosya çoklu seçimin biçimiyle tırnaklanır.
pub fn deliver(dlg: HWND, paths: &[String]) -> bool {
    if paths.is_empty() || !unsafe { IsWindow(dlg).as_bool() } {
        return false;
    }
    let Some(edit) = name_edit(dlg) else { return false };
    let text = if paths.len() == 1 { paths[0].clone() } else { paths.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(" ") };
    let w = HSTRING::from(text);
    unsafe {
        // Süreçler arası WM_SETTEXT'i sistem taşır; kutu askıdaysa beklemeyiz.
        let r = SendMessageTimeoutW(edit, WM_SETTEXT, WPARAM(0), LPARAM(w.as_ptr() as isize), SMTO_ABORTIFHUNG, 2000, None);
        if r.0 == 0 {
            return false;
        }
        let _ = SetForegroundWindow(dlg);
        let ok = ok_button(dlg);
        let target = ok.and_then(|b| GetParent(b).ok()).filter(|p| !p.is_invalid()).unwrap_or(dlg);
        PostMessageW(target, WM_COMMAND, WPARAM(OK_ID as usize), LPARAM(ok.map(|b| b.0 as isize).unwrap_or(0))).is_ok()
    }
}

/// Doğrudan seçicide kutu, seçici açıkken arkada gizli bekler.
pub fn hide(dlg: HWND) {
    unsafe {
        let _ = ShowWindow(dlg, SW_HIDE);
    }
}

/// Gizli kutuyu yeniden gösterip öne getirir.
pub fn reveal(dlg: HWND) {
    unsafe {
        if IsWindow(dlg).as_bool() {
            let _ = ShowWindow(dlg, SW_SHOW);
            let _ = SetForegroundWindow(dlg);
        }
    }
}

/// Seçici kapanınca kutunun ne olacağı. Kutu görünürse (düğmeyle açılan
/// seçici) dokunulmaz. Gizliyse: seçim yapılmadıysa kutu iptal edilir; yapıldıysa
/// ve kutu kısa sürede kapanmadıysa (Kaydet'te klasöre gitti, üzerine yazma
/// sorusu, hata) yeniden gösterilir.
pub fn finish(dlg: HWND, delivered: bool) {
    unsafe {
        if !IsWindow(dlg).as_bool() || IsWindowVisible(dlg).as_bool() {
            return;
        }
        if !delivered {
            let _ = PostMessageW(dlg, WM_COMMAND, WPARAM(IDCANCEL.0 as usize), LPARAM(0));
            return;
        }
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if !IsWindow(dlg).as_bool() {
                return;
            }
        }
    }
    reveal(dlg);
}

#[cfg(test)]
mod tests {
    use super::parse_exts;

    #[test]
    fn filter_exts() {
        assert_eq!(parse_exts("Resimler (*.png;*.JPG; *.jpeg)"), ["png", "jpg", "jpeg"]);
        assert!(parse_exts("Tüm dosyalar (*.*)").is_empty());
        assert!(parse_exts("All (*)").is_empty());
        assert!(parse_exts("Metin belgeleri").is_empty());
        assert_eq!(parse_exts("Word (*.docx) | *.doc"), ["docx", "doc"]);
    }
}
