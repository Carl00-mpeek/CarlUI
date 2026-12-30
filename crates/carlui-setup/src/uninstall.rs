//! Bu modül "CarlUI iz bırakmadan ama kullanıcının dosyalarına dokunmadan
//! kaldırılsın" sorununu yalnızca kurucunun koyduğu şeyleri geri alarak
//! çözüyor: başlangıç görevi ve Run kaydı (bu konumu gösteriyorsa), sensör
//! görevi (UAC ile), kısayollar, kayıt defteri girişleri. Kurulan dosyalar tek
//! tek Geri Dönüşüm Kutusu'na gider; klasör bütünüyle silinmez, çünkü kullanıcı
//! içine kendi dosyalarını koymuş olabilir. Ayarlar ve veriler yalnızca
//! istenirse (yine Geri Dönüşüm Kutusu'na) kaldırılır.

use crate::{
    install::{ext_dir, xpi_path, Outcome, Reporter},
    office, payload, photos, planner, shell,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use windows::Win32::{Foundation::HWND, System::Com::*};

pub fn start(dir: PathBuf, purge: bool, dry: bool, rep: Reporter) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let o = run(&dir, purge, dry, &rep);
        rep.finish(o);
    });
}

/// Komut ya da yol `dir` klasörünün içini gösteriyor mu? `C:\Tools\CarlUI`,
/// `C:\Tools\CarlUI2\carlui.exe` ile eşleşmez (başka bir kopyanın kaydı silinmesin).
fn points_into(s: &str, dir: &Path) -> bool {
    let s = s.to_lowercase().replace('/', "\\");
    let d = dir.display().to_string().to_lowercase();
    let d = d.trim_end_matches('\\');
    if d.is_empty() {
        return false;
    }
    s.match_indices(d).any(|(i, _)| matches!(s[i + d.len()..].chars().next(), None | Some('\\' | '"' | ' ' | '<')))
}

/// Kurulumun bu klasöre koyduğu dosyalar.
pub fn installed_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = payload::FILES.iter().map(|e| dir.join(e.name)).collect();
    v.push(dir.join(shell::UNINSTALLER));
    v.push(ext_dir(dir));
    v.push(xpi_path(dir));
    if let Ok(rd) = std::fs::read_dir(dir) {
        v.extend(rd.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().to_lowercase().ends_with(".exe.old")));
    }
    v.retain(|p| p.exists());
    v
}

