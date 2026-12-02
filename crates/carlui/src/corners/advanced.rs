//! Gelişmiş (deneysel) köşe kipi: köşeleri DWM'nin kendisi çizer. Bunun için
//! `dwm.exe`'ye bir DLL (`carlui-dwm.dll`) yüklenir; DLL `uDWM.dll`'in pencere
//! çerçevesi işlevlerini kancalar (OpenGlass ve DWMBlurGlass'ın yöntemi). Bu
//! işlevlerin adresleri her Windows derlemesinde değiştiği için yalnızca
//! denenmiş derlemelerde ve adresler Microsoft'un sembol sunucusundaki PDB'den
//! doğrulanabildiğinde çalışır.
//!
//! Bu dosya kipin "kapısı" ve yükleyicisi:
//! 1. Koşulları denetler (`blocker`): Win10, yönetici, DLL kurulu, oturumda
//!    DWM çökmemiş.
//! 2. `C:\Windows\System32\uDWM.dll`'in damgasını ve PDB kimliğini okur.
//! 3. Gereken iç işlevlerin adreslerini PDB'den çözüp
//!    `%ProgramData%\CarlUI\dwm\udwm.cfg`'ye yazar (önbelleğe alır).
//! 4. DLL'i DWM'nin okuyabileceği bir yere koyar ve `dwm.exe`'ye yükler.
//! 5. DLL'in açtığı denetim penceresini görünce kancanın kurulduğunu anlar.
//!
//! Her adım başarısız olursa neden döner ve çağıran güvenli kipe geçer. DWM
//! yeniden başlarsa (`lost`) o oturumda bir daha denenmez.

use carlui_core::{info, os, paths, update, warn};
use std::collections::HashMap;
use std::ffi::c_void;
use std::io::Cursor;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Security::{AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenElevation, LUID_AND_ATTRIBUTES, SE_DEBUG_NAME, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY},
        System::{
            Diagnostics::{Debug::WriteProcessMemory, ToolHelp::*},
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Memory::*,
            RemoteDesktop::ProcessIdToSessionId,
            Threading::*,
        },
        UI::WindowsAndMessaging::{FindWindowExW, SendMessageTimeoutW, HWND_MESSAGE, SMTO_ABORTIFHUNG},
    },
};

/// Kanca DLL'inin denendiği Windows 10 derlemeleri (2004 … 22H2).
const SUPPORTED: std::ops::RangeInclusive<u32> = 19041..=19045;
/// DLL'in adı. Geliştirmede `carlui.exe` yanında derlenir; dağıtılan
/// sürümlerde kurulumda yoktur, gelişmiş kip açılınca sürüm varlığından
/// indirilir.
const PAYLOAD: &str = "carlui-dwm.dll";
/// İndirilecek DLL'in sürüm varlığı adresi.
const DLL_URL: &str = "https://github.com/Carl00-mpeek/CarlUI/releases/latest/download/carlui-dwm.dll";
/// Derleme sırasında gömülen, indirilen DLL'in beklenen SHA-256'sı. Yoksa
/// (geliştirme) yalnızca yanındaki DLL kullanılır, indirme yapılmaz.
const DLL_SHA: Option<&str> = option_env!("CARLUI_DWM_SHA");
const CLASS: PCWSTR = w!("CarlUI.Dwm");
/// DLL → aynı iletiler (bkz. `carlui-dwm`).
const WM_UNLOAD: u32 = 0x8000 + 0x51;
const WM_RESUME: u32 = 0x8000 + 0x52;
/// DWM sanal hesabı grubu (`Window Manager Group`): DLL ve ayar dosyasını
/// okuyabilmesi için bu gruba izin verilir.
const DWM_GROUP_SID: &str = "*S-1-5-90-0";
const NO_WINDOW: u32 = 0x0800_0000; // CREATE_NO_WINDOW

