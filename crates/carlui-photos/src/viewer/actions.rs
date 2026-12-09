//! Görüntüleyicinin dosya işlemleri: döndürme, Geri Dönüşüm Kutusu'na silme,
//! "Aç" penceresi, tam ekran ve "Diğer" menüsü.

use super::*;

impl Viewer {
    pub(super) fn rotate(&mut self) {
        if self.dims().is_none() {
            return;
        }
        self.quarter += 1;
        self.tgt.a = self.quarter as f32 * 90.0;
        // Döndürünce Fotoğraflar gibi yeniden sığdır.
        self.fit_now();
    }

    pub(super) fn delete(&mut self) {
        let Some(p) = self.path().cloned() else { return };
        // Oynatıcı dosyayı açık tutar: silmeden önce kapat.
        self.drop_video();
        let from: Vec<u16> = p.as_os_str().encode_wide_z();
        let mut op = SHFILEOPSTRUCTW { hwnd: self.hwnd, wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING).0 as u16, ..Default::default() };
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted.as_bool() || p.exists() {
            return;
        }
        carlui_core::info!("photos: geri dönüşüme {}", p.display());
        self.full.remove(&p);
        self.thumbs.remove(&p);
        self.items.remove(self.idx);
        self.leaving = None;
        let i = self.idx.min(self.items.len().saturating_sub(1));
        self.idx = usize::MAX;
        if self.items.is_empty() {
            self.idx = 0;
            self.request();
            self.info = None;
            self.set_title();
        } else {
            self.idx = i;
            self.fresh = true;
            self.go(i, false);
        }
    }

    pub(super) fn open_dialog(&mut self) {
        let mut buf = vec![0u16; 4096];
        let pats = EXTS.iter().chain(VIDEO_EXTS.iter()).chain(AUDIO_EXTS.iter()).map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
        let filter: Vec<u16> = format!("{}\0{pats}\0{}\0*.*\0\0", t!("Fotoğraflar, videolar ve şarkılar", "Photos, videos and songs"), t!("Tüm dosyalar", "All files")).encode_utf16().collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
            let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
            let (items, idx) = folder(&p);
            self.items = items;
            self.full.clear();
            self.thumbs.clear();
            self.strip_x = f32::NAN;
            self.idx = usize::MAX;
            self.idx = idx;
            self.fresh = true;
            self.go(idx, false);
        }
    }

    pub(super) fn toggle_full(&mut self) {
        let h = self.hwnd;
        unsafe {
            match self.fullscreen.take() {
                Some(wp) => {
                    SetWindowLongPtrW(h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize);
                    let _ = SetWindowPlacement(h, &wp);
                    let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
                }
                None => {
                    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                    let _ = GetWindowPlacement(h, &mut wp);
                    let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                    let _ = GetMonitorInfoW(mon, &mut mi);
                    let r = mi.rcMonitor;
                    SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                    let _ = SetWindowPos(h, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
                    self.fullscreen = Some(wp);
                }
            }
        }
    }

    pub(super) fn more_menu(&mut self) {
        let Some(p) = self.path().cloned() else { return };
        let item = |id, tr: &str, en: &str, g| Row::Item { id, text: t!(tr, en).to_string(), icon: Icon::Glyph(g, None) };
        let rows = vec![
            item(0, "Dosya konumunu aç", "Open file location", '\u{E838}'),
            item(1, "Birlikte aç…", "Open with…", '\u{E7AC}'),
            item(2, "Yazdır", "Print", '\u{E749}'),
            Row::Sep,
            item(3, "Özellikler", "Properties", '\u{E946}'),
        ];
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let Some(id) = glassmenu::run(self.hwnd, rows, None, (pt.x, pt.y)) else { return };
        let ps = HSTRING::from(p.as_os_str());
        unsafe {
            match id {
                0 => {
                    ShellExecuteW(HWND::default(), w!("open"), w!("explorer.exe"), &HSTRING::from(format!("/select,\"{}\"", p.display())), PCWSTR::null(), SW_SHOWNORMAL);
                }
                1 => {
                    let info = OPENASINFO { pcszFile: PCWSTR(ps.as_ptr()), oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION, ..Default::default() };
                    let _ = SHOpenWithDialog(self.hwnd, &info);
                }
                2 => {
                    ShellExecuteW(self.hwnd, w!("print"), &ps, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
                }
                _ => {
                    let mut sei = SHELLEXECUTEINFOW {
                        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                        fMask: SEE_MASK_INVOKEIDLIST,
                        hwnd: self.hwnd,
                        lpVerb: w!("properties"),
                        lpFile: PCWSTR(ps.as_ptr()),
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    };
                    let _ = ShellExecuteExW(&mut sei);
                }
            }
        }
    }
}

trait WideZ {
    fn encode_wide_z(&self) -> Vec<u16>;
}

impl WideZ for std::ffi::OsStr {
    /// Çift sıfırla biten UTF-16 (SHFileOperation listesi).
    fn encode_wide_z(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain([0, 0]).collect()
    }
}
