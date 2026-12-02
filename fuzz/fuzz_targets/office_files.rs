#![no_main]
//! Carl Office: dosyanın kendisi (zip merkez dizini, xls'in CFB başlığı, PDF
//! xref'i). Her okuyucu aynı baytları dener; uygulamadaki gibi geniş yığında.
use carlui_office::{fuzzing, guard};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|d: &[u8]| {
    guard::deep(|| fuzzing::whole_file(d));
});
