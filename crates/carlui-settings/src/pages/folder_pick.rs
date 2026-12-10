//! Klasör seçtiren Windows penceresi (yedek, indirme klasörü).

use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

/// Klasör seçtirir, `start` verilirse orada açılır; iptalde None.
pub fn pick(title: &str, start: Option<&Path>) -> Option<PathBuf> {
    if crate::meta::probing() {
        return None;
    }
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = dlg.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
        let _ = dlg.SetTitle(&HSTRING::from(title));
        if let Some(item) = start.and_then(|s| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(s.as_os_str()), None).ok()) {
            let _ = dlg.SetFolder(&item);
        }
        dlg.Show(GetActiveWindow()).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(Into::into)
    }
}
