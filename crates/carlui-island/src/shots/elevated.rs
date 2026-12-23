//! Yönetici penceresi öndeyken klavye. Windows, düşük yetkili kancaya o pencerenin
//! tuşlarını vermez ama kısayol olarak kaydedilen tuşları yine gönderir. Düzenleyici
//! açıkken kullandığı tuşlar ödünç alınır, kapanınca bırakılır; odak alınmaz.

use super::*;

/// Kısayol kimlikleri buradan başlar: `FIRST + değiştirici * 256 + tuş`.
const FIRST: i32 = 0x3000;
const MODS: [HOT_KEY_MODIFIERS; 5] = [
    HOT_KEY_MODIFIERS(0),
    MOD_SHIFT,
    MOD_CONTROL,
    HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0),
    // AltGr
    HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0),
];

pub(super) struct Borrowed(HWND, Vec<i32>);

fn wanted(vk: u8) -> bool {
    matches!(vk, 0x08 | 0x09 | 0x0D | 0x1B | 0x20..=0x28 | 0x2E | 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2)
}

impl Borrowed {
    fn take(island: HWND, keys: impl Iterator<Item = (usize, u8)>) -> Self {
        // Başka programın aldığı kısayol alınamaz; geri kalanlar yeter.
        let ids = keys.filter_map(|(m, vk)| {
            let id = FIRST + m as i32 * 256 + vk as i32;
            unsafe { RegisterHotKey(island, id, MODS[m], vk as u32) }.is_ok().then_some(id)
        });
        Self(island, ids.collect())
    }

    pub fn all(island: HWND) -> Self {
        Self::take(island, (0..MODS.len()).flat_map(|m| (0..=255u8).filter(|&vk| wanted(vk)).map(move |vk| (m, vk))))
    }

    pub fn esc(island: HWND) -> Self {
        Self::take(island, std::iter::once((0, VK_ESCAPE.0 as u8)))
    }
}

impl Drop for Borrowed {
    fn drop(&mut self) {
        for &id in &self.1 {
            unsafe {
                let _ = UnregisterHotKey(self.0, id);
            }
        }
    }
}

pub(super) fn ours(id: i32) -> bool {
    (FIRST..FIRST + MODS.len() as i32 * 256).contains(&id)
}

/// Ödünç alınmış kısayol geldi: (tuş, Ctrl, yazdığı karakterler).
pub(super) fn read(lp: LPARAM) -> (u16, bool, Vec<char>) {
    let vk = (lp.0 >> 16) as u16;
    let mods = lp.0 as u32 & 0xFFFF;
    let (ctrl, shift, alt) = (mods & MOD_CONTROL.0 != 0, mods & MOD_SHIFT.0 != 0, mods & MOD_ALT.0 != 0);
    let mut state = [0u8; 256];
    for (on, key) in [(shift, VK_SHIFT), (ctrl, VK_CONTROL), (alt, VK_MENU)] {
        if on {
            state[key.0 as usize] = 0x80;
        }
    }
    let chars = if ctrl && !alt { Vec::new() } else { unsafe { hooks::typed(vk as u32, 0, &mut state) } };
    (vk, ctrl, chars)
}