/// Bu oturumda DWM çöktü ya da yükleme başarısız oldu: bir daha deneme.
static GAVE_UP: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
        let _ = CloseHandle(token);
        ok && e.TokenIsElevated != 0
    }
}

/// Gelişmiş kipe neden geçilemeyeceği; geçilebiliyorsa `None`.
pub fn blocker() -> Option<&'static str> {
    if GAVE_UP.load(Acquire) {
        return Some("bu oturumda DWM yeniden başladı ya da kanca yüklenemedi");
    }
    if !SUPPORTED.contains(&os::build()) {
        return Some("bu Windows derlemesi desteklenmiyor");
    }
    if !elevated() {
        return Some("yönetici yetkisi yok");
    }
    // DLL yanında yoksa indirilir; bunun için beklenen SHA gömülü olmalı.
    if !paths::sibling_exe(PAYLOAD).exists() && DLL_SHA.map(str::len) != Some(64) {
        return Some("DWM kanca DLL'i bu derlemede yok");
    }
    None
}

/// Gelişmiş kipi açmayı dener. Başarısızsa neden döner; çağıran güvenli kipe geçer.
pub fn start(_radius: u32) -> std::result::Result<(), &'static str> {
    if ACTIVE.load(Acquire) {
        return Ok(());
    }
    if let Some(why) = blocker() {
        return Err(why);
    }
    match bring_up() {
        Ok(()) => {
            ACTIVE.store(true, Release);
            info!("gelişmiş köşeler açıldı");
            Ok(())
        }
        Err(e) => {
            warn!("gelişmiş köşeler açılamadı: {e}");
            GAVE_UP.store(true, Release);
            Err("DWM kancası kurulamadı")
        }
    }
}

/// Yükleme akışı. Hata metni günlüğe yazılır.
fn bring_up() -> std::result::Result<(), String> {
    // Zaten yüklüyse (önceki `stop` boşaltmayı beklerken yeniden açıldı):
    // DLL'e "boşaltmaktan vazgeç" de, yeniden yükleme.
    if let Some(h) = hook_window() {
        unsafe {
            SendMessageTimeoutW(h, WM_RESUME, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 2000, None);
        }
        return Ok(());
    }
    let udwm = std::fs::read(system_udwm()).map_err(|e| format!("uDWM.dll okunamadı: {e}"))?;
    let (stamp, size, pdb_id) = pe_info(&udwm).ok_or("uDWM.dll çözümlenemedi")?;
    if !cached_cfg_ok(stamp, size) {
        let url = format!("https://msdl.microsoft.com/download/symbols/uDWM.pdb/{pdb_id}/uDWM.pdb");
        let pdb = update::download_as(&url, "Microsoft-Symbol-Server/10.0").ok_or("uDWM.pdb indirilemedi")?;
        let syms = resolve(&pdb, size)?;
        write_cfg(stamp, size, &syms)?;
        info!("gelişmiş köşeler: uDWM sembolleri çözüldü ({} işlev)", syms.len());
    }
    let dll = stage_dll()?;
    enable_debug_priv();
    let pid = find_dwm().ok_or("oturumun dwm.exe'si bulunamadı")?;
    inject(pid, &dll)?;
    // Kanca kurulunca DLL denetim penceresini açar; ~3 sn bekle.
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        if hook_window().is_some() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("kanca doğrulanamadı (adresler uyuşmadı olabilir)".into())
}

fn system_udwm() -> PathBuf {
    let win = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    win.join("System32").join("uDWM.dll")
}

