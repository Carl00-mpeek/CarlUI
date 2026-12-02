//! Gelişmiş pencere köşeleri (Windows 10): `dwm.exe`'nin içinde çalışan DLL.
//!
//! CarlUI (yönetici) bu DLL'i DWM'ye yükler. DLL, `uDWM.dll`'deki
//! `CTopLevelWindow` sınıfının sanal işlev tablosunda iki yuvayı değiştirir:
//! - `ValidateVisual`: pencere görseli her yenilendiğinde asıl işlev çalışır,
//!   ardından pencerenin kök görseline DWM'nin kendi yuvarlak dikdörtgen
//!   geometrisiyle kırpma konur (`CVisualProxy::SetClip`). Kenar yumuşatılmış
//!   çizilir; uygulamanın penceresine (bölgesine) dokunulmaz.
//! - Silici yıkıcı: pencere görseli silinince kaydı düşülür.
//!
//! Hangi pencerenin ne kadar yuvarlanacağına CarlUI karar verir: pencereye
//! `CarlUI.Radius` özelliğini (fiziksel piksel) koyar. Özellik yoksa ya da
//! 0 ise kırpma kaldırılır.
//!
//! `uDWM.dll`'in iç işlevlerinin adresleri her güncellemede değişir. CarlUI
//! bunları Microsoft'un sembol sunucusundaki PDB'den bulup
//! `%ProgramData%\CarlUI\dwm\udwm.cfg`'ye yazar; DLL yalnızca dosyadaki
//! damga/boyut yüklü `uDWM.dll` ile aynıysa ve tablo yuvası beklenen işlevi
//! gösteriyorsa kanca kurar. Aksi halde hiçbir şeye dokunmadan çıkar.
//!
//! Denetim: DLL `CarlUI.Dwm` adlı yalnızca-ileti penceresi açar (kanca
//! kurulduğunu da bu gösterir). `WM_UNLOAD` gelince tüm kırpmalar kaldırılır
//! (CarlUI pencereleri yeniletir), tablo eski haline döner ve DLL kendini
//! boşaltır.

#![cfg(windows)]
#![allow(clippy::missing_safety_doc)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::{DisableThreadLibraryCalls, FreeLibraryAndExitThread, GetModuleHandleW},
            Memory::{VirtualProtect, PAGE_PROTECTION_FLAGS, PAGE_READWRITE},
        },
        UI::WindowsAndMessaging::*,
    },
};

const DLL_PROCESS_ATTACH: u32 = 1;
/// CarlUI → DLL: kırpmaları kaldır ve boşal.
const WM_UNLOAD: u32 = WM_APP + 0x51;
/// CarlUI → DLL: boşaltma isteğinden vazgeç (yeniden açıldı).
const WM_RESUME: u32 = WM_APP + 0x52;
const CLASS: PCWSTR = w!("CarlUI.Dwm");
const PROP: PCWSTR = w!("CarlUI.Radius");
/// Kabul edilen en büyük yarıçap (fiziksel piksel; 20 px × %300 ölçek).
const RADIUS_MAX: isize = 64;

// `uDWM.dll` içi yerleşim (19041-19045). Yükleyici işlev baytlarıyla doğrular.
const TLW_PROXY: usize = 0x10; // CVisual::m_pProxy (CVisualProxy*)
const TLW_DATA: usize = 0x2D8; // CTopLevelWindow::m_pData (CWindowData*)
const DATA_HWND: usize = 0x28;
const DATA_RECT: usize = 0x30; // pencere dikdörtgeni (ekran, fiziksel)
const SLOT_DTOR: usize = 0;
const SLOT_VALIDATE: usize = 6;

type Validate = unsafe extern "system" fn(*mut u8, usize, usize, usize) -> i32;
type Dtor = unsafe extern "system" fn(*mut u8, u32) -> *mut u8;
type CreateRect = unsafe extern "system" fn(i32, i32, i32, i32, *mut *mut u8) -> i32;
type SetRect = unsafe extern "system" fn(*mut u8, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, bool) -> i32;
type SetClip = unsafe extern "system" fn(*mut u8, *mut u8) -> i32;
type Release = unsafe extern "system" fn(*mut u8) -> u32;
type ActualRect = unsafe extern "system" fn(*mut u8, *mut RECT, bool, bool, bool) -> *mut RECT;

