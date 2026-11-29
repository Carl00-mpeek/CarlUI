//! Bu modül "CPU sıcaklığı yalnızca yönetici + çekirdek sürücüsüyle
//! okunabiliyor, ama ada ve görev yöneticisi yetkisiz çalışıyor" sorununu
//! çözüyor. Küçük, penceresiz bir yardımcı: açılışta zamanlanmış görevle
//! yönetici olarak başlar, PawnIO sürücüsüyle saniyede bir sıcaklıkları okur
//! ve paylaşılan belleğe yazar (`carlui_sys::temp`). Intel'de gömülü IntelMSR
//! modülü, AMD'de (Zen 1–5) yanındaki `modules\AMDFamily17.bin` kullanılır.
//! Başka hiçbir şey yapmaz; okunacak bir şey yoksa bekler, yeniden dener.
//!
//! `--setup`: eksik olanı tamamlar ve görevi kurar. PawnIO yoksa resmî
//! kurucusunu (sabit sürüm, boyut ve SHA-256 denetimli) indirip kendi
//! penceresiyle açar; AMD'de modül paketini indirip AMDFamily17.bin'i çıkarır.
//! `--install`: yalnızca "CarlUI Sensors" zamanlanmış görevini kaydeder
//! (oturum açılışında, en yüksek yetkiyle) ve hemen başlatır. `--uninstall`
//! görevi siler. Hepsi yönetici olarak çalıştırılmalıdır.
//!
//! `--setup` çıkış kodu: 0 tamam, 2 PawnIO kurulmadı, 3 AMD modülü alınamadı,
//! 4 görev kaydedilemedi.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use carlui_core::{info, log, warn};
use carlui_sys::temp::{self, Msr, Publisher, Vendor};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use windows::{core::*, Win32::Foundation::*, Win32::System::Threading::CreateMutexW};

/// PawnIO'nun imzalı Intel MSR modülü (LGPL 2.1, bkz. IntelMSR.COPYING.txt).
static MODULE: &[u8] = include_bytes!("../IntelMSR.bin");
const TASK: &str = "CarlUI Sensors";
const NO_WINDOW: u32 = 0x0800_0000;
const AMD_MODULE: &str = "AMDFamily17.bin";

/// İndirilecek sabit bir dosya: adres değişmez, boyut ve SHA-256 tutmazsa kullanılmaz.
struct Pinned {
    url: &'static str,
    name: &'static str,
    size: u64,
    sha256: &'static str,
}

/// PawnIO 2.2.0 resmî kurucusu (namazso/PawnIO.Setup).
const PAWNIO_SETUP: Pinned = Pinned {
    url: "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe",
    name: "PawnIO_setup.exe",
    size: 3_410_960,
    sha256: "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032",
};

/// PawnIO modülleri 0.2.12 (namazso/PawnIO.Modules, LGPL 2.1+); içinden
/// yalnızca AMDFamily17.bin alınır.
const PAWNIO_MODULES: Pinned = Pinned {
    url: "https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip",
    name: "pawnio-modules.zip",
    size: 83_556,
    sha256: "09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d",
};

fn system32(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

fn schtasks(args: &[&str]) -> bool {
    Command::new(system32("schtasks.exe")).args(args).creation_flags(NO_WINDOW).status().map(|s| s.success()).unwrap_or(false)
}

fn install() -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    let tr = format!("\"{}\"", exe.display());
    let ok = schtasks(&["/Create", "/F", "/TN", TASK, "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/IT"]);
    info!("görev kaydı: {}", if ok { "tamam" } else { "başarısız" });
    if ok {
        schtasks(&["/Run", "/TN", TASK]);
    }
    ok
}

/// AMD modülünün yeri: exe'nin yanındaki `modules` klasörü.
fn amd_module_path() -> PathBuf {
    carlui_core::paths::sibling_exe("modules").join(AMD_MODULE)
}

fn amd() -> bool {
    matches!(temp::vendor(), Vendor::Amd { .. }) && temp::supported()
}

