//! dwm.exe'yi ya da explorer.exe'yi bulma, DLL'i yükletme ve içindeki işlevleri çağırma.

use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    time::Duration,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Security::*,
        System::{
            Diagnostics::{Debug::WriteProcessMemory, ToolHelp::*},
            LibraryLoader::*,
            Memory::*,
            RemoteDesktop::ProcessIdToSessionId,
            Threading::*,
        },
        UI::WindowsAndMessaging::{GetShellWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_SHUTTINGDOWN},
    },
};

const CALL_MS: u32 = 10_000;

pub struct Target {
    pid: u32,
    h: HANDLE,
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.h);
        }
    }
}

impl Target {
    /// En çok `wait` bekler; kapandıysa çıkış kodu.
    pub fn exited(&self, wait: Duration) -> Option<u32> {
        unsafe {
            if WaitForSingleObject(self.h, wait.as_millis() as u32) != WAIT_OBJECT_0 {
                return None;
            }
            let mut code = 0;
            let _ = GetExitCodeProcess(self.h, &mut code);
            Some(code)
        }
    }

    /// `f` adresini hedef sürecin içinde ayrı bir iş parçacığında çağırır.
    unsafe fn call(&self, f: *const c_void, arg: *const c_void) -> Result<u32> {
        let start: LPTHREAD_START_ROUTINE = std::mem::transmute(f);
        let t = CreateRemoteThread(self.h, None, 0, start, Some(arg), 0, None)?;
        let mut code = 0;
        let r = if WaitForSingleObject(t, CALL_MS) == WAIT_OBJECT_0 { GetExitCodeThread(t, &mut code) } else { Err(Error::from(ERROR_TIMEOUT)) };
        let _ = CloseHandle(t);
        r.map(|_| code)
    }
}

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

/// Bu oturumun dwm.exe'si.
fn find() -> Option<u32> {
    unsafe {
        let mut mine = 0;
        ProcessIdToSessionId(GetCurrentProcessId(), &mut mine).ok()?;
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut pid = None;
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            let mut at = u32::MAX;
            if wide(&e.szExeFile).eq_ignore_ascii_case("dwm.exe") && ProcessIdToSessionId(e.th32ProcessID, &mut at).is_ok() && at == mine {
                pid = Some(e.th32ProcessID);
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        pid
    }
}

/// `pid` içinde adı `want`e uyan modüller: (adres, yol).
fn modules(pid: u32, want: impl Fn(&str) -> bool) -> Result<Vec<(usize, PathBuf)>> {
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid)?;
        let mut e = MODULEENTRY32W { dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
        let mut v = Vec::new();
        let mut more = Module32FirstW(s, &mut e).is_ok();
        while more {
            if want(&wide(&e.szModule).to_lowercase()) {
                v.push((e.modBaseAddr as usize, PathBuf::from(wide(&e.szExePath))));
            }
            more = Module32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        Ok(v)
    }
}

fn debug_right() -> Result<()> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t)?;
        let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let r = LookupPrivilegeValueW(PCWSTR::null(), SE_DEBUG_NAME, &mut p.Privileges[0].Luid).and_then(|_| AdjustTokenPrivileges(t, false, Some(&p), 0, None, None));
        // Yetki verilmese de çağrı başarılı döner; asıl sonuç son hatada.
        let e = GetLastError();
        let _ = CloseHandle(t);
        r?;
        e.ok()
    }
}

pub fn open() -> Result<Target> {
    debug_right()?;
    open_pid(find().ok_or_else(|| Error::from(ERROR_NOT_FOUND))?)
}

/// Masaüstünün sahibi olan explorer.exe; yeniden başlıyorsa `None`.
pub fn open_shell() -> Result<Option<Target>> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)) };
    // Windows'un kabuğu yerine başka bir program konmuş olabilir.
    if pid == 0 || modules(pid, |m| m == "explorer.exe")?.is_empty() {
        return Ok(None);
    }
    open_pid(pid).map(Some)
}

