//! Bu modül CarlUI'nin fotoğraf görüntüleyicisinin (`carlui-photos.exe`)
//! giriş noktası. Sorun: Windows Fotoğraflar ağır açılıyor ve bazı biçimleri
//! (DDS, JXL) hiç açamıyor. Çözüm: hafif, Fotoğraflar'a benzeyen bir
//! görüntüleyici; WIC'in açamadığı biçimler için kendi çözücüleri var.
//!
//! `carlui-photos [dosya|klasör]` — dosya verilirse onu, klasör verilirse
//! içindeki ilk resmi açar; o klasördeki diğer resimler arasında gezilebilir.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

mod decode;
mod editor;

mod video;
mod viewer;

use carlui_core::log;
use carlui_ui::view;
use std::path::PathBuf;
use windows::Win32::{System::Com::*, UI::HiDpi::*};

fn main() {
    log::init("photos");
    carlui_ui::tone::follow(&carlui_core::config::load().theme);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let arg = std::env::args().skip(1).find(|a| !a.starts_with("--")).map(PathBuf::from);
    let (items, idx) = match &arg {
        Some(p) if p.exists() => viewer::folder(p),
        _ => (Vec::new(), 0),
    };
    let mut v = viewer::Viewer::new(items, idx);
    // `--edit`: resim yüklenince doğrudan düzenleyicide açılır.
    if std::env::args().any(|a| a == "--edit") {
        v.want_edit = true;
    }
    let title = v.title();
    if let Err(e) = view::run(v, view::Opts { title, w: 1180.0, h: 760.0, resizable: true, class: "CarlUI.Photos", ..Default::default() }) {
        carlui_core::error!("photos: {e}");
    }
}
