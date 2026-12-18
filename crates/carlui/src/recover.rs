//! Tek kopya, onarım ve çökünce yeniden başlatma.

use super::*;

/// Güncelleme sırasında kilitli olduğu için kenara alınan eski exe'ler
/// (`*.exe.old`; örn. yönetici görevi olarak çalışan sensör). Açılışta artık
/// serbest olanlar silinir; hâlâ kullanılan sessizce kalır.
pub(super) fn sweep_old() {
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) else { return };
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if e.file_name().to_string_lossy().to_lowercase().ends_with(".exe.old") && std::fs::remove_file(e.path()).is_ok() {
            info!("eski dosya silindi: {}", e.file_name().to_string_lossy());
        }
    }
}

pub(super) const HOST_MUTEX: PCWSTR = w!("Local\\CarlUI.Host");
pub(super) const QUIT_EVENT: PCWSTR = w!("Local\\CarlUI.Quit");

/// Çalışan bir ana süreç var mı? (Pencere aramak yerine tekil-örnek mutex'ine bakılır;
/// pencere sınıfı araması bazı oturum/korumalı alan durumlarında başarısız olabiliyor.)
pub(super) fn host_running() -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, HOST_MUTEX) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

pub(super) fn quit_running(timeout: Duration) {
    unsafe {
        let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, QUIT_EVENT) else { return };
        let _ = SetEvent(ev);
        let _ = CloseHandle(ev);
    }
    let start = std::time::Instant::now();
    while host_running() && start.elapsed() < timeout {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// CarlUI ana süreci koruyucusuyla birlikte sonlandırıldıysa (Görev Yöneticisi'nde
/// "carlui.exe (2)" grubunu kapatmak) geri getirecek kimse kalmaz. Çalışan bir
/// CarlUI yoksa görev çubuğunu ve imleci geri getirir; varsa hiçbir şeye dokunmaz.
/// Anlık tekrar ve sesli klip kaldırıldı (0.9.3). Eski sürümün bıraktığı
/// geçici video parçalarını (birkaç GB olabilir) ve artık kullanılmayan Vosk
/// modelini sil. Kullanıcının kaydettiği klipler (Videolar\CarlUI) kalır.
pub(super) fn remove_old_replay() {
    let data = carlui_core::paths::data_dir();
    for dir in [data.join("replay"), data.join("models").join("vosk-tr")] {
        if dir.is_dir() {
            match std::fs::remove_dir_all(&dir) {
                Ok(()) => info!("eski anlık tekrar dosyaları silindi: {}", dir.display()),
                Err(e) => warn!("{} silinemedi: {e}", dir.display()),
            }
        }
    }
}

pub(super) fn repair() {
    log::init("carlui");
    // Koruyucu hâlâ yaşıyorsa önce o davransın.
    std::thread::sleep(Duration::from_millis(800));
    if host_running() {
        return;
    }
    if taskbar::hidden_by_us() {
        warn!("CarlUI sonlandırılmış; görev çubuğu geri getiriliyor");
        taskbar::restore();
    }
    corners::restore_leftovers();
    carlui_core::cursor::restore();
}

/// Koruyucu: ana süreç bitene kadar bekler. Bittiğinde sistem hâlâ değiştirilmiş
/// durumdaysa (çökme, Görev Yöneticisi'nden sonlandırma) görev çubuğunu geri getirir.
pub(super) fn guard(pid: u32) {
    log::init("guard");
    let mut code = 0u32;
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => {
                WaitForSingleObject(h, INFINITE);
                let _ = GetExitCodeProcess(h, &mut code);
                let _ = CloseHandle(h);
            }
            Err(e) => warn!("ana süreç açılamadı ({pid}): {e}"),
        }
    }
    // Bu arada yeni bir CarlUI başladıysa çubuk onun sorumluluğunda.
    std::thread::sleep(Duration::from_millis(300));
    if host_running() {
        return;
    }
    // 0: düzgün kapanış (--quit, oturum kapanışı); 1: Görev Yöneticisi'nden
    // bilerek sonlandırma. Bunların dışı (panik, erişim ihlali) çöküştür.
    if code != 0 && code != 1 && crash_restart_allowed() {
        warn!("ana süreç çöktü (çıkış kodu {code:#x}); CarlUI yeniden başlatılıyor");
        if let Ok(me) = std::env::current_exe() {
            if std::process::Command::new(me).spawn().is_ok() {
                return;
            }
        }
    }
    if taskbar::hidden_by_us() {
        warn!("ana süreç beklenmedik şekilde kapandı; görev çubuğu geri getiriliyor");
        taskbar::restore();
    }
    corners::restore_leftovers();
    carlui_core::cursor::restore();
}

/// Çöküş döngüsüne girmesin: 3 dakikada en çok 3 kez kendiliğinden yeniden başlat.
pub(super) fn crash_restart_allowed() -> bool {
    let file = carlui_core::paths::data_dir().join("crash-restarts.txt");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut times: Vec<u64> = std::fs::read_to_string(&file).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).filter(|&t| now.saturating_sub(t) < 180).collect();
    if times.len() >= 3 {
        carlui_core::error!("ana süreç 3 dakikada 3 kez çöktü; otomatik yeniden başlatma durduruldu");
        return false;
    }
    times.push(now);
    let _ = std::fs::write(&file, times.iter().map(|t| t.to_string()).collect::<Vec<_>>().join("\n"));
    true
}
