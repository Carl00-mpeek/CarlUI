//! CarlUI İndirmeler: indirme yöneticisinin penceresi. Bağlantı yapıştırıp
//! indirme başlatma, süren indirmeleri duraklatma/sürdürme, geçmiş ve
//! bağlantı kopyalama. İndirmeyi CarlUI adası yapar; bu pencere kayıt
//! dosyasını okur ve komutları veri yoluyla gönderir.
//!
//! `--done <dosya>`: indirme bitince ada bu kipte açar: sağ altta küçük
//! "İndirme bitti" penceresi (Aç / Klasörü aç / Kapat).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

mod clip;
mod done;
#[allow(dead_code)]
#[path = "../../carlui-tools/src/field.rs"]
mod field;
mod filter;
mod fmt;
mod info;
mod short;
#[cfg(test)]
mod tests;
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = args.iter().position(|a| a == "--done").and_then(|i| args.get(i + 1)).cloned();
    log::init(if done.is_some() { "downloads-done" } else { "downloads" });
    carlui_ui::tone::follow(&carlui_core::config::load().theme);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let r = match done {
        Some(path) => done::run(&path),
        None if raise() => Ok(()),
        None => ui::run(),
    };
    if let Err(e) = r {
        error!("downloads: {e}");
    }
}
