//! Bu modül "yazıcıda bekleyen iş var mı" sorusunu yanıtlıyor. Windows düşen işi
//! bize bildirmeden kuyruktan siler; beklemeyi bırakmanın yolu kuyruğa bakmak.

use windows::{
    core::HSTRING,
    Win32::{Foundation::HANDLE, Graphics::Printing::*},
};

/// Kuyruk boş mu. Okunamadıysa boş sayılmaz. (İşin adına bakılmaz: yazıcı uzun
/// adları kısaltabilir, süren iş düşmüş sanılırdı.)
pub fn empty(printer: &str) -> bool {
    unsafe {
        let mut h = HANDLE::default();
        if OpenPrinterW(&HSTRING::from(printer), &mut h, None).is_err() {
            return false;
        }
        // Belleksiz çağrı ancak yazacak iş yoksa başarılı olur.
        let (mut need, mut n) = (0u32, 0u32);
        let r = EnumJobsW(h, 0, 1, 1, None, &mut need, &mut n);
        let _ = ClosePrinter(h);
        r.is_ok() && need == 0
    }
}
