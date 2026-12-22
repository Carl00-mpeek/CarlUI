//! Spotify Soloist: masaüstü uygulaması yerine arka planda çalışan küçük
//! Spotify Connect oynatıcısı. Arama ve çalma listeleri yine Web API'den
//! gelir; Soloist yalnızca sesi çalan cihazdır ("CarlUI" adıyla görünür).
//!
//! Dosyalar Spotify'ın resmî adresinden kullanıcı istediğinde indirilir ve
//! dağıtılmaz. Her sürüm yapım tarihinden 90 gün sonra açılmaz (çıkış kodu
//! 10); Ayarlar'daki aynı düğme yenisini indirir.
//!
//! Süreç bu sürece bir iş nesnesiyle bağlanır: CarlUI nasıl kapanırsa
//! kapansın Soloist de kapanır. Başka bir süreç (Ayarlar) kapatabilsin diye
//! kimliği `run.pid`'e yazılır.

use crate::{store, Error};
use carlui_core::paths;
use std::{
    io::{Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            JobObjects::*,
            Threading::{GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, CREATE_NO_WINDOW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE},
        },
    },
};

/// Resmî Windows x64 paketi.
pub const URL: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
/// Spotify Connect'te görünen cihaz adı.
pub const NAME: &str = "CarlUI";
const EXE: &str = "soloist.exe";
/// Önbellek sınırı (MB); şarkılar yeniden indirilmesin diye.
const CACHE_MB: &str = "1024";
/// Süresi dolmuş sürümün çıkış kodu.
const EXPIRED: i32 = 10;
/// Açılışta hemen kapanırsa (anahtar yanlış, süre dolmuş) bu süre içinde kapanır.
const EARLY_EXIT: Duration = Duration::from_millis(1500);
const STILL_ACTIVE: u32 = 259;

struct Run {
    child: Child,
    /// Kapanınca Soloist de kapanır.
    job: isize,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(|e| e.into_inner())
}

fn root() -> PathBuf {
    paths::data_dir().join("soloist")
}

fn bin() -> PathBuf {
    root().join("bin")
}

fn pid_file() -> PathBuf {
    root().join("run.pid")
}

fn expired_mark() -> PathBuf {
    root().join("expired")
}

fn installed_mark() -> PathBuf {
    root().join("installed")
}

fn volume_file() -> PathBuf {
    root().join("volume")
}

fn parse_volume(s: &str) -> Option<u8> {
    s.trim().parse().ok().filter(|v| *v <= 100)
}

/// Son bilinen ses düzeyi (0–100); hiç kaydedilmediyse `None`.
fn volume() -> Option<u8> {
    parse_volume(&std::fs::read_to_string(volume_file()).ok()?)
}

/// Ses düzeyini saklar: Soloist bunu kendisi hatırlamaz, her açılışta
/// `-i` ile verilir (verilmezse %40'tan başlar).
pub(crate) fn remember_volume(pct: u8) {
    let pct = pct.min(100);
    if volume() != Some(pct) {
        if let Err(e) = std::fs::write(volume_file(), pct.to_string()) {
            warn!("Soloist ses düzeyi kaydedilemedi: {e}");
        }
    }
}

/// `dir`'de ya da bir alt klasöründe `soloist.exe`.
fn find_exe(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join(EXE);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join(EXE)).find(|p| p.is_file())
}

pub fn exe() -> Option<PathBuf> {
    find_exe(&bin())
}

/// İndirilmiş mi?
pub fn installed() -> bool {
    exe().is_some()
}

/// İndirildiği an (Unix saniyesi).
pub fn installed_at() -> Option<u64> {
    std::fs::read_to_string(installed_mark()).ok()?.trim().parse().ok()
}

/// Son açılışta "süresi doldu" diye kapandı mı?
pub fn expired() -> bool {
    expired_mark().is_file()
}

/// Spotify'ın verdiği anahtar biçimi: `spak_…`.
pub fn valid_key(k: &str) -> bool {
    k.len() > 12 && k.starts_with("spak_") && k.bytes().all(|b| b.is_ascii_graphic() && b != b'"')
}

