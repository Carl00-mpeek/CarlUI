//! Bu modül "veri doğrulama: bir hücreye yalnızca listedeki değerler, belli
//! aralıktaki sayılar / tarihler ya da bir formülün izin verdikleri yazılsın"
//! sorununu çözüyor. xlsx'teki kuralları (yeni biçimdekiler dahil) okur, yazar;
//! tanımadığı öznitelikleri korur. Menü ve açılır liste `data.rs`te.

mod change;
mod check;
mod store;
#[cfg(test)]
mod tests;

use super::{
    cf::{self, Area},
    formula::{self, Expr},
    Book, Calc, Val,
};
use crate::xml::{self, escape};
use std::collections::{HashMap, HashSet};
pub use change::*;
pub use check::*;
pub use store::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    pub areas: Vec<Area>,
    /// `sqref` dışındaki öznitelikler, dosyadaki adlarıyla.
    pub attrs: Vec<(String, String)>,
    /// Formüller ilk aralığın sol üst hücresine göredir.
    pub f1: String,
    pub f2: String,
}

/// Açılır listedeki bir seçenek.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub text: String,
    pub v: Val,
    /// Seçenek bir hücreden geliyorsa onun stili.
    pub s: Option<u32>,
}

impl Rule {
    pub fn covers(&self, r: u32, c: u32) -> bool {
        self.areas.iter().any(|(a, b)| (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c))
    }

    pub fn attr(&self, name: &str) -> &str {
        self.attrs.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
    }

    fn flag(&self, name: &str) -> bool {
        matches!(self.attr(name), "1" | "true")
    }

    pub fn kind(&self) -> &str {
        self.attr("type")
    }

    pub fn op(&self) -> &str {
        match self.attr("operator") {
            "" => "between",
            o => o,
        }
    }

    /// Açılır ok gösterilsin mi (dosyadaki `showDropDown` tersini söyler).
    pub fn arrow(&self) -> bool {
        self.kind() == "list" && !self.flag("showDropDown")
    }

    /// Hücre seçilince gösterilecek (başlık, ileti).
    pub fn prompt(&self) -> Option<(&str, &str)> {
        let (t, m) = (self.attr("promptTitle"), self.attr("prompt"));
        (self.flag("showInputMessage") && !(t.is_empty() && m.is_empty())).then_some((t, m))
    }

    fn base(&self) -> (u32, u32) {
        self.areas.first().map_or((0, 0), |a| a.0)
    }

    /// Kuralın formülü (r, c) hücresi için.
    pub fn at(&self, f: &str, r: u32, c: u32) -> String {
        if f.is_empty() || literal(f).is_some() {
            return f.to_string();
        }
        let b = self.base();
        formula::shift(f, r as i64 - b.0 as i64, c as i64 - b.1 as i64)
    }
}
