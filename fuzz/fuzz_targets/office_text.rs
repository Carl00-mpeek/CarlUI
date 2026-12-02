#![no_main]
//! Carl Office: metin ayrıştırıcıları (formül, XML, CSV, hücre girdisi,
//! tarih, sayı biçimi kodu).
use carlui_office::{fuzzing, guard};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|d: &[u8]| {
    guard::deep(|| fuzzing::text(d));
});
