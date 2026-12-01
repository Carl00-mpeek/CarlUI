//! Gelişmiş (deneysel) köşe kipi: köşeleri DWM'nin kendisi çizer. Bunun için
//! `dwm.exe`'ye bir DLL (`carlui-dwm.dll`) enjekte edilip `uDWM.dll`'in
//! pencere çerçevesi işlevleri kancalanır (OpenGlass ve DWMBlurGlass'ın
//! yöntemi). Bu işlevlerin adresleri her Windows derlemesinde değiştiği için
//! yalnızca denenmiş derlemelerde çalışır.
//!
//! Bu dosya kipin "kapısı": DLL'i ancak her koşul sağlanırsa yükler, aksi
//! halde nedenini döndürür ve çağıran güvenli kipe döner. DWM yeniden
//! başlarsa (çökme dahil) `lost` çağrılır; o oturumda bir daha denenmez.
//!
//! Durum: DWM tarafındaki kanca DLL'i henüz yazılmadı; kurulumda olmadığı
//! sürece `start` her zaman `Err` döner ve güvenli kip kullanılır.

use carlui_core::{info, os, paths, warn};
use std::sync::atomic::{AtomicBool, Ordering::*};
use windows::Win32::{
    Foundation::*,
    Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// Kanca DLL'inin denendiği Windows 10 derlemeleri (2004 … 22H2).
const SUPPORTED: std::ops::RangeInclusive<u32> = 19041..=19045;
const PAYLOAD: &str = "carlui-dwm.dll";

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
    if !paths::sibling_exe(PAYLOAD).exists() {
        return Some("DWM kanca DLL'i kurulu değil");
    }
    None
}

/// Gelişmiş kipi açmayı dener. Başarısızsa neden döner; çağıran güvenli kipe geçer.
pub fn start(radius: u32) -> Result<(), &'static str> {
    if ACTIVE.load(Acquire) {
        return Ok(());
    }
    if let Some(why) = blocker() {
        return Err(why);
    }
    // Yükleyici henüz yok: DLL bulunsa bile ona hangi adreslerin kancalanacağı
    // söylenmeden enjekte etmek DWM'yi düşürebilir. Güvenli tarafta kal.
    let _ = radius;
    GAVE_UP.store(true, Release);
    Err("DWM yükleyicisi bu sürümde yok")
}

/// Gelişmiş kip açıksa kapatır (DLL'e "kancaları sök" der).
pub fn stop() {
    if ACTIVE.swap(false, AcqRel) {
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
