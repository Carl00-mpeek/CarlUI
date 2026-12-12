//! Carl Takvim: ay görünümünde bir gün seçilir, o güne saatli hatırlatma notu
//! eklenir. Vakti gelince bildirimi ada gösterir; bu pencere yalnızca
//! `reminders.json` dosyasını yazar, kapalıyken de hatırlatmalar çalar.
//!
//! `--at x,y`: pencere bu ekran konumunda açılır (deneme için).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

#[allow(dead_code)]
#[path = "../../carlui-tools/src/field.rs"]
mod field;
mod ui;

use carlui_core::log;
use windows::{
    core::HSTRING,
    Win32::{
        System::Com::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

/// Pencere zaten açıksa öne getirir.
fn raise() -> bool {
    unsafe {
        let Ok(h) = FindWindowW(&HSTRING::from(ui::CLASS), None) else { return false };
        if h.0.is_null() {
            return false;
        }
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
        true
    }
}

fn position() -> Option<(i32, i32)> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (x, y) = args.get(args.iter().position(|a| a == "--at")? + 1)?.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn main() {
    log::init("calendar");
    carlui_ui::tone::follow(&carlui_core::config::load().theme);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if raise() {
        return;
    }
    if let Err(e) = ui::run(position()) {
        error!("takvim: {e}");
    }
}
