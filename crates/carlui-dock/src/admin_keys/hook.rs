//! Yardımcının klavye kancası ve Win basışının kararı.

use crate::start_guard::elevated;
use carlui_core::{
    config::{self, WinKey},
    info,
    keys::{Combo, Mods},
};
use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR};
use windows::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// Dock'un da kullandığı, hiçbir şeye bağlı olmayan "maske" tuşu: Win ile
/// birlikte görülünce Windows Başlat'ı açmaz.
const MASK_KEY: u16 = 0xE8;

/// Win'in tek başına basılıp bırakıldığını izler.
#[derive(Default)]
pub(super) struct Win {
    down: bool,
    used: bool,
}

impl Win {
    /// Bir tuş olayı; Win tek başına bırakıldıysa `true`.
    pub(super) fn on(&mut self, is_win: bool, down: bool) -> bool {
        if is_win {
            if down {
                if !self.down {
                    self.used = false;
                }
                self.down = true;
                false
            } else {
                let alone = self.down && !self.used;
                self.down = false;
                alone
            }
        } else {
            if down && self.down {
                self.used = true;
            }
            false
        }
    }
}

thread_local! {
    static STATE: RefCell<Win> = RefCell::new(Win::default());
    /// Basışı yutulan tuş (0 = yok): tekrarı ve bırakması da yutulur.
    static EATEN: Cell<u32> = const { Cell::new(0) };
}

/// Win dışındaki, dock'un kancasının göremediği kısayollar.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    /// Dock'taki n. uygulama (1…9).
    App(usize),
    Clipboard,
}

/// Basılan tuş, ayardaki kısayollardan biri mi? Pano kısayolu yalnızca Win
/// içeriyorsa buradadır; öbürlerini ada RegisterHotKey ile kendisi alır.
pub(super) fn shortcut(vk: u32, now: Mods, digits: Option<Mods>, clip: Option<Combo>) -> Option<Shortcut> {
    if clip.is_some_and(|c| c.mods.win && c.mods == now && c.vk == vk) {
        return Some(Shortcut::Clipboard);
    }
    ((0x31..=0x39).contains(&vk) && now.any() && digits == Some(now)).then(|| Shortcut::App((vk - 0x30) as usize))
}

/// Dock'a "n. uygulamayı aç" der. Tuşu bu süreç aldığı için öne geçme iznini
/// dock'a devreder; uygulamayı yetkisiz dock açar, yönetici olarak açılmaz.
fn open_app(n: usize) -> bool {
    unsafe {
        match FindWindowW(w!("CarlUI.Dock"), PCWSTR::null()) {
            Ok(h) if !h.is_invalid() => {
                let allowed = AllowSetForegroundWindow(ASFW_ANY).is_ok();
                let sent = PostMessageW(h, crate::input::WM_APP_WINKEY, WPARAM(n), LPARAM(0)).is_ok();
                report(n, allowed, sent);
                sent
            }
            _ => {
                std::thread::spawn(move || info!("uygulama {n}: dock penceresi bulunamadı"));
                false
            }
        }
    }
}

/// Sonucu kancayı bekletmeden günlüğe yazar: öndeki pencere değişti mi?
fn report(n: usize, allowed: bool, sent: bool) {
    let before = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let now = unsafe { GetForegroundWindow() };
        info!("uygulama {n}: öne geçme izni {allowed}, iletildi {sent}, öndeki değişti {} ({})", now.0 as isize != before, carlui_core::win::class_name(now));
    });
}

/// Tuş bir kısayolsa çalıştırır; tuş yutulacaksa `true`.
fn run_shortcut(vk: u32) -> bool {
    let win = held(VK_LWIN) || held(VK_RWIN);
    let now = Mods { ctrl: held(VK_CONTROL), alt: held(VK_MENU), shift: held(VK_SHIFT), win };
    // Düz yazı yazarken ayar dosyası okunmasın.
    if !(win || now.any() && (0x31..=0x39).contains(&vk)) || !blind_spot() {
        return false;
    }
    let cfg = config::load();
    let clip = if cfg.clipboard.enabled { cfg.shortcuts.clipboard_combo() } else { None };
    let Some(hit) = shortcut(vk, now, cfg.shortcuts.app_number_mods(), clip) else { return false };
    // Değiştirici "kullanıldı" sayılsın: Başlat / Alt menüsü açılmasın. İletmeden
    // önce gönderilir: son girdi bu süreçten gelmiş sayılmazsa Windows öne geçme
    // iznini devrettirmez, dock da yönetici penceresinin önüne geçemez.
    unsafe {
        SendInput(&[key(MASK_KEY, false), key(MASK_KEY, true)], std::mem::size_of::<INPUT>() as i32);
    }
    match hit {
        Shortcut::App(n) => open_app(n),
        Shortcut::Clipboard => carlui_core::win::toggle_clip(),
    }
}

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    }
}

pub(super) fn install() -> Option<HHOOK> {
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), None, 0).ok() }
}

fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) as u16 & 0x8000 != 0 }
}

/// Öndeki pencere yönetici mi (dock'un kancası kör mü)?
fn blind_spot() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    !fg.is_invalid() && elevated(fg) && !carlui_core::win::window_like_game(fg)
}

/// Ayara göre CarlUI menüsünü ya da aramayı açar; açtıysa `true`.
fn open() -> bool {
    match config::load().shortcuts.win_key {
        WinKey::Windows => false,
        WinKey::Search => carlui_core::win::toggle_search(),
        WinKey::Menu => carlui_core::win::toggle_start() || carlui_core::win::toggle_search(),
    }
}

/// Gerçek Win bırakmasını yutar; yerine maske + Win bırakması gönderir.
fn release_quietly(win: u16) {
    unsafe {
        SendInput(&[key(MASK_KEY, false), key(MASK_KEY, true), key(win, true)], std::mem::size_of::<INPUT>() as i32);
    }
}

unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: WH_KEYBOARD_LL kancasında code >= 0 iken lp geçerli bir KBDLLHOOKSTRUCT'tur.
        let info = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let msg = wp.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let vk = info.vkCode;
        let is_win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;
        if info.flags.0 & LLKHF_INJECTED.0 == 0 && (down || up) {
            let alone = STATE.with(|s| s.borrow_mut().on(is_win, down));
            let modifier = [VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(held);
            if alone && !modifier && blind_spot() && open() {
                release_quietly(vk as u16);
                return LRESULT(1);
            }
            if !is_win {
                if EATEN.get() == vk {
                    if up {
                        EATEN.set(0);
                    }
                    return LRESULT(1);
                }
                if down && run_shortcut(vk) {
                    EATEN.set(vk);
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
