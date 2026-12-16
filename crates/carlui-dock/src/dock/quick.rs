//! Hızlı Erişim yığını: kullanıcının seçtiği klasör, dosya ve uygulamalar tek
//! bir dock simgesinde toplanır; tıklayınca cam ızgarada açılır. Öğeler
//! `%APPDATA%\CarlUI\Hızlı Erişim` klasöründe kısayol (.lnk) olarak durur
//! (bkz. `carlui_core::quick_access`); Carl Dosyalar'ın sol menüsü de aynı
//! listeyi gösterir, orada sabitlenen klasör burada da belirir.

use windows::{
    core::*,
    Win32::{Foundation::HWND, System::Com::*, UI::Shell::*},
};

pub use carlui_core::quick_access::{add, dir, items};

/// Ayarlardaki `stacks` listesinde Hızlı Erişim'in adı.
pub const KEY: &str = "quick";
/// Dock simgesi: Gezgin'in Hızlı Erişim (yıldız) simgesi.
pub const ICON: &str = "shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}";

/// Klasör ya da dosya seçtirir (Windows'un kendi penceresi).
pub fn pick(owner: HWND, folder: bool) -> Option<String> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let o = FOS_PATHMUSTEXIST | if folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST | FOS_NODEREFERENCELINKS };
        let _ = dlg.SetOptions(o);
        let _ = dlg.SetTitle(&HSTRING::from(if folder { carlui_core::t!("Hızlı Erişim'e klasör ekle", "Add a folder to Quick Access") } else { carlui_core::t!("Hızlı Erişim'e uygulama ya da dosya ekle", "Add an app or file to Quick Access") }));
        dlg.Show(owner).ok()?;
        let p = dlg.GetResult().ok()?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}
