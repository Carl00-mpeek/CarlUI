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