struct Api {
    vtable: *mut usize,
    create_rect: CreateRect,
    set_rect: SetRect,
    set_clip: SetClip,
    release: Release,
    actual_rect: ActualRect,
}
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Api> = OnceLock::new();
static ORIG_VALIDATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_DTOR: AtomicUsize = AtomicUsize::new(0);
static UNLOADING: AtomicBool = AtomicBool::new(false);
static INFLIGHT: AtomicIsize = AtomicIsize::new(0);
static MODULE: AtomicUsize = AtomicUsize::new(0);

/// Kırpma konmuş pencere görselleri: görsel → (hwnd, yerel dikdörtgen, yarıçap).
type Applied = (isize, [i32; 4], i32);
fn applied() -> &'static Mutex<HashMap<usize, Applied>> {
    static M: OnceLock<Mutex<HashMap<usize, Applied>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

fn dir() -> std::path::PathBuf {
    std::env::var_os("ProgramData").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\ProgramData".into()).join("CarlUI").join("dwm")
}

fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir().join("dwm.log")) {
        let _ = writeln!(f, "[{}] {msg}", std::process::id());
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(inst: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(inst.0 as usize, Release);
        let _ = DisableThreadLibraryCalls(HMODULE(inst.0));
        // Yükleyici kilidi altında iş yapılmaz; kurulum ayrı iş parçacığında.
        let _ = std::thread::Builder::new().name("carlui-dwm".into()).spawn(main);
    }
    TRUE
}

/// `udwm.cfg`: `ad=onaltılık` satırları.
fn read_cfg() -> Option<HashMap<String, usize>> {
    let text = std::fs::read_to_string(dir().join("udwm.cfg")).ok()?;
    let mut m = HashMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if let Ok(n) = usize::from_str_radix(v.trim(), 16) {
                m.insert(k.trim().to_string(), n);
            }
        }
    }
    Some(m)
}

/// Yüklü modülün PE damgası ve görüntü boyutu.
unsafe fn stamp(base: *const u8) -> (u32, u32) {
    let nt = base.add(*(base.add(0x3C) as *const u32) as usize);
    (*(nt.add(8) as *const u32), *(nt.add(0x50) as *const u32))
}

/// Kanca için her şeyi doğrular; sorun varsa nedenini döndürür.
unsafe fn prepare() -> std::result::Result<Api, String> {
    let base = GetModuleHandleW(w!("uDWM.dll")).map_err(|_| "uDWM.dll yüklü değil")?.0 as *const u8;
    let cfg = read_cfg().ok_or("udwm.cfg okunamadı")?;
    let get = |k: &str| cfg.get(k).copied().ok_or_else(|| format!("udwm.cfg: {k} yok"));
    let (ts, size) = stamp(base);
    if get("stamp")? != ts as usize || get("size")? != size as usize {
        return Err(format!("uDWM.dll değişmiş (damga {ts:x}, boyut {size:x})"));
    }
    let at = |k: &str| -> std::result::Result<usize, String> {
        let rva = get(k)?;
        if rva == 0 || rva >= size as usize {
            return Err(format!("udwm.cfg: {k} geçersiz"));
        }
        Ok(base as usize + rva)
    };
    let vtable = at("vtable")? as *mut usize;
    if *vtable.add(SLOT_VALIDATE) != at("validate")? || *vtable.add(SLOT_DTOR) != at("dtor")? {
        return Err("CTopLevelWindow tablosu beklenenden farklı (başka bir kanca mı var?)".into());
    }
    // Yerleşim doğrulaması: GetActualWindowRect `mov rax,[rcx+2D8h]` ...
    // `movups xmm0,[rax+30h]` ile başlamalı.
    let ar = at("actual_rect")? as *const u8;
    let code = std::slice::from_raw_parts(ar, 0x30);
    let find = |pat: &[u8]| code.windows(pat.len()).any(|w| w == pat);
    if !find(&[0x48, 0x8B, 0x81, 0xD8, 0x02, 0x00, 0x00]) || !find(&[0x0F, 0x10, 0x40, 0x30]) {
        return Err("CTopLevelWindow yerleşimi tanınmadı".into());
    }
    Ok(Api {
        vtable,
        create_rect: std::mem::transmute::<usize, CreateRect>(at("create_rect")?),
        set_rect: std::mem::transmute::<usize, SetRect>(at("set_rect")?),
        set_clip: std::mem::transmute::<usize, SetClip>(at("set_clip")?),
        release: std::mem::transmute::<usize, Release>(at("release")?),
        actual_rect: std::mem::transmute::<usize, ActualRect>(ar as usize),
    })
}

