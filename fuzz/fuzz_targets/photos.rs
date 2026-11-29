#![no_main]
//! Fotoğraflar'ın yedek çözücüleri (DDS, JPEG XL): güvenilmez resim dosyaları.
//! İlk bayt uzantıyı seçer; çözülen her resim boyut sınırının içinde kalmalı.
use carlui_photos::fallback::{decode_bytes, MAX_PIXELS};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|d: &[u8]| {
    let Some((&k, rest)) = d.split_first() else { return };
    let ext = if k & 1 == 0 { "dds" } else { "jxl" };
    if let Ok(img) = decode_bytes(ext, rest) {
        assert!(img.w as u64 * img.h as u64 <= MAX_PIXELS);
        assert_eq!(img.px.len(), img.w as usize * img.h as usize * 4);
    }
});
