//! Bu modül "Windows 10 pencerelere yuvarlak köşe vermiyor" sorununu, dwm.exe'ye
//! küçük bir kanca (hook.cpp) yükleyerek çözüyor. Deneysel ve varsayılan
//! kapalı; Ayarlar → Ekranlar ve pencereler'den, yalnız Windows 10'da açılır.
//!
//! `--install`: exe'yi ve DLL'i yalnız yöneticinin yazabildiği klasöre koyar,
//! oturum açılışında çalışan görevi kurar ve başlatır. `--watch`: görevin
//! çalıştırdığı izleyici; denetler, yükler, DWM çökerse görevi siler.
//! `--uninstall`: kancayı etkisizleştirir, görevi ve dosyaları siler.
//! Hepsi yönetici ister.
//!
//! Korumalar:
//! - uDWM.dll tanınmıyorsa yüklenmez (hem burada hem DLL'in içinde bakılır).
//! - Hile koruması çalışıyorsa DWM'ye dokunulmaz.
//! - Yüklerken ya da sonra DWM çökerse kendini kapatır, bir daha denemez.
//!
//! Çıkış kodu: 0 tamam, 2 desteklenmiyor, 4 yapılamadı.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anticheat;
mod dwm;

use anticheat::Guard;
use carlui_core::{
    dwm_corners::{self as shared, State, TASK},
    info, log, warn,
};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{Foundation::*, Storage::FileSystem::*, System::Threading::CreateMutexW},
};

static HOOK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/corners.dll"));
const NO_WINDOW: u32 = 0x0800_0000;
/// Bu kadar süre çökme olmazsa yükleme başarılı sayılır.
const SETTLE: Duration = Duration::from_secs(20);

fn schtasks(args: &[&str]) -> bool {
    let root = std::env::var_os("SystemRoot").filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
    Command::new(PathBuf::from(root).join(r"System32\schtasks.exe")).args(args).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success())
}

fn set_state(s: State) {
    info!("durum: {}", s.name());
    if let Err(e) = std::fs::write(shared::state_file(), s.name()) {
        warn!("durum yazılamadı: {e}");
    }
}

/// Görevi siler ve nedenini bırakır; ayarlarda kapalı görünür.
fn give_up(s: State) {
    set_state(s);
    schtasks(&["/Delete", "/F", "/TN", TASK]);
}

/// DLL'in adı içeriğinden gelir: bellekte kalan eski kopya kilitli olsa da
/// yenisi yanına yazılabilir.
fn dll_name() -> String {
    format!("corners-{}.dll", &carlui_core::update::sha256(HOOK)[..12])
}

fn is_hook(name: &str) -> bool {
    name.starts_with("corners-") && name.ends_with(".dll")
}

fn install() -> i32 {
    if HOOK.is_empty() || !shared::supported() {
        warn!("bu Windows sürümü desteklenmiyor");
        return 2;
    }
    let dir = shared::dir();
    schtasks(&["/End", "/TN", TASK]);
    let exe = dir.join(shared::EXE);
    let Ok(me) = std::env::current_exe() else { return 4 };
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| copy_retry(&me, &exe)).and_then(|_| write_dll(&dir)) {
        warn!("dosyalar yazılamadı: {e}");
        return 4;
    }
    set_state(State::Starting);
    let tr = format!("\"{}\" --watch", exe.display());
    if !schtasks(&["/Create", "/F", "/TN", TASK, "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/IT"]) || !schtasks(&["/Run", "/TN", TASK]) {
        warn!("görev kurulamadı");
        give_up(State::Failed);
        return 4;
    }
    0
}

/// Biten izleyicinin exe'si bir an daha kilitli kalabilir.
fn copy_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut n = 0;
    loop {
        match std::fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(e) if n >= 20 => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
        n += 1;
    }
}

fn write_dll(dir: &Path) -> std::io::Result<()> {
    let to = dir.join(dll_name());
    for f in std::fs::read_dir(dir)?.flatten() {
        if is_hook(&f.file_name().to_string_lossy()) && f.path() != to {
            let _ = std::fs::remove_file(f.path());
        }
    }
    // DWM'de yüklüyse dosya kilitlidir; içeriği zaten aynıdır.
    if std::fs::read(&to).is_ok_and(|d| d == HOOK) {
        return Ok(());
    }
    std::fs::write(to, HOOK)
}

