//! Panoya metin yazma.

use windows::Win32::Foundation::HWND;

pub fn copy(hwnd: HWND, s: &str) {
    let _ = carlui_clip::write::set(hwnd, carlui_clip::write::Data::Text(s));
}
