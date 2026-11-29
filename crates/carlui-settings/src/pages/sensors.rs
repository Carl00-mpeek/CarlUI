//! Bu modül "PawnIO, CarlUI'den sonra kurulunca CPU sıcaklığı nasıl açılır?"
//! sorununu çözüyor. Görevi normalde kurucu kaydeder; o an sürücü yoksa bir
//! daha kaydeden olmaz. Buradaki satır durumu gösterir, gerekirse yönetici
//! izniyle `carlui-sensors.exe --setup` çalıştırır: PawnIO yoksa resmî
//! kurucusunu indirip açar, AMD'de modülü indirir, görevi kaydeder.
//! Kurulum arka planda sürer; pencere bu sırada donmaz.

use crate::{
    ui::{Flow, P},
    Act, App,
};
use carlui_sys::temp;
use carlui_ui::paint::R;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::InvalidateRect,
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::{
            Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
};

/// Kurulum sürüyor mu; bittiğinde gösterilecek ileti (başarılıysa boş).
static BUSY: AtomicBool = AtomicBool::new(false);
static NOTE: Mutex<Option<String>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Live,
    Unsupported,
    NoDriver,
    Ready,
}

fn state(live: bool, supported: bool, driver: bool) -> State {
    match (live, supported, driver) {
        (true, ..) => State::Live,
        (_, false, _) => State::Unsupported,
        (_, _, false) => State::NoDriver,
        _ => State::Ready,
    }
}

pub fn paint(_app: &App, p: &mut P, f: &mut Flow) {
    let live = temp::reader_live();
    let st = state(live, temp::supported(), temp::driver_installed());
    let busy = BUSY.load(Ordering::Relaxed);
    let label = t!("CPU sıcaklığı okuyucusu", "CPU temperature reader");
    let base = match st {
        State::Live => t!("Çalışıyor.", "Running."),
        State::Unsupported => t!("Bu işlemci desteklenmiyor (Intel ya da AMD Ryzen/EPYC gerekir).", "This CPU isn't supported (needs Intel or AMD Ryzen/EPYC)."),
        State::NoDriver => t!("İsteğe bağlı: PawnIO sürücüsüyle çekirdeğin kendi sıcaklığı okunur. Kur'a basınca resmî kurucusu indirilip açılır.", "Optional: with the PawnIO driver the core's own temperature is read. Set up downloads and opens its official installer."),
        State::Ready => t!("PawnIO kurulu, okuyucu çalışmıyor. Bir kez yönetici izni ister.", "PawnIO is installed but the reader isn't running. Asks for admin rights once."),
    };
    // Okuyucu yokken sürücüsüz kaynaklardan biri (HWiNFO, ACPI) iş görüyor olabilir.
    let fallback = if live {
        ""
    } else {
        match temp::read().map(|t| t.source) {
            Some(temp::Source::Hwinfo) => t!(" Şu an sürücüsüz olarak HWiNFO'dan okunuyor.", " Currently read from HWiNFO, no driver needed."),
            Some(temp::Source::Acpi) => t!(" Şu an sürücüsüz olarak ACPI ısı bölgesinden okunuyor (yaklaşık).", " Currently read from the ACPI thermal zone, no driver needed (approximate)."),
            _ => t!(" Sürücüsüz bir kaynak bulunamadı (HWiNFO açık değil, ısı bölgesi yok ya da sabit); sıcaklık \"—\" görünür.", " No driver-free source found (HWiNFO not running, thermal zone missing or fixed); temperature shows \"—\"."),
        }
    };
    let text = format!("{base}{fallback}");
    // Canlıysa eski bir hata iletisi kalmasın.
    let note = NOTE.lock().ok().and_then(|n| n.clone()).filter(|_| st != State::Live);
    let desc = if busy {
        t!("Kuruluyor… PawnIO penceresi açıldıysa oradan tamamlayın.", "Setting up… if the PawnIO window opened, finish it there.").to_string()
    } else {
        note.unwrap_or(text)
    };
    let button = match st {
        State::Ready | State::NoDriver if !busy => Some(('\u{E7EF}', t!("Kur", "Set up"), Act::SensorsSetup)),
        _ => None,
    };
    // Okuyucunun durumu ve kurulum hatası kartta görünür kalır.
    let r = f.row_sub(p, label, "", &desc, None, if button.is_some() { 120.0 } else { 0.0 });
    if let Some((icon, name, act)) = button {
        p.button(R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 32.0) / 2.0, 104.0, 32.0), Some(icon), name, act, true, false);
    }
}

/// Kurulumu arka planda başlatır; bitince pencere yeniden çizilir.
pub fn setup(owner: HWND) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Ok(mut n) = NOTE.lock() {
        *n = None;
    }
    let h = owner.0 as isize;
    let r = std::thread::Builder::new().name("sensors-setup".into()).spawn(move || {
        let note = run(HWND(h as _));
        if let Ok(mut n) = NOTE.lock() {
            *n = note;
        }
        BUSY.store(false, Ordering::SeqCst);
        unsafe {
            let _ = InvalidateRect(HWND(h as _), None, false);
        }
    });
    if r.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// `carlui-sensors.exe --setup` çıkış kodunu iletiye çevirir.
fn exit_note(code: u32) -> Option<String> {
    match code {
        0 => None,
        2 => Some(t!("PawnIO kurulmadı (indirilemedi ya da kurulum kapatıldı).", "PawnIO wasn't installed (download failed or the installer was closed).").into()),
        3 => Some(t!("AMD modülü indirilemedi; bağlantıyı denetleyip tekrar deneyin.", "Couldn't download the AMD module; check the connection and try again.").into()),
        _ => Some(t!("Görev kaydedilemedi; sensors günlüğüne bakın.", "Couldn't register the task; check the sensors log.").into()),
    }
}

fn run(owner: HWND) -> Option<String> {
    let file = HSTRING::from(carlui_core::paths::sibling_exe("carlui-sensors.exe").as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: owner,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: w!("--setup"),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Some(if e.code() == ERROR_CANCELLED.to_hresult() { t!("Yönetici izni verilmedi.", "Admin rights were declined.").to_string() } else { e.message().to_string() });
        }
        if !info.hProcess.is_invalid() {
            // PawnIO kurucusu kullanıcı bitirene kadar açık kalabilir.
            WaitForSingleObject(info.hProcess, 15 * 60_000);
            let mut code = 0u32;
            let got = GetExitCodeProcess(info.hProcess, &mut code).is_ok();
            let _ = CloseHandle(info.hProcess);
            if got && code != 259 {
                if let Some(n) = exit_note(code) {
                    return Some(n);
                }
            }
        }
    }
    // Görev başlayıp ilk ölçümü yazana kadar kısa bir süre tanı.
    let end = Instant::now() + Duration::from_secs(6);
    while Instant::now() < end {
        if temp::reader_live() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Some(t!("Görev kuruldu ama sıcaklık gelmedi; sensors günlüğüne bakın.", "The task was set up but no temperature arrived; check the sensors log.").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_follows_what_is_missing() {
        assert_eq!(state(true, false, false), State::Live);
        assert_eq!(state(false, false, true), State::Unsupported);
        assert_eq!(state(false, true, false), State::NoDriver);
        assert_eq!(state(false, true, true), State::Ready);
    }

    #[test]
    fn exit_codes() {
        assert!(exit_note(0).is_none());
        for c in [2, 3, 4, 1] {
            assert!(exit_note(c).is_some(), "{c}");
        }
    }
}
