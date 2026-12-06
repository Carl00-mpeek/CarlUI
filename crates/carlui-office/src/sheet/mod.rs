//! Bu modül "Excel/CSV tablosunu bellekte tutalım, hücre düzenleyelim,
//! formülleri yeniden hesaplayalım, geri alalım" sorununu çözüyor. Dosya
//! biçimleri ayrı modüllerde: `xlsx` (yerinde yamalayarak kaydeder), `xls`
//! (yalnızca okuma; xlsx olarak kaydedilir), `csv`.

// Kitap
mod book;
mod calc;
mod input;
mod lines;
pub mod names;
mod ops;
mod tsv;
mod undo;

// Formüller ve sayı biçimi
mod eval;
pub mod formula;
pub mod numfmt;

// Sayfaya eklenenler
pub mod cf;
pub mod chart;
pub mod page;
mod reshape;
pub mod valid;

// Dosya biçimleri
pub mod csv;
pub mod xls;
pub mod xlsx;
mod xlsx_styles;

// Ekran
mod ask;
mod data;
pub mod grid;
mod menus;
mod tools;
pub mod view;

#[cfg(test)]
mod tests;

use calc::Calc;
pub use input::*;
pub use ops::Clip;
use std::collections::{BTreeMap, HashMap, HashSet};
pub use undo::*;

/// İçinde sayı geçen iletinin dile göre seçilmesi.
fn say(tr: String, en: String) -> String {
    if carlui_core::lang::is_tr() {
        tr
    } else {
        en
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Val {
    #[default]
    Empty,
    Num(f64),
    Str(String),
    Bool(bool),
    Err(String),
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub v: Val,
    /// Formül (başında `=` olmadan, dosyadaki İngilizce biçimde).
    pub f: Option<String>,
    /// Stil dizini (xlsx `s`).
    pub s: u32,
    /// Dosyadaki ham hali (değişmediyse olduğu gibi yazılır).
    pub raw: Option<String>,
    /// Paylaşılan formül grubu (xlsx `si`).
    pub si: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub name: String,
    pub cells: BTreeMap<(u32, u32), Cell>,
    /// Sütun genişliği (Excel karakter birimi).
    pub col_w: HashMap<u32, f32>,
    pub row_h: HashMap<u32, f32>,
    /// Sütun genişliği elle değişti (kaydederken `<cols>` yeniden yazılır).
    pub cols_dirty: bool,
    /// xlsx: satırların özgün açılış etiketi (spans olmadan).
    pub rows: BTreeMap<u32, String>,
    /// xlsx: zip içindeki yol.
    pub part: String,
    /// Değişen hücreler (kaydederken yeniden yazılır).
    pub dirty: HashSet<(u32, u32)>,
    /// Koşullu biçimlendirme kuralları (öncelik sırasıyla).
    pub cf: Vec<cf::Rule>,
    /// Kurallar değişti: kaydederken `<conditionalFormatting>` yeniden yazılır.
    pub cf_dirty: bool,
    /// Veri doğrulama kuralları.
    pub valid: Vec<valid::Rule>,
    /// Doğrulama kuralları değişti: kaydederken `<dataValidations>` yeniden yazılır.
    pub valid_dirty: bool,
    /// Grafikler (hücrelere bağlı).
    pub charts: Vec<chart::Chart>,
    /// Grafikler değişti: kaydederken çizim yeniden yazılır.
    pub charts_dirty: bool,
    /// Yazdırma ayarları.
    pub page: page::Setup,
    /// Yazdırma ayarları değişti: kaydederken yazılır.
    pub page_dirty: bool,
}

impl Sheet {
    pub fn new(name: &str) -> Self {
        Sheet { name: name.to_string(), ..Default::default() }
    }

    pub fn extent(&self) -> (u32, u32) {
        let mut r = 0;
        let mut c = 0;
        for (k, cell) in &self.cells {
            if cell.v != Val::Empty || cell.f.is_some() {
                r = r.max(k.0 + 1);
                c = c.max(k.1 + 1);
            }
        }
        (r, c)
    }

    pub fn get(&self, r: u32, c: u32) -> Option<&Cell> {
        self.cells.get(&(r, c))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Xlsx,
    /// Eski Excel: kaydederken xlsx'e dönüşür.
    Xls,
    Csv,
}

#[derive(Clone, Default)]
pub struct Book {
    pub sheets: Vec<Sheet>,
    /// Stil dizini → sayı biçim kodu.
    pub numfmt: Vec<String>,
    pub date1904: bool,
    pub kind: Option<Kind>,
    pub zip: Option<crate::zip::Zip>,
    pub csv: csv::Meta,
    /// Stil dizini → (kalın, yatay hizalama 0/1/2/3, dolgu rengi, yazı rengi).
    pub looks: Vec<Look>,
    /// styles.xml içinde zaten olan xf sayısı; fazlası kaydederken eklenir.
    pub xf_base: usize,
    /// Kaydederken eklenecek stil → türediği (dosyadaki) stil.
    pub style_src: HashMap<u32, u32>,
    /// Adlandırılmış aralıklar, yazdırma alanları ve başlıkları.
    pub names: Vec<names::Name>,
    /// Adlar değişti: kaydederken `<definedNames>` yeniden yazılır.
    pub names_dirty: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    /// 0: genel, 1: sol, 2: orta, 3: sağ.
    pub align: u8,
    pub fill: Option<u32>,
    pub color: Option<u32>,
    pub wrap: bool,
}
