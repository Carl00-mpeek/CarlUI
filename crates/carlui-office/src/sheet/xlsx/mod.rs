//! Bu modül "Excel dosyasını açıp düzenledikten sonra, bizim anlamadığımız
//! her şeyi (grafik, koşullu biçim, birleştirilmiş hücre, makro, sayfa düzeni…)
//! bozmadan geri yazalım" sorununu çözüyor. Zip içindeki parçalar olduğu gibi
//! kalır; yalnızca değişen sayfanın `sheetData` bölümü yeniden yazılır, eklenen
//! stiller `styles.xml` sonuna eklenir, eskiyen `calcChain` silinir ve Excel'e
//! açılışta yeniden hesaplaması söylenir.

mod book;
mod cells;
mod load;
mod save;
mod styles_part;
#[cfg(test)]
mod tests;

use super::{cf, formula, numfmt, xlsx_styles::add_styles, Book, Cell, Kind, Look, Sheet, Val};
use crate::xml::{self, escape};
use crate::zip::{self, Zip};
use std::collections::{BTreeMap, HashMap};
use book::*;
use cells::*;
pub use load::*;
pub use save::*;
use styles_part::styles_part;

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn workbook_part(z: &Zip) -> String {
    // Kök ilişkilerden ana parçayı bul (çoğunlukla xl/workbook.xml).
    if let Some(r) = z.read_str("_rels/.rels") {
        if let Ok(n) = xml::parse(&r) {
            for c in &n.children {
                if c.attr("Type").is_some_and(|t| t.ends_with("/officeDocument")) {
                    if let Some(t) = c.attr("Target") {
                        return zip::resolve("", t);
                    }
                }
            }
        }
    }
    "xl/workbook.xml".into()
}

/// Bir parçanın ilişkileri: kimlik → (tür, hedef yol).
pub fn rels(z: &Zip, part: &str) -> HashMap<String, (String, String)> {
    let mut m = HashMap::new();
    if let Some(r) = z.read_str(&zip::rels_path(part)) {
        if let Ok(n) = xml::parse(&r) {
            for c in &n.children {
                if let (Some(id), Some(t)) = (c.attr("Id"), c.attr("Target")) {
                    let path = if c.attr("TargetMode") == Some("External") { t.to_string() } else { zip::resolve(part, t) };
                    m.insert(id.to_string(), (c.attr("Type").unwrap_or("").to_string(), path));
                }
            }
        }
    }
    m
}