/// Anahtar kayıtlı mı?
pub fn has_key() -> bool {
    !store::load().soloist_key.is_empty()
}

/// Kayıtlı anahtarın son dört karakteri (gösterim için).
pub fn key_hint() -> Option<String> {
    let k = store::soloist_key(&store::load())?;
    let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    Some(format!("spak_…{tail}"))
}

pub fn set_key(key: &str) -> bool {
    let key = key.trim();
    if !valid_key(key) {
        return false;
    }
    let mut s = store::load();
    let ok = store::set_soloist_key(&mut s, key) && store::save(&s);
    if ok {
        info!("Soloist anahtarı kaydedildi");
    }
    ok
}

/// Anahtarı siler ve Soloist'i kapatır.
pub fn clear_key() {
    stop();
    let mut s = store::load();
    s.soloist_key.clear();
    store::save(&s);
    info!("Soloist anahtarı silindi");
}

/// `sp` Soloist'le mi çalar (anahtar var ve indirilmiş)?
pub fn enabled() -> bool {
    has_key() && installed()
}

/// Soloist çalışıyor mu (bu süreç ya da başka bir CarlUI süreci açtıysa)?
pub fn running() -> bool {
    {
        let mut g = lock();
        if let Some(r) = g.as_mut() {
            match r.child.try_wait() {
                Ok(None) => return true,
                Ok(Some(st)) => {
                    if st.code() == Some(EXPIRED) {
                        mark_expired();
                    }
                    if let Some(r) = g.take() {
                        drop_run(r);
                    }
                    let _ = std::fs::remove_file(pid_file());
                    return false;
                }
                Err(_) => return false,
            }
        }
    }
    other().is_some_and(|h| {
        unsafe {
            let _ = CloseHandle(h);
        }
        true
    })
}

fn mark_expired() {
    warn!("Soloist: sürümün süresi dolmuş");
    let _ = std::fs::write(expired_mark(), b"");
}

fn drop_run(mut r: Run) {
    let _ = r.child.kill();
    let _ = r.child.wait();
    if r.job != 0 {
        unsafe {
            let _ = CloseHandle(HANDLE(r.job as _));
        }
    }
}

/// `run.pid`'deki süreç hâlâ bizim Soloist'imizse tutamacı.
fn other() -> Option<HANDLE> {
    let pid: u32 = std::fs::read_to_string(pid_file()).ok()?.trim().parse().ok()?;
    let want = exe()?;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let mut code = 0u32;
        let same = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok()
            && String::from_utf16_lossy(&buf[..n as usize]).eq_ignore_ascii_case(&want.to_string_lossy())
            && GetExitCodeProcess(h, &mut code).is_ok()
            && code == STILL_ACTIVE;
        if same {
            Some(h)
        } else {
            let _ = CloseHandle(h);
            None
        }
    }
}

fn tie_to_us(child: &Child) -> isize {
    unsafe {
        let Ok(job) = CreateJobObjectW(None, None) else { return 0 };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of_val(&info) as u32;
        let tied = SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as _, size).and_then(|_| AssignProcessToJobObject(job, HANDLE(child.as_raw_handle() as _)));
        if let Err(e) = tied {
            warn!("Soloist sürece bağlanamadı: {e}");
            let _ = CloseHandle(job);
            return 0;
        }
        job.0 as isize
    }
}