/// PE başlığından: TimeDateStamp, SizeOfImage ve sembol sunucusu PDB kimliği
/// (`{GUID}{Age}`). Yalnızca 64-bit PE.
fn pe_info(b: &[u8]) -> Option<(u32, u32, String)> {
    let rd32 = |o: usize| -> Option<u32> { b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())) };
    let rd16 = |o: usize| -> Option<u16> { b.get(o..o + 2).map(|s| u16::from_le_bytes(s.try_into().unwrap())) };
    let nt = rd32(0x3C)? as usize;
    if b.get(nt..nt + 4)? != b"PE\0\0" {
        return None;
    }
    let stamp = rd32(nt + 8)?;
    let opt = nt + 24;
    if rd16(opt)? != 0x20B {
        return None; // PE32+ değil
    }
    let size = rd32(opt + 56)?; // SizeOfImage
    // Bölüm tablosu (RVA → dosya ofseti eşlemi için).
    let nsec = rd16(nt + 6)? as usize;
    let opt_size = rd16(nt + 20)? as usize;
    let sec0 = opt + opt_size;
    let rva_to_off = |rva: u32| -> Option<usize> {
        for i in 0..nsec {
            let s = sec0 + i * 40;
            let va = rd32(s + 12)?;
            let vsz = rd32(s + 8)?;
            let rsz = rd32(s + 16)?;
            let ptr = rd32(s + 20)?;
            let span = vsz.max(rsz);
            if rva >= va && rva < va + span {
                return Some((rva - va + ptr) as usize);
            }
        }
        None
    };
    // Debug veri dizini (DataDirectory[6]).
    let dbg_rva = rd32(opt + 112 + 6 * 8)?;
    let dbg_size = rd32(opt + 112 + 6 * 8 + 4)? as usize;
    let dbg_off = rva_to_off(dbg_rva)?;
    // IMAGE_DEBUG_DIRECTORY girdileri (28 bayt); CodeView (tür 2) aranır.
    for i in 0..(dbg_size / 28) {
        let e = dbg_off + i * 28;
        if rd32(e + 12)? != 2 {
            continue;
        }
        let cv_off = rd32(e + 24)? as usize; // PointerToRawData (dosya ofseti)
        if b.get(cv_off..cv_off + 4)? != b"RSDS" {
            continue;
        }
        let g = &b[cv_off + 4..cv_off + 20];
        let age = rd32(cv_off + 20)?;
        let d1 = u32::from_le_bytes(g[0..4].try_into().unwrap());
        let d2 = u16::from_le_bytes(g[4..6].try_into().unwrap());
        let d3 = u16::from_le_bytes(g[6..8].try_into().unwrap());
        let mut id = format!("{d1:08X}{d2:04X}{d3:04X}");
        for b in &g[8..16] {
            id.push_str(&format!("{b:02X}"));
        }
        id.push_str(&format!("{age:X}"));
        return Some((stamp, size, id));
    }
    None
}

/// PDB'nin genel sembollerinden gereken işlevlerin RVA'ları.
fn resolve(pdb: &[u8], image_size: u32) -> std::result::Result<HashMap<&'static str, u32>, String> {
    use pdb::FallibleIterator;
    // udwm.cfg anahtarı ← tam (karıştırılmış) sembol adı. 3D türevlerini
    // kapmamak için tam eşleşme.
    const WANT: &[(&str, &str)] = &[
        ("vtable", "??_7CTopLevelWindow@@6B@"),
        ("validate", "?ValidateVisual@CTopLevelWindow@@UEAAJXZ"),
        ("dtor", "??_ECTopLevelWindow@@MEAAPEAXI@Z"),
        ("actual_rect", "?GetActualWindowRect@CTopLevelWindow@@QEBA?AUtagRECT@@_N00@Z"),
        ("create_rect", "?CreateRectangleGeometry@ResourceHelper@@SAJHHHHPEAPEAVCRectangleGeometryProxy@@@Z"),
        ("set_rect", "?SetRectangle@CRectangleGeometryProxy@@QEAAJMMMMMMMMMMMM_N@Z"),
        ("set_clip", "?SetClip@CVisualProxy@@QEAAJPEAVCBaseGeometryProxy@@@Z"),
        ("release", "?Release@CBaseObject@@QEAAKXZ"),
    ];
    let mut p = pdb::PDB::open(Cursor::new(pdb.to_vec())).map_err(|e| format!("PDB açılamadı: {e}"))?;
    let syms = p.global_symbols().map_err(|e| e.to_string())?;
    let am = p.address_map().map_err(|e| e.to_string())?;
    let mut out: HashMap<&'static str, u32> = HashMap::new();
    let mut it = syms.iter();
    while let Some(s) = it.next().map_err(|e| e.to_string())? {
        if let Ok(pdb::SymbolData::Public(d)) = s.parse() {
            let name = d.name.to_string();
            if let Some((key, _)) = WANT.iter().find(|(_, n)| *n == name.as_ref()) {
                if let Some(rva) = d.offset.to_rva(&am) {
                    if rva.0 != 0 && rva.0 < image_size {
                        out.insert(key, rva.0);
                    }
                }
            }
        }
    }
    if let Some((k, _)) = WANT.iter().find(|(k, _)| !out.contains_key(k)) {
        return Err(format!("uDWM.pdb'de sembol yok: {k}"));
    }
    Ok(out)
}