fn run(dir: &Path, purge: bool, dry: bool, rep: &Reporter) -> Outcome {
    let mut notes = Vec::new();
    let files = installed_files(dir);
    if dry {
        notes.push(t!(format!("Deneme: {} öge Geri Dönüşüm Kutusu'na gidecekti", files.len()), format!("Test: {} items would go to the Recycle Bin", files.len())));
        return Outcome { ok: true, notes };
    }

    rep.step(t!("Çalışan CarlUI kapatılıyor", "Closing running CarlUI"), 0.1);
    if shell::quit_carlui(Duration::from_secs(6)) {
        std::thread::sleep(Duration::from_millis(1200));
    }

    rep.step(t!("Başlangıç kaydı kaldırılıyor", "Removing startup entry"), 0.25);
    // Görev başka bir kopyayı (ör. geliştirme klasörü) gösteriyorsa ona dokunulmaz.
    if shell::run_hidden("schtasks", &["/Query", "/TN", "CarlUI", "/XML"]).is_some_and(|x| points_into(&x, dir)) {
        let _ = shell::run_hidden("schtasks", &["/Delete", "/TN", "CarlUI", "/F"]);
    }
    let run_key = r"Software\Microsoft\Windows\CurrentVersion\Run";
    if shell::reg_get(windows::Win32::System::Registry::HKEY_CURRENT_USER, run_key, "CarlUI").is_some_and(|v| points_into(&v, dir)) {
        shell::reg_delete_value(run_key, "CarlUI");
    }

    rep.step(t!("CPU sıcaklığı görevi kaldırılıyor", "Removing the CPU temperature task"), 0.4);
    let sensors = dir.join("carlui-sensors.exe");
    if sensors.exists() && shell::run_hidden("schtasks", &["/Query", "/TN", "CarlUI Sensors", "/XML"]).is_some_and(|x| points_into(&x, dir)) {
        match shell::run_elevated(HWND(rep.hwnd as _), &sensors, "--uninstall") {
            shell::Elevated::Done(_) => {}
            shell::Elevated::Declined => notes.push(t!("CPU sıcaklığı görevi kaldırılmadı (yönetici izni verilmedi)", "CPU temperature task not removed (admin rights declined)").into()),
            shell::Elevated::Failed(e) => notes.push(t!(format!("CPU sıcaklığı görevi kaldırılamadı: {e}"), format!("Couldn't remove the CPU temperature task: {e}"))),
        }
    }

    // Yönetici uygulamalarında Win tuşu yardımcısı (ayarlardan açıldıysa).
    let dock = dir.join("carlui-dock.exe");
    if dock.exists() && shell::run_hidden("schtasks", &["/Query", "/TN", "CarlUI Admin Keys", "/XML"]).is_some_and(|x| points_into(&x, dir)) {
        match shell::run_elevated(HWND(rep.hwnd as _), &dock, "--admin-keys-uninstall") {
            shell::Elevated::Done(_) => {}
            shell::Elevated::Declined => notes.push(t!("Yönetici tuş görevi kaldırılmadı (yönetici izni verilmedi)", "Admin keys task not removed (admin rights declined)").into()),
            shell::Elevated::Failed(e) => notes.push(t!(format!("Yönetici tuş görevi kaldırılamadı: {e}"), format!("Couldn't remove the admin keys task: {e}"))),
        }
    }

    // Windows 10 köşe kancası (ayarlardan açıldıysa); kendi klasörü Program Files'ta.
    let corners = dir.join(carlui_core::dwm_corners::EXE);
    if corners.exists() && (carlui_core::dwm_corners::state_file().exists() || shell::run_hidden("schtasks", &["/Query", "/TN", carlui_core::dwm_corners::TASK]).is_some()) {
        match shell::run_elevated(HWND(rep.hwnd as _), &corners, "--uninstall") {
            shell::Elevated::Done(_) => {}
            shell::Elevated::Declined => notes.push(t!("Yuvarlak pencere köşeleri kaldırılmadı (yönetici izni verilmedi)", "Rounded window corners not removed (admin rights declined)").into()),
            shell::Elevated::Failed(e) => notes.push(t!(format!("Yuvarlak pencere köşeleri kaldırılamadı: {e}"), format!("Couldn't remove rounded window corners: {e}"))),
        }
    }

    rep.step(t!("Kısayollar ve kayıtlar kaldırılıyor", "Removing shortcuts and registry entries"), 0.55);
    if let Some(m) = shell::menu_dir() {
        // Kurulum hangi dilde yapıldıysa o adlar; ikisi de denenir.
        for n in ["CarlUI.lnk", "CarlUI Ayarları.lnk", "CarlUI'yi kaldır.lnk", "CarlUI Settings.lnk", "Uninstall CarlUI.lnk", "Carl Vault.lnk", "CarlUI Tam Kaldırıcı.lnk", "CarlUI Uninstaller.lnk", "Carl Dosyalar.lnk", "Carl Files.lnk", "CarlUI İndirmeler.lnk", "CarlUI Downloads.lnk", "Playlist Aktarıcı.lnk", "Playlist Converter.lnk", office::LINK, photos::LINK].into_iter().chain(planner::LINKS) {
            let _ = std::fs::remove_file(m.join(n));
        }
        let _ = std::fs::remove_dir(&m);
    }
    if let Some(l) = shell::desktop_link() {
        if l.exists() && points_into(&shell::link_target(&l), dir) {
            let _ = std::fs::remove_file(&l);
        }
    }
    for id in [shell::EXT_ID, shell::OLD_EXT_ID] {
        if shell::reg_get(windows::Win32::System::Registry::HKEY_CURRENT_USER, shell::FIREFOX_KEY, id).is_some_and(|v| points_into(&v, dir)) {
            shell::reg_delete_value(shell::FIREFOX_KEY, id);
        }
    }
    photos::unregister();
    // Klasörler Carl Dosyalar'a yönlendirildiyse Gezgin'e geri ver.
    carlui_core::folders::set_default(std::path::Path::new(""), false);
    carlui_core::folders::set_archives(std::path::Path::new(""), false);
    carlui_core::folders::set_compress_menu(std::path::Path::new(""), false);
    office::unregister();
    shell::reg_delete_key(shell::UNINSTALL_KEY);

    rep.step(t!("Dosyalar Geri Dönüşüm Kutusu'na taşınıyor", "Moving files to the Recycle Bin"), 0.75);
    if !shell::recycle(&files) {
        notes.push(t!("Bazı dosyalar taşınamadı (hâlâ açık olabilirler)", "Some files couldn't be moved (they may still be open)").into());
    }
    let _ = std::fs::remove_dir(dir.join("extension"));
    if std::fs::remove_dir(dir).is_err() && dir.exists() {
        notes.push(t!(format!("Klasörde başka dosyalar olduğu için klasör yerinde bırakıldı: {}", dir.display()), format!("The folder was left in place because it has other files: {}", dir.display())));
    }

    if purge {
        rep.step(t!("Ayarlar ve veriler kaldırılıyor", "Removing settings and data"), 0.9);
        let data: Vec<PathBuf> = ["APPDATA", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(|p| PathBuf::from(p).join("CarlUI")).collect();
        if !shell::recycle(&data) {
            notes.push(t!("Ayar/veri klasörlerinin bir kısmı taşınamadı", "Some settings/data folders couldn't be moved").into());
        }
    }
    notes.insert(0, t!("Kaldırılan dosyalar Geri Dönüşüm Kutusu'nda", "Removed files are in the Recycle Bin").into());
    Outcome { ok: true, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_only_into_this_folder() {
        let d = Path::new(r"C:\Tools\CarlUI");
        assert!(points_into(r#""C:\Tools\CarlUI\carlui.exe" --tray"#, d));
        assert!(points_into(r"c:/tools/carlui/carlui.exe", d));
        assert!(points_into(r"<Command>C:\Tools\CarlUI\carlui.exe</Command>", d));
        assert!(points_into(r"<WorkingDirectory>C:\Tools\CarlUI</WorkingDirectory>", d));
        assert!(points_into(r"C:\Tools\CarlUI", d));
        assert!(!points_into(r"C:\Tools\CarlUI2\carlui.exe", d));
        assert!(!points_into(r"C:\Tools\CarlUI-old\carlui.exe", d));
        assert!(!points_into(r"D:\Other\carlui.exe", d));
        assert!(!points_into(r"C:\x.exe", Path::new("")));
    }

    #[test]
    fn lists_only_existing_installed_files() {
        let dir = std::env::temp_dir().join(format!("carlui-setup-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = payload::FILES[0].name;
        std::fs::write(dir.join(first), b"x").unwrap();
        std::fs::write(dir.join("carlui.exe.old"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"user file").unwrap();
        let v = installed_files(&dir);
        let names: Vec<String> = v.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(names.iter().any(|n| n == first), "{names:?}");
        assert!(names.iter().any(|n| n == "carlui.exe.old"), "{names:?}");
        assert!(!names.iter().any(|n| n == "notes.txt"), "kullanıcının dosyasına dokunulmaz: {names:?}");
        assert_eq!(names.len(), 2, "{names:?}");
    }
}