/// Çalışmıyorsa açar. `Ok(true)`: şimdi açıldı (Spotify'da görünmesi birkaç
/// saniye sürer). Engelleyicidir (en çok ~1,5 sn).
pub fn start() -> Result<bool, Error> {
    if running() {
        return Ok(false);
    }
    let key = store::soloist_key(&store::load()).ok_or_else(|| Error::Soloist(t!("Soloist anahtarı kayıtlı değil (Ayarlar → Arama ve pano).", "No Soloist key saved (Settings → Search and clipboard).").into()))?;
    let exe = exe().ok_or_else(|| Error::Soloist(t!("Soloist indirilmemiş (Ayarlar → Arama ve pano).", "Soloist isn't downloaded (Settings → Search and clipboard).").into()))?;
    let root = root();
    let (data, cache) = (root.join("data"), root.join("cache"));
    for d in [&data, &cache] {
        let _ = std::fs::create_dir_all(d);
    }
    // Günlük her açılışta baştan yazılır; -v verilmez.
    let log = std::fs::File::create(root.join("soloist.log")).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
    let vol = volume().map(|v| ["-i".to_string(), v.to_string()]);
    let mut child = Command::new(&exe)
        .current_dir(exe.parent().unwrap_or(&root))
        .args(["-n", NAME, "-k", &key, "-z", CACHE_MB])
        .args(vol.iter().flatten())
        .arg("-D")
        .arg(&data)
        .arg("-C")
        .arg(&cache)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map_err(|e| Error::Soloist(t!(format!("Soloist açılamadı: {e}"), format!("Couldn't start Soloist: {e}"))))?;
    let job = tie_to_us(&child);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < EARLY_EXIT {
        if let Ok(Some(st)) = child.try_wait() {
            if job != 0 {
                unsafe {
                    let _ = CloseHandle(HANDLE(job as _));
                }
            }
            return Err(match st.code() {
                Some(EXPIRED) => {
                    mark_expired();
                    Error::SoloistExpired
                }
                c => {
                    let c = c.unwrap_or(-1);
                    warn!("Soloist açılışta kapandı: {c}");
                    Error::Soloist(t!(
                        format!("Soloist açılamadı (kod {c}). Anahtarı Ayarlar → Arama ve pano'dan denetle."),
                        format!("Soloist didn't start (code {c}). Check the key in Settings → Search and clipboard.")
                    ))
                }
            });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::write(pid_file(), child.id().to_string());
    let _ = std::fs::remove_file(expired_mark());
    info!("Soloist açıldı (pid {})", child.id());
    *lock() = Some(Run { child, job });
    Ok(true)
}

/// Kapatır; bir şey kapandıysa `true`.
pub fn stop() -> bool {
    let mine = lock().take();
    let stopped = if let Some(r) = mine {
        drop_run(r);
        true
    } else if let Some(h) = other() {
        unsafe {
            let ok = TerminateProcess(h, 0).is_ok();
            let _ = CloseHandle(h);
            ok
        }
    } else {
        false
    };
    let _ = std::fs::remove_file(pid_file());
    if stopped {
        info!("Soloist kapatıldı");
    }
    stopped
}

/// Güvenlik duvarı kuralının adı. Telefon "CarlUI"yi bulup eşleşmek için
/// Soloist'in dinlediği porta yerel ağdan bağlanır; ağ "Ortak" ise Windows
/// bunu kural olmadan sessizce engeller (Soloist penceresiz açıldığı için
/// "erişime izin ver" sorusu da çıkmaz).
pub const FW_RULE: &str = "CarlUI Soloist";

static FW_CACHE: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);

/// Soloist'e yerel ağdan gelen bağlantılar için etkin bir izin kuralı var mı?
/// (Okumak yönetici istemez; sonuç birkaç saniye saklanır.)
pub fn lan_allowed() -> bool {
    if let Some((at, ok)) = *FW_CACHE.lock().unwrap_or_else(|e| e.into_inner()) {
        if at.elapsed() < Duration::from_secs(5) {
            return ok;
        }
    }
    let ok = exe().is_some_and(|exe| fw_rule_ok(&exe));
    *FW_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), ok));
    ok
}

fn fw_rule_ok(exe: &Path) -> bool {
    use windows::{
        core::BSTR,
        Win32::{
            NetworkManagement::WindowsFirewall::{INetFwPolicy2, NetFwPolicy2, NET_FW_ACTION_ALLOW, NET_FW_RULE_DIR_IN},
            System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
        },
    };
    let want = exe.to_string_lossy().to_lowercase();
    let check = || unsafe {
        let Ok(p) = CoCreateInstance::<_, INetFwPolicy2>(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) else { return false };
        let Ok(r) = p.Rules().and_then(|rs| rs.Item(&BSTR::from(FW_RULE))) else { return false };
        r.Enabled().is_ok_and(|e| e.0 != 0)
            && r.Action().is_ok_and(|a| a == NET_FW_ACTION_ALLOW)
            && r.Direction().is_ok_and(|d| d == NET_FW_RULE_DIR_IN)
            && r.ApplicationName().is_ok_and(|a| a.to_string().to_lowercase() == want)
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let ok = check();
        if init {
            CoUninitialize();
        }
        ok
    }
}

