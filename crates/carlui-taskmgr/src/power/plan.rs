//! Güç modu = güç planı. Windows'un "overlay" modları (Ayarlar > Güç'teki
//! kaydırıcı) yalnızca Dengeli plan aktifken uygulanır; özel ya da Yüksek
//! performans planında hiçbir şey yapmaz. Bu yüzden mod düğmeleri planı
//! değiştirir:
//! - Pil tasarrufu → Güç tasarrufu planı (yoksa Dengeli + tasarruf overlay'i)
//! - Dengeli → Dengeli plan, overlay'siz
//! - Performans → kullanıcının en son kullandığı yüksek plan (ör. özel bir
//!   "Ultra Performance"), yoksa Nihai performans, o da yoksa Yüksek performans.

use windows::{
    core::*,
    Win32::{
        Foundation::{LocalFree, HLOCAL, WIN32_ERROR},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            Power::{PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme},
            Registry::HKEY,
        },
    },
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Saver,
    Balanced,
    Performance,
}

const PLAN_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const PLAN_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const PLAN_HIGH: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
const PLAN_ULTIMATE: GUID = GUID::from_u128(0xe9a42b02_d5df_448d_aa00_03f14749eb61);

const OVERLAY_SAVER: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const OVERLAY_PERF: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

fn active() -> Option<GUID> {
    let mut p: *mut GUID = std::ptr::null_mut();
    unsafe {
        if PowerGetActiveScheme(HKEY::default(), &mut p) != WIN32_ERROR(0) || p.is_null() {
            return None;
        }
        let g = *p;
        let _ = LocalFree(HLOCAL(p as _));
        Some(g)
    }
}

fn activate(g: GUID) -> bool {
    unsafe { PowerSetActiveScheme(HKEY::default(), Some(&g)) == WIN32_ERROR(0) }
}

fn exists(g: GUID) -> bool {
    let mut n = 0u32;
    unsafe { PowerReadFriendlyName(HKEY::default(), Some(&g), None, None, None, &mut n) == WIN32_ERROR(0) }
}

type GetOverlay = unsafe extern "system" fn(*mut GUID) -> u32;
type SetOverlay = unsafe extern "system" fn(GUID) -> u32;

fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe { GetProcAddress(LoadLibraryW(w!("powrprof.dll")).ok()?, name) }
}

/// Kullanıcının seçtiği overlay (plan Dengeli değilse etkisizdir).
fn overlay() -> GUID {
    let mut g = GUID::zeroed();
    if let Some(f) = powrprof(s!("PowerGetActualOverlayScheme")) {
        let f: GetOverlay = unsafe { std::mem::transmute(f) };
        unsafe { f(&mut g) };
    }
    g
}

fn set_overlay(g: GUID) -> bool {
    let Some(f) = powrprof(s!("PowerSetActiveOverlayScheme")) else { return false };
    let f: SetOverlay = unsafe { std::mem::transmute(f) };
    unsafe { f(g) == 0 }
}

/// "Performans" düğmesinin döneceği plan: en son görülen standart dışı plan.
fn memo() -> std::path::PathBuf {
    carlui_core::paths::data_dir().join("taskmgr-perf-plan.txt")
}

fn remember(g: GUID) {
    let s = format!("{:032x}", g.to_u128());
    if std::fs::read_to_string(memo()).ok().as_deref() != Some(s.as_str()) {
        let _ = std::fs::write(memo(), s);
    }
}

fn perf_plan() -> GUID {
    let saved = std::fs::read_to_string(memo()).ok().and_then(|s| u128::from_str_radix(s.trim(), 16).ok()).map(GUID::from_u128);
    saved.filter(|g| exists(*g)).or_else(|| exists(PLAN_ULTIMATE).then_some(PLAN_ULTIMATE)).unwrap_or(PLAN_HIGH)
}

pub fn mode() -> Mode {
    match active() {
        Some(PLAN_SAVER) => Mode::Saver,
        Some(PLAN_BALANCED) | None => match overlay() {
            OVERLAY_SAVER => Mode::Saver,
            OVERLAY_PERF => Mode::Performance,
            _ => Mode::Balanced,
        },
        Some(g) => {
            if g != PLAN_HIGH {
                remember(g);
            }
            Mode::Performance
        }
    }
}

pub fn set_mode(m: Mode) -> bool {
    match m {
        Mode::Saver if exists(PLAN_SAVER) => activate(PLAN_SAVER),
        Mode::Saver => activate(PLAN_BALANCED) && set_overlay(OVERLAY_SAVER),
        Mode::Balanced => {
            let ok = activate(PLAN_BALANCED);
            let _ = set_overlay(GUID::zeroed());
            ok
        }
        Mode::Performance => activate(perf_plan()),
    }
}