fn cfg_dir() -> PathBuf {
    std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| "C:\\ProgramData".into()).join("CarlUI").join("dwm")
}

/// Mevcut `udwm.cfg` bu uDWM yapısı için mi (damga+boyut eşleşiyor mu).
fn cached_cfg_ok(stamp: u32, size: u32) -> bool {
    let Ok(text) = std::fs::read_to_string(cfg_dir().join("udwm.cfg")) else { return false };
    let get = |k: &str| text.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).and_then(|(_, v)| u32::from_str_radix(v.trim(), 16).ok()));
    get("stamp") == Some(stamp) && get("size") == Some(size)
}

fn write_cfg(stamp: u32, size: u32, syms: &HashMap<&str, u32>) -> std::result::Result<(), String> {
    let dir = cfg_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut s = format!("stamp={stamp:x}\nsize={size:x}\n");
    for (k, v) in syms {
        s.push_str(&format!("{k}={v:x}\n"));
    }
    std::fs::write(dir.join("udwm.cfg"), s).map_err(|e| e.to_string())?;
    Ok(())
}

/// DLL baytlarını verir: geliştirmede `carlui.exe` yanındaki dosyadan, yoksa
/// sürüm varlığından indirip SHA-256 ile doğrulayarak.
fn dll_bytes() -> std::result::Result<Vec<u8>, String> {
    let sib = paths::sibling_exe(PAYLOAD);
    if let Ok(b) = std::fs::read(&sib) {
        return Ok(b);
    }
    let sha = DLL_SHA.filter(|s| s.len() == 64).ok_or("DWM DLL'i bu derlemede yok")?;
    // Daha önce indirilmişse ve doğruysa yeniden indirme.
    let cached = cfg_dir().join(PAYLOAD);
    if let Ok(b) = std::fs::read(&cached) {
        if update::sha256(&b) == sha.to_lowercase() {
            return Ok(b);
        }
    }
    info!("gelişmiş köşeler: DWM DLL'i indiriliyor");
    let data = update::download(DLL_URL).ok_or("DWM DLL'i indirilemedi")?;
    update::verify(&data, sha)?;
    let dir = cfg_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(&cached, &data).map_err(|e| e.to_string())?;
    Ok(data)
}

/// DLL'i DWM'nin okuyabileceği yere (içeriğe göre adlandırarak) koyar ve
/// DWM grubuna izin verir. Adres döner.
fn stage_dll() -> std::result::Result<PathBuf, String> {
    let bytes = dll_bytes()?;
    let full = update::sha256(&bytes);
    let tag = &full[..16.min(full.len())];
    let dir = cfg_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Eski sürümleri temizle (DWM o an birini tutmuyorsa).
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("carlui-dwm-") && n.ends_with(".dll") && !n.contains(tag) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let dst = dir.join(format!("carlui-dwm-{tag}.dll"));
    if !dst.exists() {
        std::fs::write(&dst, &bytes).map_err(|e| format!("DLL kopyalanamadı: {e}"))?;
    }
    // DWM sanal hesabının klasörü (DLL + udwm.cfg + günlük) okuyup yazabilmesi için.
    grant_dwm(&dir);
    Ok(dst)
}