fn uninstall() -> i32 {
    schtasks(&["/End", "/TN", TASK]);
    if anticheat::running() == Guard::None {
        if let Err(e) = dwm::disable(is_hook) {
            warn!("kanca kapatılamadı: {e}");
        }
    } else {
        info!("hile koruması çalışıyor; DWM'ye dokunulmadı, köşeler yeniden başlatınca gider");
    }
    let exists = schtasks(&["/Query", "/TN", TASK]);
    let ok = !exists || schtasks(&["/Delete", "/F", "/TN", TASK]);
    let dir = shared::dir();
    let _ = std::fs::remove_file(shared::state_file());
    // Yüklü DLL kilitlidir: kalanlar bir sonraki açılışta silinir.
    let exe = dir.join(shared::EXE);
    let _ = (0..20).any(|_| {
        let gone = std::fs::remove_file(&exe).is_ok() || !exe.exists();
        if !gone {
            std::thread::sleep(Duration::from_millis(100));
        }
        gone
    });
    for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if (is_hook(&name) || name == shared::EXE) && std::fs::remove_file(f.path()).is_err() {
            delete_later(&f.path());
        }
    }
    if std::fs::remove_dir(&dir).is_err() && dir.exists() {
        delete_later(&dir);
    }
    info!("kaldırıldı: {ok}");
    if ok {
        0
    } else {
        4
    }
}

fn delete_later(p: &Path) {
    unsafe {
        let _ = MoveFileExW(&HSTRING::from(p.as_os_str()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
    }
}

fn watch() {
    unsafe {
        // Süreç kapanana kadar açık kalır; ikinci izleyici çıkar.
        let _lock = CreateMutexW(None, false, shared::MUTEX);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }
    if shared::state() == Some(State::Loading) {
        warn!("önceki yükleme yarıda kalmış; kapatılıyor");
        return give_up(State::Crashed);
    }
    if HOOK.is_empty() || !shared::supported() {
        return give_up(State::Unsupported);
    }
    let mut told = false;
    loop {
        match anticheat::running() {
            Guard::None => break,
            // Vanguard kapandıktan sonra yeniden başlatmadan açılmaz; beklemek güvenli.
            Guard::Vanguard => {
                if !told {
                    set_state(State::Vanguard);
                    told = true;
                }
                std::thread::sleep(Duration::from_secs(5));
            }
            Guard::Other(name) => {
                info!("{name} çalışıyor; bu oturumda yüklenmeyecek");
                return set_state(State::AntiCheat);
            }
        }
    }
    let dll = shared::dir().join(dll_name());
    // Bellekteki dosya ile diskteki aynı olmalı; değilse hiç başlama.
    if !std::fs::read(&dll).is_ok_and(|d| d == HOOK) {
        warn!("{} beklenen dosya değil", dll.display());
        return give_up(State::Failed);
    }
    let target = match dwm::open() {
        Ok(t) => t,
        Err(e) => {
            warn!("{e}");
            return give_up(State::Failed);
        }
    };
    set_state(State::Loading);
    let code = match dwm::enable(&target, &dll) {
        Ok(c) => c,
        Err(e) => {
            warn!("yüklenemedi: {e}");
            return give_up(if target.exited(Duration::from_secs(2)).is_some() { State::Crashed } else { State::Failed });
        }
    };
    info!("kanca yanıtı: {code}");
    match code {
        1 => {}
        2 => return give_up(State::Unsupported),
        3 => return set_state(State::Restart),
        _ => return give_up(State::Failed),
    }

    let start = Instant::now();
    let mut state = State::Loading;
    loop {
        if let Some(exit) = target.exited(Duration::from_secs(5)) {
            // Çökme kodları 0xC… ile başlar; oturum kapanışı çökme sayılmaz.
            let crash = exit >= 0x8000_0000 || dwm::replaced(&target);
            info!("dwm.exe kapandı: {exit:#x}, çökme: {crash}");
            if crash {
                give_up(State::Crashed);
            } else if state == State::Loading {
                set_state(State::On);
            }
            return;
        }
        let next = if start.elapsed() < SETTLE {
            State::Loading
        } else if state == State::Late || anticheat::running() != Guard::None {
            State::Late
        } else {
            State::On
        };
        if next != state {
            state = next;
            set_state(state);
        }
    }
}

fn main() {
    log::init("corners");
    let code = match std::env::args().nth(1).as_deref() {
        Some("--install") => install(),
        Some("--uninstall") => uninstall(),
        Some("--watch") => {
            watch();
            0
        }
        _ => 0,
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_is_embedded_and_exports_its_calls() {
        if cfg!(not(target_env = "msvc")) {
            return;
        }
        assert!(HOOK.starts_with(b"MZ"));
        assert!(is_hook(&dll_name()));
        assert!(!is_hook("kose.dll"));
        // Yalnız dosya olarak eşlenir; DLL'in kodu çalışmaz.
        let f = std::env::temp_dir().join(format!("carlui-corners-test-{}.dll", std::process::id()));
        std::fs::write(&f, HOOK).unwrap();
        let (on, off, out) = (dwm::export_offset(&f, s!("Ac")), dwm::export_offset(&f, s!("Kapat")), dwm::export_offset(&f, s!("Sok")));
        let _ = std::fs::remove_file(&f);
        let (on, off, out) = (on.unwrap(), off.unwrap(), out.unwrap());
        assert!(on > 0 && off > 0 && out > 0 && on != off && off != out && on != out);
    }
}
