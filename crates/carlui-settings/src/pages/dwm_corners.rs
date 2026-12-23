//! Bu modül "Windows 10 pencerelere yuvarlak köşe vermiyor" sorununun ayarı
//! (deneysel, varsayılan kapalı). İşi `carlui-corners.exe` yapar; burada yalnız
//! yönetici izniyle kurulur ya da kaldırılır. Durum ayar dosyasında değil,
//! yardımcının bıraktığı satırda durur (`carlui_core::dwm_corners`).
//! Windows 11 köşeleri kendisi yuvarladığı için orada hiç görünmez.

use super::admin_keys::elevate;
use crate::{
    ui::{Flow, P},
    Act,
};
use carlui_core::dwm_corners::{self as shared, State};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use windows::{
    core::*,
    Win32::{Foundation::*, Graphics::Gdi::InvalidateRect},
};

static BUSY: AtomicBool = AtomicBool::new(false);
static NOTE: Mutex<Option<String>> = Mutex::new(None);

fn describe(s: Option<State>) -> &'static str {
    match s {
        None => t!("Deneysel · ekran bir an kararabilir · yönetici izni ister", "Experimental · the screen may flicker · asks for admin rights"),
        Some(State::Starting | State::Loading) => t!("Açılıyor…", "Turning on…"),
        Some(State::On) => t!("Açık · hile korumalı oyunlardan önce kapatıp bilgisayarı yeniden başlat", "On · turn off and restart the PC before games with anti-cheat"),
        Some(State::Vanguard) => t!("Vanguard çalışıyor; o kapanınca açılacak", "Vanguard is running; turns on once it is closed"),
        Some(State::AntiCheat) => t!("Bir hile koruması çalışıyor; bu oturumda açılmadı", "An anti-cheat is running; not turned on in this session"),
        Some(State::Late) => t!("Hile koruması başladı! Oyuna girmeden kapatıp bilgisayarı yeniden başlat", "An anti-cheat started! Turn this off and restart the PC before playing"),
        Some(State::Restart) => t!("Bilgisayarı yeniden başlatınca açılacak", "Turns on after you restart the PC"),
        Some(State::Crashed) => t!("Windows'un görüntü yöneticisi çöktü, ayar kendini kapattı", "The Windows display manager crashed, so this turned itself off"),
        Some(State::Unsupported) => t!("Bu Windows sürümünde desteklenmiyor", "Not supported on this Windows version"),
        Some(State::Failed) => t!("Açılamadı; corners günlüğüne bak", "Couldn't turn on; check the corners log"),
    }
}

pub fn paint(p: &mut P, f: &mut Flow) {
    if carlui_core::os::is_win11() {
        return;
    }
    let state = shared::state();
    let on = state.is_some_and(State::enabled);
    let sub = if BUSY.load(Ordering::Relaxed) {
        t!("Bekleniyor… yönetici iznini onayla.", "Waiting… approve the admin prompt.").to_string()
    } else if !on && !shared::supported() {
        describe(Some(State::Unsupported)).to_string()
    } else {
        NOTE.lock().ok().and_then(|n| n.clone()).unwrap_or_else(|| describe(state).to_string())
    };
    f.toggle_act(
        p,
        t!("Yuvarlak pencere köşeleri (deneysel)", "Rounded window corners (experimental)"),
        t!(
            "Windows'un pencereleri çizen parçasına (DWM) küçük bir ek yükler; bir ek de Gezgin'e yüklenir ve sağ tık menüsündeki seçimi ve Evet/Hayır gibi düğmeleri yuvarlar. Ekran bir an kararabilir, bazı pencerelerin gölgesi kaybolabilir. DWM çökerse ayar kendini kapatır. Hile korumaları bunu hile sanıp hesabını yasaklayabilir: Valorant gibi oyunlardan önce kapat ve bilgisayarı yeniden başlat. Hile koruması çalışırken yüklenmez.",
            "Loads a small add-on into the part of Windows that draws windows (DWM), and another into Explorer that rounds the selection in its right-click menu and buttons such as Yes and No. The screen may flicker and some windows may lose their shadow. If DWM crashes, this turns itself off. Anti-cheats may mistake it for a cheat and ban your account: turn it off and restart the PC before games like Valorant. It never loads while an anti-cheat is running."
        ),
        &sub,
        on,
        Act::DwmCorners(!on),
    );
}

/// Yardımcıyı kurar (`true`) ya da kaldırır; arka planda, bitince yeniden çizer.
pub fn set(owner: HWND, on: bool) {
    // Tanınmayan Windows'ta boşuna yönetici izni isteme.
    if (on && !shared::supported()) || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let h = owner.0 as isize;
    let redraw = move || unsafe {
        let _ = InvalidateRect(HWND(h as _), None, false);
    };
    let r = std::thread::Builder::new().name("dwm-corners".into()).spawn(move || {
        let note = match elevate(HWND(h as _), shared::EXE, if on { w!("--install") } else { w!("--uninstall") }) {
            Ok(0) => None,
            Ok(2) => Some(describe(Some(State::Unsupported)).to_string()),
            Ok(_) => Some(describe(Some(State::Failed)).to_string()),
            Err(e) => Some(e),
        };
        let ok = note.is_none();
        if let Ok(mut n) = NOTE.lock() {
            *n = note;
        }
        BUSY.store(false, Ordering::SeqCst);
        redraw();
        // Yardımcı durumu yazdıkça satır tazelensin; "Açık" ~20 saniye sonra gelir.
        if ok && on {
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                redraw();
                if !matches!(shared::state(), Some(State::Starting | State::Loading)) {
                    break;
                }
            }
        }
    });
    if r.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}