/// Klasöre DWM grubu için okuma/çalıştırma izni verir (icacls).
fn grant_dwm(dir: &Path) {
    let _ = std::process::Command::new("icacls")
        .arg(dir)
        .arg("/grant")
        .arg(format!("{DWM_GROUP_SID}:(OI)(CI)(RX)"))
        .arg("/T")
        .creation_flags(NO_WINDOW)
        .output();
}

fn enable_debug_priv() {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(None, SE_DEBUG_NAME, &mut luid).is_ok() {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            let _ = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

/// Bizimle aynı oturumdaki `dwm.exe`'nin pid'i.
fn find_dwm() -> Option<u32> {
    unsafe {
        let mut want = 0u32;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut want);
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let name = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]);
                if name.eq_ignore_ascii_case("dwm.exe") {
                    let mut sess = u32::MAX;
                    let _ = ProcessIdToSessionId(e.th32ProcessID, &mut sess);
                    if sess == want {
                        found = Some(e.th32ProcessID);
                        break;
                    }
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// DLL'i hedef sürece `LoadLibraryW` ile yükletir.
fn inject(pid: u32, dll: &Path) -> std::result::Result<(), String> {
    unsafe {
        let wide: Vec<u16> = dll.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        let proc = OpenProcess(PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ, false, pid).map_err(|e| format!("dwm.exe açılamadı: {e}"))?;
        let guard = Handle(proc);
        let mem = VirtualAllocEx(proc, None, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if mem.is_null() {
            return Err("dwm.exe'de bellek ayrılamadı".into());
        }
        let r = (|| {
            WriteProcessMemory(proc, mem, wide.as_ptr() as *const c_void, bytes, None).map_err(|e| format!("yol yazılamadı: {e}"))?;
            let k32 = GetModuleHandleW(w!("kernel32.dll")).map_err(|e| e.to_string())?;
            let load = GetProcAddress(k32, s!("LoadLibraryW")).ok_or("LoadLibraryW bulunamadı")?;
            let start: LPTHREAD_START_ROUTINE = Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(*mut c_void) -> u32>(load));
            let th = CreateRemoteThread(proc, None, 0, start, Some(mem), 0, None).map_err(|e| format!("uzak iş parçacığı açılamadı: {e}"))?;
            WaitForSingleObject(th, 10000);
            let _ = CloseHandle(th);
            Ok(())
        })();
        let _ = VirtualFreeEx(proc, mem, 0, MEM_RELEASE);
        drop(guard);
        r
    }
}

/// DLL'in yalnızca-ileti denetim penceresi (kanca kuruluysa vardır).
fn hook_window() -> Option<HWND> {
    unsafe { FindWindowExW(HWND_MESSAGE, HWND::default(), CLASS, PCWSTR::null()).ok().filter(|h| !h.0.is_null()) }
}

/// Gelişmiş kip açıksa kapatır (DLL'e "kancaları sök" der).
pub fn stop() {
    if ACTIVE.swap(false, AcqRel) {
        if let Some(h) = hook_window() {
            unsafe {
                SendMessageTimeoutW(h, WM_UNLOAD, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 3000, None);
            }
        }
        info!("gelişmiş köşeler kapatıldı");
    }
}

/// DWM yeniden başladı (çökme ya da sürücü sıfırlanması). Kancalar gitti;
/// bu oturumda güvenli kipte kal.
pub fn lost() {
    if ACTIVE.swap(false, AcqRel) {
        warn!("DWM yeniden başladı; köşeler güvenli kipe döndü");
    }
    GAVE_UP.store(true, Release);
}

pub fn active() -> bool {
    ACTIVE.load(Acquire)
}

/// Kapanışta tutamacı kapatan koruyucu.
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
