#![no_main]
//! Carl Office: xlsx/docx/pptx içindeki XML parçaları. Zip içini bayt bayt
//! bozmak sıkıştırmayı bozar ve okuyucuya ulaşmaz; bu yüzden ilk bayt örnek
//! dosyayı ve parçayı seçer, kalan baytlar o parçanın yeni içeriği olur ve zip
//! yeniden kurulur.
use carlui_office::{fuzzing::{self, Kind}, guard};
use libfuzzer_sys::fuzz_target;
use std::sync::OnceLock;

static SAMPLES: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

fuzz_target!(|d: &[u8]| {
    let Some((&k, rest)) = d.split_first() else { return };
    let samples = SAMPLES.get_or_init(|| Kind::ALL.iter().map(|k| k.sample()).collect());
    let kind = Kind::ALL[(k % 3) as usize];
    let (_, file) = fuzzing::with_part(&samples[(k % 3) as usize], (k / 3) as usize, rest);
    guard::deep(|| kind.exercise(&file));
});
