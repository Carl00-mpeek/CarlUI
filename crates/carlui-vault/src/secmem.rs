//! Anahtarlar için kilitli bellek. Sorun: `zeroize` anahtarı düşerken siler,
//! ama anahtar yaşadığı sürece sıradan yığındadır. Windows o sayfayı sayfa
//! dosyasına (pagefile) yazabilir ya da bir çökme dökümüne (WER) koyabilir;
//! ikisi de diskte kalır ve ana anahtar kasayı açmaya yeter. Çözüm:
//! - Süreç başına bir kez küçük bir havuz ayrılır (`VirtualAlloc`, 4 sayfa,
//!   512 × 32 bayt) ve `VirtualLock` ile belleğe kilitlenir: sayfa dosyasına
//!   yazılmaz.
//! - Havuz `WerRegisterExcludedMemoryBlock` ile çökme dökümlerinin dışında
//!   tutulur.
//! - Her `Secret32` havuzdan bir yuva alır; düşerken yuva sıfırlanır ve geri
//!   verilir. Havuz hiç kilitlenmeyi açmaz (kilit sayfa başınadır, sayılmaz;
//!   bir yuvayı bırakırken kilidi açmak komşu yuvaları da açardı).
//! - Havuz doluysa ya da ayrılamadıysa yığına düşülür (yine düşerken silinir):
//!   kasa hiçbir zaman bu yüzden açılamaz hâle gelmez.

use std::{
    ptr::NonNull,
    sync::{Mutex, OnceLock},
};
use windows::Win32::System::{
    ErrorReporting::WerRegisterExcludedMemoryBlock,
    Memory::{VirtualAlloc, VirtualLock, MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE},
};
use zeroize::Zeroize;

pub const LEN: usize = 32;
const BYTES: usize = 4 * 4096;
const SLOTS: usize = BYTES / LEN;

struct Pool {
    base: usize,
    /// Bit 1 = yuva dolu.
    used: Mutex<[u64; SLOTS / 64]>,
    locked: bool,
}

static POOL: OnceLock<Option<Pool>> = OnceLock::new();

fn pool() -> Option<&'static Pool> {
    POOL.get_or_init(|| {
        // SAFETY: Yeni, süreç boyunca bırakılmayan bir bölge ayrılır; dönüş
        // boşsa kullanılmaz. Kilit ve WER kaydı yalnızca bu bölgeyi kapsar.
        unsafe {
            let p = VirtualAlloc(None, BYTES, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            if p.is_null() {
                carlui_core::warn!("kilitli bellek: ayrılamadı, anahtarlar yığında");
                return None;
            }
            let locked = VirtualLock(p, BYTES).is_ok();
            if !locked {
                carlui_core::warn!("kilitli bellek: VirtualLock başarısız, sayfa dosyasına yazılabilir");
            }
            let _ = WerRegisterExcludedMemoryBlock(p, BYTES as u32);
            Some(Pool { base: p as usize, used: Mutex::new([0; SLOTS / 64]), locked })
        }
    })
    .as_ref()
}

impl Pool {
    fn take(&self) -> Option<usize> {
        let mut used = self.used.lock().ok()?;
        let (w, word) = used.iter_mut().enumerate().find(|(_, w)| **w != u64::MAX)?;
        let bit = (!*word).trailing_zeros() as usize;
        *word |= 1 << bit;
        Some(w * 64 + bit)
    }

    fn give(&self, slot: usize) {
        if let Ok(mut used) = self.used.lock() {
            used[slot / 64] &= !(1 << (slot % 64));
        }
    }
}

/// 32 baytlık gizli değer: mümkünse kilitli havuzda, düşerken sıfırlanır.
pub struct Secret32 {
    ptr: NonNull<[u8; LEN]>,
    slot: Option<usize>,
}