/// Tablo yuvasını değiştirir; önceki değeri döndürür.
unsafe fn patch(slot: *mut usize, value: usize) -> Option<usize> {
    let mut old = PAGE_PROTECTION_FLAGS(0);
    VirtualProtect(slot as *const c_void, 8, PAGE_READWRITE, &mut old).ok()?;
    let prev = (*(slot as *const AtomicUsize)).swap(value, SeqCst);
    let mut tmp = PAGE_PROTECTION_FLAGS(0);
    let _ = VirtualProtect(slot as *const c_void, 8, old, &mut tmp);
    Some(prev)
}

unsafe extern "system" fn validate_hook(this: *mut u8, a: usize, b: usize, c: usize) -> i32 {
    INFLIGHT.fetch_add(1, SeqCst);
    let orig: Validate = std::mem::transmute::<usize, Validate>(ORIG_VALIDATE.load(Acquire));
    let hr = orig(this, a, b, c);
    if hr >= 0 {
        apply(this);
    }
    INFLIGHT.fetch_sub(1, SeqCst);
    hr
}

unsafe extern "system" fn dtor_hook(this: *mut u8, flags: u32) -> *mut u8 {
    INFLIGHT.fetch_add(1, SeqCst);
    if let Ok(mut m) = applied().lock() {
        m.remove(&(this as usize));
    }
    let orig: Dtor = std::mem::transmute::<usize, Dtor>(ORIG_DTOR.load(Acquire));
    let r = orig(this, flags);
    INFLIGHT.fetch_sub(1, SeqCst);
    r
}

/// Bir pencere görselinin kırpmasını CarlUI'nin isteğine getirir.
unsafe fn apply(this: *mut u8) {
    let Some(api) = API.get() else { return };
    let data = *(this.add(TLW_DATA) as *const *const u8);
    let proxy = *(this.add(TLW_PROXY) as *const *mut u8);
    if data.is_null() || proxy.is_null() {
        return;
    }
    let hwnd = *(data.add(DATA_HWND) as *const isize);
    let key = this as usize;
    let Ok(mut map) = applied().lock() else { return };
    let want = if UNLOADING.load(Acquire) || hwnd == 0 { 0 } else { GetPropW(HWND(hwnd as _), PROP).0 as isize };
    let want = want.clamp(0, RADIUS_MAX) as i32;
    let mut target = None;
    if want > 0 {
        let win = *(data.add(DATA_RECT) as *const RECT);
        let mut vis = RECT::default();
        (api.actual_rect)(this, &mut vis, false, false, false);
        let r = [vis.left - win.left, vis.top - win.top, vis.right - win.left, vis.bottom - win.top];
        if r[2] - r[0] >= 4 * want && r[3] - r[1] >= 4 * want {
            target = Some((hwnd, r, want));
        }
    }
    match target {
        None => {
            if map.remove(&key).is_some() {
                let _ = (api.set_clip)(proxy, std::ptr::null_mut());
            }
        }
        Some(t) if map.get(&key) == Some(&t) => {}
        Some(t @ (_, r, rad)) => {
            let mut geom: *mut u8 = std::ptr::null_mut();
            if (api.create_rect)(r[0], r[1], r[2] - r[0], r[3] - r[1], &mut geom) < 0 || geom.is_null() {
                return;
            }
            let f = rad as f32;
            let ok = (api.set_rect)(geom, r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32, f, f, f, f, f, f, f, f, false) >= 0 && (api.set_clip)(proxy, geom) >= 0;
            (api.release)(geom);
            if ok {
                map.insert(key, t);
            }
        }
    }
}

