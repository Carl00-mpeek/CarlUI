//! Bu modül "gizli bir değeri diske nasıl açık yazmadan saklarız?" sorununu
//! çözüyor: Windows DPAPI veriyi bu Windows kullanıcısına kilitler; başka bir
//! kullanıcı ya da başka bir bilgisayar çözemez. Kasa (Hello sarmalı) ve
//! Spotify yenileme anahtarı aynı yolu kullanır.

use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB},
    },
};

fn blob_out(b: &CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let v = std::slice::from_raw_parts(b.pbData, b.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(b.pbData as _));
        v
    }
}

/// Veriyi bu Windows kullanıcısına kilitler.
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }.ok()?;
    Some(blob_out(&out))
}

/// `protect` ile kilitlenmiş veriyi açar; bozuksa ya da başka kullanıcınınsa None.
pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }.ok()?;
    Some(blob_out(&out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gidip_gelir() {
        let p = protect(b"gizli").unwrap();
        assert_ne!(&p[..], b"gizli");
        assert_eq!(&unprotect(&p).unwrap()[..], b"gizli");
        assert!(unprotect(b"bozuk veri").is_none());
    }
}