/// netsh için tek komut satırı: aynı adlı eski kural silinir, yenisi
/// yalnızca bu exe ve yalnızca yerel alt ağ için eklenir.
fn fw_command(exe: &Path) -> String {
    let p = exe.to_string_lossy();
    format!(
        "/c \"netsh advfirewall firewall delete rule name=\"{FW_RULE}\" >nul 2>&1 & netsh advfirewall firewall add rule name=\"{FW_RULE}\" dir=in action=allow program=\"{p}\" remoteip=localsubnet profile=any enable=yes >nul\""
    )
}

/// Kuralı ekler: Windows yönetici onayı sorar (UAC). Engelleyicidir; onay
/// verilmezse ya da eklenemezse nedenini döndürür.
pub fn allow_lan(owner: isize) -> Result<(), String> {
    use windows::{
        core::{w, HSTRING, PCWSTR},
        Win32::{
            Foundation::{HWND, ERROR_CANCELLED},
            System::Threading::WaitForSingleObject,
            UI::{
                Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
                WindowsAndMessaging::SW_HIDE,
            },
        },
    };
    let exe = exe().ok_or_else(|| t!("Önce Soloist'i indir.", "Download Soloist first.").to_string())?;
    let args = HSTRING::from(fw_command(&exe));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND(owner as _),
        lpVerb: w!("runas"),
        lpFile: w!("cmd.exe"),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(if e.code() == ERROR_CANCELLED.to_hresult() { t!("Yönetici izni verilmedi.", "Admin rights were declined.").to_string() } else { e.message().to_string() });
        }
        if !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, 30_000);
            let _ = CloseHandle(info.hProcess);
        }
    }
    *FW_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if lan_allowed() {
        info!("Soloist için yerel ağ izni eklendi");
        Ok(())
    } else {
        Err(t!("Güvenlik duvarı kuralı eklenemedi.", "Couldn't add the firewall rule.").to_string())
    }
}

/// Resmî paketi indirir ve `bin`'e açar; çalışan Soloist önce kapatılır.
/// `progress(indirilen, toplam)`; toplam bilinmiyorsa 0. Engelleyicidir.
pub fn download(progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    let root = root();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let part = root.join("download.zip.part");
    let r = fetch(&part, progress, cancel).and_then(|_| install(&part, &root));
    let _ = std::fs::remove_file(&part);
    sweep_old(&root);
    if let Err(e) = &r {
        warn!("Soloist indirilemedi: {e}");
    } else {
        info!("Soloist indirildi");
    }
    r
}

fn fetch(part: &Path, progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    let conn = carlui_dl::http::get(URL, "").map_err(|f| f.text())?;
    let total = conn.length();
    let mut f = std::fs::File::create(part).map_err(|e| at("create", part, e))?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    progress(0, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(t!("Vazgeçildi.", "Cancelled.").into());
        }
        let n = conn.read(&mut buf)?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| at("write", part, e))?;
        done += n as u64;
        progress(done, total);
    }
    if done == 0 || (total > 0 && done != total) {
        return Err(t!("İndirme yarım kaldı.", "The download was incomplete.").into());
    }
    f.sync_all().map_err(|e| at("sync", part, e))
}