unsafe fn install(api: &Api) -> bool {
    ORIG_VALIDATE.store(*api.vtable.add(SLOT_VALIDATE), Release);
    ORIG_DTOR.store(*api.vtable.add(SLOT_DTOR), Release);
    if patch(api.vtable.add(SLOT_DTOR), dtor_hook as *const () as usize).is_none() {
        return false;
    }
    if patch(api.vtable.add(SLOT_VALIDATE), validate_hook as *const () as usize).is_none() {
        patch(api.vtable.add(SLOT_DTOR), ORIG_DTOR.load(Acquire));
        return false;
    }
    true
}

/// Tabloyu eski haline getirir (yuvalarda hâlâ bizim işlevlerimiz varsa).
unsafe fn uninstall(api: &Api) -> bool {
    let v = api.vtable;
    if *v.add(SLOT_VALIDATE) != validate_hook as *const () as usize || *v.add(SLOT_DTOR) != dtor_hook as *const () as usize {
        return false;
    }
    patch(v.add(SLOT_VALIDATE), ORIG_VALIDATE.load(Acquire));
    patch(v.add(SLOT_DTOR), ORIG_DTOR.load(Acquire));
    true
}

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_UNLOAD => {
                UNLOADING.store(true, Release);
                let _ = SetTimer(h, 1, 50, None);
                LRESULT(1)
            }
            WM_RESUME => {
                UNLOADING.store(false, Release);
                let _ = KillTimer(h, 1);
                LRESULT(1)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

fn main() {
    unsafe {
        let api = match prepare() {
            Ok(a) => a,
            Err(e) => {
                log(&format!("kanca kurulmadı: {e}"));
                return;
            }
        };
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, CLASS, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, inst, None) else {
            log("denetim penceresi açılamadı");
            return;
        };
        // DWM sistem bütünlüğünde çalışır; CarlUI'nin iletileri geçebilsin.
        for m in [WM_UNLOAD, WM_RESUME] {
            let _ = ChangeWindowMessageFilterEx(hwnd, m, MSGFLT_ALLOW, None);
        }
        let api = API.get_or_init(|| api);
        if !install(api) {
            log("tablo yuvası değiştirilemedi");
            let _ = DestroyWindow(hwnd);
            return;
        }
        log("kanca kuruldu");
        let mut since: Option<Instant> = None;
        let mut msg = MSG::default();
        loop {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                break;
            }
            if msg.message == WM_TIMER && msg.hwnd == hwnd {
                if !UNLOADING.load(Acquire) {
                    since = None;
                    continue;
                }
                let start = *since.get_or_insert_with(Instant::now);
                let empty = applied().lock().map(|m| m.is_empty()).unwrap_or(false);
                // Kırpmalar kalktı (ya da yenilenmeyen pencereler için 3 sn geçti).
                if empty || start.elapsed() > Duration::from_secs(3) {
                    if !empty {
                        log("bazı pencerelerin kırpması kaldırılamadı; DLL bellekte kalıyor");
                        let _ = KillTimer(hwnd, 1);
                        since = None;
                        continue;
                    }
                    break;
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(hwnd);
        if !uninstall(api) {
            log("tabloda başka bir kanca var; DLL bellekte kalıyor");
            return;
        }
        // Kancanın içinde iş parçacığı kalmasın.
        let t = Instant::now();
        while INFLIGHT.load(SeqCst) != 0 && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        if INFLIGHT.load(SeqCst) != 0 {
            log("kanca hâlâ kullanımda; DLL bellekte kalıyor");
            return;
        }
        log("kanca kaldırıldı");
        FreeLibraryAndExitThread(HMODULE(MODULE.load(Acquire) as _), 0);
    }
}
