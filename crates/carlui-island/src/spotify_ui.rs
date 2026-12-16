//! Masaüstü Spotify'ın karıştır düğmesine ekran erişilebilirliğiyle (UI
//! Automation) basar. Web API akıllı karıştırmayı açtıramıyor; Spotify'ın kendi
//! düğmesi ise kapalı → karıştır → akıllı karıştır → kapalı sırasını dolaşıyor
//! (akıllı karıştırma o liste için yoksa kapalı ↔ karıştır). Pencere öne
//! getirilmez. Düğme bulunamazsa `false` döner; çağıran Web API'ye düşer.
//!
//! Düğme adı dile göre değişir ("Enable shuffle", "Karıştırmayı etkinleştir"…).
//! Çalma listesi sayfasında da bir karıştır düğmesi olabilir: alt çubuktaki,
//! yani ekranda en alttaki seçilir.

use carlui_core::{info, win};
use std::time::Duration;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

/// Karıştır düğmesinin adında geçen sözcükler (küçük harf).
const WORDS: &[&str] = &["shuffle", "karıştır", "karistir", "aleatori", "zufall", "aléatoire", "casuale"];
/// Chromium erişilebilirlik ağacını ilk sorguda kurar: birkaç kez denenir.
const TRIES: usize = 3;
const STEP: Duration = Duration::from_millis(500);

/// Spotify'ın ana pencereleri (başlıklı Chromium pencereleri).
fn windows_of_spotify() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let out = &mut *(l.0 as *mut Vec<HWND>);
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class) as usize;
        if String::from_utf16_lossy(&class[..n]).starts_with("Chrome_WidgetWin") && GetWindowTextLengthW(h) > 0 && win::window_exe(h).ends_with("\\spotify.exe") {
            out.push(h);
        }
        TRUE
    }
    let mut out: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut Vec<HWND> as isize));
    }
    out
}

fn is_shuffle(name: &str) -> bool {
    let n = name.to_lowercase();
    WORDS.iter().any(|w| n.contains(w))
}

/// Penceredeki alt çubuk karıştır düğmesi.
unsafe fn find(ua: &IUIAutomation, hwnd: HWND) -> Result<Option<IUIAutomationElement>> {
    let buttons = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
    let list = ua.ElementFromHandle(hwnd)?.FindAll(TreeScope_Descendants, &buttons)?;
    let mut best: Option<(i32, IUIAutomationElement)> = None;
    for i in 0..list.Length()? {
        let Ok(e) = list.GetElement(i) else { continue };
        if !e.CurrentName().is_ok_and(|n| is_shuffle(&n.to_string())) {
            continue;
        }
        let top = e.CurrentBoundingRectangle().map(|r| r.top).unwrap_or(i32::MIN);
        // Eşitlikte ağaçta sonraki (alt çubuk sayfanın sonunda gelir).
        if best.as_ref().is_none_or(|(t, _)| top >= *t) {
            best = Some((top, e));
        }
    }
    Ok(best.map(|(_, e)| e))
}

unsafe fn press(e: &IUIAutomationElement) -> Result<()> {
    if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
        return p.Invoke();
    }
    e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?.Toggle()
}

/// Spotify'ın karıştır düğmesine bir kez basar. Bloklar (en çok ~1,5 sn);
/// arka plan iş parçacığından çağrılmalı.
pub fn press_shuffle() -> bool {
    let wins = windows_of_spotify();
    if wins.is_empty() {
        return false;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let ua: Result<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
        let Ok(ua) = ua else { return false };
        for t in 0..TRIES {
            if t > 0 {
                std::thread::sleep(STEP);
            }
            for &h in &wins {
                if let Ok(Some(e)) = find(&ua, h) {
                    match press(&e) {
                        Ok(()) => return true,
                        Err(err) => info!("Spotify karıştır düğmesine basılamadı: {err}"),
                    }
                }
            }
        }
    }
    info!("Spotify karıştır düğmesi bulunamadı");
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dugme_adlari() {
        for n in ["Enable shuffle", "Enable Smart Shuffle", "Disable shuffle", "Karıştırmayı etkinleştir", "Akıllı Karıştır'ı etkinleştir", "Karıştırmayı devre dışı bırak"] {
            assert!(is_shuffle(n), "{n}");
        }
        for n in ["Previous", "Önceki", "Enable repeat", "Play"] {
            assert!(!is_shuffle(n), "{n}");
        }
    }
}
