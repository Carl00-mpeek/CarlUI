//! Yardımcının klavye kancası ve Win basışının kararı.

use crate::start_guard::elevated;
use carlui_core::config::{self, WinKey};
use std::cell::RefCell;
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
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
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
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