fn open_pid(pid: u32) -> Result<Target> {
    let rights = PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ | PROCESS_SYNCHRONIZE;
    let d = Target { pid, h: unsafe { OpenProcess(rights, false, pid)? } };
    // Yalnız Microsoft imzalı DLL kabul ediyorsa hiç deneme (ilk bit).
    let mut flags = 0u32;
    unsafe { GetProcessMitigationPolicy(d.h, ProcessSignaturePolicy, &mut flags as *mut u32 as *mut c_void, 4)? };
    if flags & 1 != 0 {
        return Err(Error::from(ERROR_NOT_SUPPORTED));
    }
    Ok(d)
}

/// İşlevin DLL başından uzaklığı; dosya eşlenir ama kodu çalışmaz.
pub fn export_offset(dll: &Path, name: PCSTR) -> Result<usize> {
    unsafe {
        let m = LoadLibraryExW(&HSTRING::from(dll.as_os_str()), None, DONT_RESOLVE_DLL_REFERENCES)?;
        let f = GetProcAddress(m, name).map(|f| f as usize - m.0 as usize);
        let _ = FreeLibrary(m);
        f.ok_or_else(|| Error::from(ERROR_PROC_NOT_FOUND))
    }
}

/// DLL yüklü değilse yükler, sonra `Ac`'ı çağırır; dönen onun kodudur.
pub fn enable(d: &Target, dll: &Path) -> Result<u32> {
    let name = dll.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let offset = export_offset(dll, s!("Ac"))?;
    let base = || modules(d.pid, |m| m == name).map(|v| v.first().map(|m| m.0));
    let at = match base()? {
        Some(a) => a,
        None => {
            load(d, dll)?;
            base()?.ok_or_else(|| Error::from(ERROR_MOD_NOT_FOUND))?
        }
    };
    unsafe { d.call((at + offset) as *const c_void, std::ptr::null()) }
}

fn load(d: &Target, dll: &Path) -> Result<()> {
    unsafe {
        let path: Vec<u16> = HSTRING::from(dll.as_os_str()).as_wide().iter().copied().chain([0]).collect();
        let bytes = path.len() * 2;
        // kernel32 her süreçte aynı adrestedir.
        let f = GetProcAddress(GetModuleHandleW(w!("kernel32.dll"))?, s!("LoadLibraryW")).ok_or_else(|| Error::from(ERROR_PROC_NOT_FOUND))?;
        let m = VirtualAllocEx(d.h, None, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if m.is_null() {
            return Err(Error::from_win32());
        }
        WriteProcessMemory(d.h, m, path.as_ptr() as *const c_void, bytes, None)?;
        // Zaman aşımında yol belleği bırakılmaz: iş parçacığı hâlâ okuyor olabilir.
        d.call(f as *const c_void, m)?;
        let _ = VirtualFreeEx(d.h, m, 0, MEM_RELEASE);
        Ok(())
    }
}

/// Yüklü kancaları söküp DLL'i hedef süreçten çıkarır. Sökülemezse (ya da eski
/// sürümse) yalnız etkisizleştirir; DLL yeniden başlatana kadar bellekte kalır.
pub fn disable(d: &Target, is_hook: impl Fn(&str) -> bool) -> Result<()> {
    for (at, path) in modules(d.pid, is_hook)? {
        unsafe {
            if let Ok(off) = export_offset(&path, s!("Sok")) {
                if d.call((at + off) as *const c_void, std::ptr::null())? == 1 {
                    let f = GetProcAddress(GetModuleHandleW(w!("kernel32.dll"))?, s!("FreeLibrary")).ok_or_else(|| Error::from(ERROR_PROC_NOT_FOUND))?;
                    d.call(f as *const c_void, at as *const c_void)?;
                    continue;
                }
            }
            d.call((at + export_offset(&path, s!("Kapat"))?) as *const c_void, std::ptr::null())?;
        }
    }
    Ok(())
}

/// Kapanan DWM'nin yerine oturum sürerken yenisi açıldı mı?
pub fn replaced(old: &Target) -> bool {
    std::thread::sleep(Duration::from_secs(3));
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) == 0 && find().is_some_and(|p| p != old.pid) }
}