/// Paketi her seferinde yeni bir `bin.new.*`'ye açar, sonra `bin`'in yerine koyar.
fn install(zip_path: &Path, root: &Path) -> Result<(), String> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let new = root.join(format!("bin.new.{stamp}"));
    std::fs::create_dir_all(&new).map_err(|e| at("mkdir", &new, e))?;
    unpack(zip_path, &new)?;
    if find_exe(&new).is_none() {
        return Err(t!("Pakette soloist.exe yok.", "The package has no soloist.exe.").into());
    }
    stop();
    let old = root.join("bin");
    // Eski klasör silinmez, kenara taşınır: antivirüs exe'yi tararken klasör
    // uzun süre silinemiyor (os error 32) ama taşınabiliyor. Kapanan sürecin
    // kısa süreli kilitleri için yeniden denenir.
    if old.exists() {
        let aside = root.join(format!("bin.old.{stamp}"));
        patiently(|| std::fs::rename(&old, &aside)).map_err(|e| at("move", &old, e))?;
    }
    patiently(|| std::fs::rename(&new, &old)).map_err(|e| at("rename", &new, e))?;
    sweep_old(root);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = std::fs::write(installed_mark(), now.to_string());
    let _ = std::fs::remove_file(expired_mark());
    Ok(())
}

/// Kenara taşınmış eski sürümleri ve yarım kalmış açmaları silmeyi dener;
/// kilitli olan bir dahakine kalır.
fn sweep_old(root: &Path) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("bin.old.") || n.starts_with("bin.new") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Dosya kilidi (paylaşım/erişim ihlali) geçene dek en çok ~30 sn dener.
fn patiently(mut op: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let mut waited = Duration::ZERO;
    loop {
        match op() {
            Err(e) if waited < Duration::from_secs(30) && locked(&e) => {
                std::thread::sleep(Duration::from_millis(250));
                waited += Duration::from_millis(250);
            }
            r => return r,
        }
    }
}

/// Hata iletisine adımı ve dosya adını ekler (günlükte hangi adımın düştüğü görünsün).
fn at(step: &str, path: &Path, e: std::io::Error) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    format!("{e} [{step} {name}]")
}

/// ERROR_ACCESS_DENIED (5), ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33),
/// ERROR_DIR_NOT_EMPTY (145): geçici kilitlerde görülenler.
fn locked(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33 | 145))
}

/// Yalnızca hedefin içine düşen adlar çıkarılır (`enclosed_name`).
fn unpack(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| at("open", zip_path, e))?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 256 * 1024];
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = e.enclosed_name() else { continue };
        let out = dest.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut w = std::fs::File::create(&out).map_err(|e| at("create", &out, e))?;
        loop {
            let n = e.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n]).map_err(|e| at("write", &out, e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kilit_gecene_dek_bekler() {
        let mut n = 0;
        let r = patiently(|| {
            n += 1;
            if n < 3 { Err(std::io::Error::from_raw_os_error(32)) } else { Ok(()) }
        });
        assert!(r.is_ok() && n == 3);
        assert!(patiently(|| Err(std::io::Error::from_raw_os_error(2))).is_err());
    }

    #[test]
    fn ses_duzeyi_cozulur() {
        assert_eq!(parse_volume("30\n"), Some(30));
        assert_eq!(parse_volume("0"), Some(0));
        assert_eq!(parse_volume("100"), Some(100));
        for bad in ["", "101", "-5", "300", "x"] {
            assert_eq!(parse_volume(bad), None);
        }
    }

    #[test]
    fn anahtar_bicimi() {
        assert!(valid_key("spak_abcdefghijklmnop"));
        assert!(!valid_key("spak_"));
        assert!(!valid_key("abc_abcdefghijklmnop"));
        assert!(!valid_key("spak_abc defghijklmnop"));
    }

    #[test]
    fn paket_acilir_ve_disari_tasmaz() {
        let dir = std::env::temp_dir().join(format!("carlui-soloist-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zp = dir.join("p.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            w.start_file("soloist/soloist.exe", o).unwrap();
            w.write_all(b"MZ").unwrap();
            w.start_file("../evil.txt", o).unwrap();
            w.write_all(b"x").unwrap();
            w.finish().unwrap();
        }
        let dest = dir.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        unpack(&zp, &dest).unwrap();
        assert_eq!(find_exe(&dest), Some(dest.join("soloist").join(EXE)));
        assert!(!dir.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