// SAFETY: `Secret32` gösterdiği belleğin tek sahibidir (Box gibi); havuzun
// yuva tablosu Mutex arkasındadır.
unsafe impl Send for Secret32 {}
unsafe impl Sync for Secret32 {}

impl Secret32 {
    /// Sıfırlarla dolu yeni bir değer.
    pub fn zeroed() -> Self {
        if let Some(p) = pool() {
            if let Some(slot) = p.take() {
                let raw = (p.base + slot * LEN) as *mut [u8; LEN];
                // SAFETY: `slot < SLOTS`, yani adres havuzun içinde ve 32 bayta
                // hizalı; yuva bu değere ait. Önceki sahibi sıfırlamıştı, yine de
                // yazılır.
                unsafe { raw.write([0; LEN]) };
                return Self { ptr: NonNull::new(raw).expect("havuz adresi boş değil"), slot: Some(slot) };
            }
        }
        let b = Box::new([0u8; LEN]);
        Self { ptr: NonNull::from(Box::leak(b)), slot: None }
    }

    pub fn from_array(mut a: [u8; LEN]) -> Self {
        let mut s = Self::zeroed();
        s.bytes_mut().copy_from_slice(&a);
        a.zeroize();
        s
    }

    pub fn bytes(&self) -> &[u8; LEN] {
        // SAFETY: `ptr` yaşam boyu geçerli ve yalnızca bu değere ait.
        unsafe { self.ptr.as_ref() }
    }

    pub fn bytes_mut(&mut self) -> &mut [u8; LEN] {
        // SAFETY: Bkz. `as_ref`; `&mut self` tekil erişimi garanti eder.
        unsafe { self.ptr.as_mut() }
    }

    /// Kilitli havuzda mı (test ve günlük için).
    pub fn is_locked(&self) -> bool {
        self.slot.is_some() && pool().is_some_and(|p| p.locked)
    }
}

impl Clone for Secret32 {
    fn clone(&self) -> Self {
        let mut s = Self::zeroed();
        s.bytes_mut().copy_from_slice(self.bytes());
        s
    }
}

impl PartialEq for Secret32 {
    fn eq(&self, other: &Self) -> bool {
        // Sabit süreli karşılaştırma: farkların OR'u.
        self.bytes().iter().zip(other.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    }
}

impl Eq for Secret32 {}

impl Drop for Secret32 {
    fn drop(&mut self) {
        self.bytes_mut().zeroize();
        match self.slot {
            Some(slot) => {
                if let Some(p) = pool() {
                    p.give(slot);
                }
            }
            // SAFETY: Yuvasız değer `Box::leak` ile üretildi; bir kez geri alınır.
            None => unsafe { drop(Box::from_raw(self.ptr.as_ptr())) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_clone() {
        let a = Secret32::from_array([7; LEN]);
        let b = a.clone();
        assert_eq!(a.bytes(), &[7; LEN]);
        assert!(a == b);
        assert_ne!(a.bytes().as_ptr(), b.bytes().as_ptr());
    }

    #[test]
    fn uses_the_pool() {
        let s = Secret32::zeroed();
        let p = s.bytes().as_ptr() as usize;
        let pl = pool().expect("havuz ayrılabilmeli");
        assert!(pl.locked, "16 KiB'lık havuz varsayılan çalışma kümesinde kilitlenebilmeli");
        // Başka testler havuzu doldurmuş olabilir; havuzdaysa adres içeride olmalı.
        if s.slot.is_some() {
            assert!((pl.base..pl.base + BYTES).contains(&p));
            assert_eq!(p % LEN, 0);
        }
    }

    #[test]
    fn falls_back_to_heap_when_full() {
        let all: Vec<Secret32> = (0..SLOTS + 8).map(|i| Secret32::from_array([i as u8; LEN])).collect();
        for (i, s) in all.iter().enumerate() {
            assert_eq!(s.bytes()[0], i as u8);
        }
        assert!(all.iter().any(|s| s.slot.is_none()));
    }
}
