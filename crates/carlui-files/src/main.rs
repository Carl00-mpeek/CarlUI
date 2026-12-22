//! Bu modül "Gezgin'de iki klasör arasında dosya taşımak zahmetli" sorununu
//! çözüyor: tek pencerede yan yana iki panel. Bir paneldeki öğeleri diğerine
//! sürüklemek taşır, Ctrl basılıyken bırakmak kopyalar. Zip arşivlerinin
//! içine klasör gibi girilir; rar, 7z, tar, iso… açılıp salt okunur gezilir.
//! Üstteki arama kutusu bu klasörde ya da tüm disklerde ada göre arar.
//!
//! Komut satırı: `carlui-files [sol yol] [sağ yol]`; `carlui-files --pick <kutu>`
//! bir Aç/Kaydet kutusu için seçici kipte açılır (seçilen yol kutuya yazılır);
//! `carlui-files --compress <zip|7z|rar> <yol>` pencere açmadan sıkıştırır (Gezgin'in sağ tık menüsü).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

mod arc;
mod compress;
#[allow(dead_code)]
#[path = "../../carlui-tools/src/field.rs"]
mod field;
mod fsx;
mod search;
mod trash;
mod ui;

use carlui_core::log;
use windows::Win32::{
    System::{Com::*, Ole::OleInitialize},
    UI::HiDpi::*,
};

fn main() {
    log::init("files");
    carlui_ui::tone::follow(&carlui_core::config::load().theme);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // OLE: pencere dışına sürükle-bırak (SHDoDragDrop) için; STA COM da açar.
        if OleInitialize(None).is_err() {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }
    let mut args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(std::path::PathBuf::from).collect();
    if args.first().is_some_and(|a| a.as_os_str() == "--compress") {
        if let (Some(fmt), Some(path)) = (args.get(1).and_then(|a| a.to_str()), args.get(2)) {
            compress::run(fmt, path);
        }
        return;
    }
    // `--pick <kutu>`: başka bir uygulamanın Aç/Kaydet kutusu için seçici kip.
    let pick = match args.first().and_then(|a| a.to_str()) {
        Some("--pick") => {
            let h = args.get(1).and_then(|a| a.to_str()).and_then(|s| s.parse::<isize>().ok()).filter(|h| *h != 0);
            args.drain(..args.len().min(2));
            h
        }
        _ => None,
    };
    std::thread::spawn(arc::sweep);
    if let Err(e) = ui::run(args, pick) {
        error!("files: {e}");
    }
}