/// Windows'un kendi curl.exe'siyle indirir (kullanıcının .curlrc'si okunmaz,
/// yalnızca HTTPS); boyut ve SHA-256 tutmazsa dosya silinir.
fn fetch(p: &Pinned, dir: &Path) -> std::result::Result<PathBuf, String> {
    let dst = dir.join(p.name);
    let _ = std::fs::remove_file(&dst);
    let ok = Command::new(system32("curl.exe"))
        .args(["-q", "--location", "--fail", "--silent", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "5", "--tlsv1.2", "--retry", "3", "--connect-timeout", "20", "--max-time", "300", "--max-filesize"])
        .arg(p.size.to_string())
        .arg("--output")
        .arg(&dst)
        .arg("--url")
        .arg(p.url)
        .creation_flags(NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let b = if ok { std::fs::read(&dst).unwrap_or_default() } else { Vec::new() };
    if b.len() as u64 != p.size || carlui_core::update::sha256(&b) != p.sha256 {
        let _ = std::fs::remove_file(&dst);
        return Err(if ok { format!("doğrulama tutmadı: {} ({} bayt)", p.url, b.len()) } else { format!("indirilemedi: {}", p.url) });
    }
    Ok(dst)
}

/// Her indirme için boş, yeni bir geçici klasör.
fn scratch() -> std::result::Result<PathBuf, String> {
    let d = std::env::temp_dir().join(format!("carlui-pawnio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

/// PawnIO'nun resmî kurucusunu indirir ve kendi penceresiyle açar; kullanıcı
/// kurulumu bitirene kadar bekler. Sessiz kurulum yapılmaz (sürücüyü kullanıcı onaylar).
fn install_driver(dir: &Path) -> std::result::Result<(), String> {
    info!("PawnIO indiriliyor");
    let exe = fetch(&PAWNIO_SETUP, dir)?;
    let st = Command::new(&exe).current_dir(dir).status().map_err(|e| format!("PawnIO kurucusu açılamadı: {e}"))?;
    info!("PawnIO kurucusu bitti: {st}");
    let _ = std::fs::remove_file(&exe);
    if temp::driver_installed() {
        Ok(())
    } else {
        Err("PawnIO kurulmadı".into())
    }
}

/// Arşivdeki bir kayıt adı güvenli mi (mutlak yol, sürücü harfi, `..` yok)?
fn safe_entry(n: &str) -> bool {
    !n.is_empty() && !n.starts_with(['/', '\\']) && !n.contains([':', '\0']) && !n.split(['/', '\\']).any(|p| p == "..")
}

/// Modül paketini indirir, AMDFamily17.bin'i `modules` klasörüne koyar.
fn install_amd_module(dir: &Path) -> std::result::Result<(), String> {
    info!("AMD modülü indiriliyor");
    let zip = fetch(&PAWNIO_MODULES, dir)?;
    let tar = |args: &[&std::ffi::OsStr]| Command::new(system32("tar.exe")).args(args).creation_flags(NO_WINDOW).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let list = tar(&["-tf".as_ref(), zip.as_os_str()]).ok_or("modül paketi okunamadı")?;
    let entry = list
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .find(|l| l.rsplit(['/', '\\']).next().is_some_and(|f| f.eq_ignore_ascii_case(AMD_MODULE)))
        .filter(|l| safe_entry(l))
        .ok_or("pakette AMDFamily17.bin yok")?
        .to_string();
    let out = dir.join("x");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    tar(&["-xf".as_ref(), zip.as_os_str(), "-C".as_ref(), out.as_os_str(), entry.as_ref()]).ok_or("modül çıkarılamadı")?;
    let b = std::fs::read(out.join(&entry)).map_err(|e| e.to_string())?;
    if b.is_empty() {
        return Err("modül boş".into());
    }
    let dst = amd_module_path();
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&dst, &b).map_err(|e| e.to_string())?;
    info!("AMD modülü yerinde: {}", dst.display());
    Ok(())
}

/// Eksik olanı tamamlar ve görevi kurar; çıkış kodu dosyanın başında.
fn setup() -> i32 {
    let need_driver = !temp::driver_installed();
    let need_amd = amd() && !amd_module_path().exists();
    if need_driver || need_amd {
        let dir = match scratch() {
            Ok(d) => d,
            Err(e) => {
                warn!("geçici klasör açılamadı: {e}");
                return 2;
            }
        };
        let r = (|| {
            if need_driver {
                install_driver(&dir).map_err(|e| (2, e))?;
            }
            if need_amd {
                install_amd_module(&dir).map_err(|e| (3, e))?;
            }
            Ok::<(), (i32, String)>(())
        })();
        let _ = std::fs::remove_dir_all(&dir);
        if let Err((code, e)) = r {
            warn!("{e}");
            return code;
        }
    }
    if install() {
        0
    } else {
        4
    }
}

fn main() {
    log::init("sensors");
    match std::env::args().nth(1).as_deref() {
        Some("--setup") => std::process::exit(setup()),
        Some("--install") => {
            install();
            return;
        }
        Some("--uninstall") => {
            schtasks(&["/End", "/TN", TASK]);
            let ok = schtasks(&["/Delete", "/F", "/TN", TASK]);
            info!("görev silindi: {ok}");
            return;
        }
        _ => {}
    }
    unsafe {
        let _m = CreateMutexW(None, true, w!("Local\\CarlUI.Sensors"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }
    let Some(publisher) = Publisher::new() else {
        warn!("paylaşılan bellek açılamadı");
        return;
    };
    let mut reported = false;
    loop {
        // AMD modülü sonradan konmuş olabilir; her denemede yeniden okunur.
        let amd_module = std::fs::read(amd_module_path()).ok();
        match Msr::open(MODULE, amd_module.as_deref()) {
            Ok(msr) => {
                info!("sıcaklık okuyucu hazır");
                reported = false;
                while let Some(t) = msr.read() {
                    publisher.publish(&t);
                    std::thread::sleep(Duration::from_millis(1000));
                }
                warn!("sıcaklık okunamadı, yeniden bağlanılıyor");
            }
            Err(e) if !reported => {
                warn!("{e}");
                reported = true;
            }
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_secs(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_downloads_are_well_formed() {
        for p in [&PAWNIO_SETUP, &PAWNIO_MODULES] {
            assert!(p.url.starts_with("https://github.com/namazso/"), "{}", p.url);
            assert!(p.sha256.len() == 64 && p.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            assert!(p.size > 0 && !p.name.contains(['/', '\\']));
        }
    }

    #[test]
    fn entry_names() {
        assert!(safe_entry("AMDFamily17.bin"));
        assert!(safe_entry("release/AMDFamily17.bin"));
        for n in ["", "/x", "\\x", "C:/x", "../AMDFamily17.bin", "a/../../x"] {
            assert!(!safe_entry(n), "{n}");
        }
    }
}
