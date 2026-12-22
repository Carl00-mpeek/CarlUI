//! Gezgin'in sağ tık menüsünden sıkıştırma: `carlui-files --compress zip <yol>`.
//!
//! Gezgin birden çok öğe seçiliyken komutu her öğe için ayrı çalıştırır. Hepsi
//! yolunu ortak bir klasöre bırakır; ilk gelen süreç yolları toplayıp tek arşiv
//! oluşturur, ötekiler hemen çıkar. İlerleme Windows'un kendi penceresindedir.

use crate::{
    arc,
    fsx::{Progress, Report},
};
use std::{
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Com::*, Threading::CreateMutexW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

/// CLSID_ProgressDialog (windows kütüphanesinde adı yok).
const PROGRESS_DIALOG: GUID = GUID::from_u128(0xF8383852_FCD3_11D1_A6B9_006097DF5BD4);
/// Yeni yol gelmeden bu kadar beklenince seçim tamam sayılır.
const QUIET: Duration = Duration::from_millis(450);
/// Bundan eski bırakılmış yollar yarıda kalmış bir işten kalmadır.
const STALE: Duration = Duration::from_secs(60);

/// Bırakılmış yolları okur ve siler.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> bool {
    let mut any = false;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().extension().is_none_or(|x| x != "yol") {
            continue;
        }
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d > STALE);
        let text = std::fs::read_to_string(e.path());
        let _ = std::fs::remove_file(e.path());
        if let (false, Ok(t)) = (old, text) {
            out.push(PathBuf::from(t));
            any = true;
        }
    }
    any
}

/// Yolu bırakır; bu süreç toplayıcıysa bütün seçimi döndürür.
fn gather(fmt: &str, path: &Path) -> Option<Vec<PathBuf>> {
    let dir = std::env::temp_dir().join("CarlUI-files").join(format!("sikistir-{fmt}"));
    std::fs::create_dir_all(&dir).ok()?;
    let id = std::process::id();
    // Yarım yazılmış dosya okunmasın: önce yaz, sonra adını ver.
    let part = dir.join(format!("{id}.yeni"));
    std::fs::write(&part, path.to_string_lossy().as_bytes()).ok()?;
    std::fs::rename(&part, dir.join(format!("{id}.yol"))).ok()?;
    let lock = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("Local\\CarlUI.Files.Compress.{fmt}"))) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(lock);
        }
        return None;
    }
    let mut all = Vec::new();
    let mut last = Instant::now();
    while last.elapsed() < QUIET {
        if collect(&dir, &mut all) {
            last = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    unsafe {
        let _ = CloseHandle(lock);
    }
    // Kilit bırakılana dek gelenler çıkıp gitti: yolları bizde kalmasın.
    collect(&dir, &mut all);
    all.sort();
    all.dedup();
    Some(all)
}

fn complain(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(t!("Carl Dosyalar", "Carl Files")), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
    }
}

pub fn run(fmt: &str, path: &Path) {
    let Some(fmt) = ["zip", "7z", "rar"].into_iter().find(|f| *f == fmt) else { return };
    let Some(paths) = gather(fmt, path) else { return };
    let Some(dir) = paths.first().and_then(|p| p.parent()).map(Path::to_path_buf) else { return };
    if fmt == "rar" && carlui_core::folders::rar_exe().is_none() {
        return complain(arc::no_rar());
    }
    let out = arc::new_name(&dir, &paths, fmt);
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let prog = Arc::new(Progress::default());
    let job = {
        let (out, prog) = (out.clone(), prog.clone());
        std::thread::spawn(move || -> Report { arc::create(&out, &paths, &prog) })
    };
    let dlg: Option<IProgressDialog> = unsafe { CoCreateInstance(&PROGRESS_DIALOG, None, CLSCTX_INPROC_SERVER).ok() };
    if let Some(d) = &dlg {
        unsafe {
            let _ = d.SetTitle(&HSTRING::from(t!("Carl Dosyalar: sıkıştırılıyor", "Carl Files: compressing")));
            let _ = d.SetLine(1, &HSTRING::from(name.as_str()), true, None);
            let flags = PROGDLG_NORMAL | PROGDLG_AUTOTIME | if fmt == "zip" { PROGDLG_NORMAL } else { PROGDLG_MARQUEEPROGRESS };
            let _ = d.StartProgressDialog(None, None, flags, None);
        }
    }
    while !job.is_finished() {
        if let Some(d) = &dlg {
            unsafe {
                if d.HasUserCancelled().as_bool() {
                    prog.cancel.store(true, Ordering::Relaxed);
                }
                let total = prog.total.load(Ordering::Relaxed);
                if total > 0 {
                    let _ = d.SetProgress64(prog.done.load(Ordering::Relaxed).min(total), total);
                }
                let cur = prog.current.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let _ = d.SetLine(2, &HSTRING::from(cur), true, None);
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    if let Some(d) = &dlg {
        unsafe {
            let _ = d.StopProgressDialog();
        }
    }
    let Ok(rep) = job.join() else { return complain(t!("Arşiv oluşturulamadı.", "Couldn't create the archive.")) };
    info!("sağ tık sıkıştırma: {} ({} tamam, {} sorun)", out.display(), rep.ok, rep.failed.len());
    if !rep.cancelled && !rep.failed.is_empty() {
        let mut lines: Vec<String> = rep.failed.iter().take(6).cloned().collect();
        if rep.failed.len() > 6 {
            lines.push("…".into());
        }
        complain(&format!("{}\n\n{}", t!(format!("“{name}” oluşturulurken sorun çıktı:"), format!("Problems while creating “{name}”:")), lines.join("\n")));
    }
    // Gezgin yeni dosyayı hemen göstersin.
    let h = HSTRING::from(dir.as_os_str());
    unsafe { SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW, Some(h.as_ptr() as _), None) };
}
