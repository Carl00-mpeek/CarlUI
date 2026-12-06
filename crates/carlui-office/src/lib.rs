//! Carl Office'in kütüphane kısmı: dosya okuyucuları (xlsx, xls, csv, docx,
//! pptx, PDF), görünümler ve uygulama durumu. Pencere ve ileti döngüsü
//! `main.rs`'te. Kütüphane olmasının nedeni: haftalık libFuzzer taraması
//! (`fuzz/`) okuyuculara doğrudan ulaşabilsin.

pub mod app;
pub mod clip;
pub mod dialog;
pub mod doc;
pub mod field;
#[doc(hidden)]
pub mod fuzzing;
pub mod guard;
pub mod img;
pub mod paper;
pub mod pdf;
pub mod print;
pub mod recent;
pub mod rich;
pub mod richedit;
pub mod sheet;
pub mod slides;
pub mod tl;
pub mod ui;
pub mod xml;
pub mod zip;

#[cfg(test)]
mod fuzz_smoke;

use app::View;
use carlui_core::t;
use std::path::Path;

/// Dosyayı uzantısına göre açar.
pub fn load(path: &Path) -> std::result::Result<Box<dyn View>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // Uzantı yanlışsa içeriğe bak (zip / PDF imzası).
    let kind = match ext.as_str() {
        "xlsx" | "xlsm" | "xls" | "csv" | "tsv" | "txt" | "docx" | "pptx" | "pdf" => ext.clone(),
        _ if bytes.starts_with(b"%PDF") => "pdf".into(),
        _ => ext.clone(),
    };
    Ok(match kind.as_str() {
        // Ayrıştırma geniş yığında: kötü niyetli iç içe yapı süreci düşürmesin.
        "xlsx" | "xlsm" => Box::new(sheet::view::SheetView::new(guard::deep(|| sheet::xlsx::load(&bytes))?)),
        "xls" => Box::new(sheet::view::SheetView::new(guard::deep(|| sheet::xls::load(&bytes))?)),
        "csv" | "tsv" | "txt" => Box::new(sheet::view::SheetView::new(guard::deep(|| sheet::csv::load(&bytes)))),
        "docx" => Box::new(doc::view::DocView::new(guard::deep(|| doc::docx::load(&bytes))?)),
        "pptx" => Box::new(slides::view::SlideView::new(guard::deep(|| slides::pptx::load(&bytes))?)),
        "pdf" => Box::new(pdf::view::PdfView::new(bytes)?),
        _ => return Err(t!("Bu dosya türü desteklenmiyor.", "This file type isn't supported.").to_string()),
    })
}

/// Testler dil ayarını paylaşır; aynı anda koşanlar birbirini bozmasın.
#[cfg(test)]
pub fn test_lang(l: &str) -> std::sync::MutexGuard<'static, ()> {
    static M: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let g = M.lock().unwrap_or_else(|e| e.into_inner());
    carlui_core::lang::apply(l);
    g
}
