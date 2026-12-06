//! Bu modül "seçili veriden sütun, çubuk, çizgi ve pasta grafiği çizelim;
//! xlsx'teki bu tür grafikleri gösterip taşıyabilelim, kaydedince Excel de
//! görsün" sorununu çözüyor. Grafik hücrelere bağlı yüzen bir kutudur; değerleri
//! her karede kitaptan okunur. Anlamadığımız grafiklere dosyada dokunulmaz;
//! anladığımız ama değişmeyen grafiğin XML'i de (biçimiyle) olduğu gibi kalır.

mod data;
mod draw;
mod load;
mod menu;
mod mouse;
mod parts;
mod place;
mod save;
mod write;
#[cfg(test)]
mod tests;

use super::{
    ask::AskFor,
    cf, formula,
    view::{cursor, Drag, SheetView},
    xlsx, Book, Sheet, Val,
};
use crate::{
    app::{self, Act},
    xml::{self, escape},
    zip::{self, Zip},
};
use carlui_core::t;
use carlui_ui::{
    glassmenu::{self, Icon, Row},
    paint::{Align, Painter, R},
};
use std::collections::{HashMap, HashSet};
pub use data::*;
pub use draw::*;
pub use load::*;
use parts::*;
pub(super) use parts::{add_rel, ct_add};
pub use place::*;
pub use save::*;
use write::*;

/// Bir piksel (96 dpi) kaç EMU.
pub const EMU: f64 = 9525.0;

pub const PALETTE: [u32; 6] = [0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Column,
    Bar,
    Line,
    Pie,
}

/// Hücre bağlantısı: sütun / satır ve hücre içindeki kayma (EMU).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Anchor {
    pub c: u32,
    pub dx: i64,
    pub r: u32,
    pub dy: i64,
}

/// Grafik verisinin aralığı (`'Satış'!$B$2:$B$13`); sayfasızsa grafiğin sayfası.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    pub sheet: Option<String>,
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    /// Seri adının hücresi.
    pub name: Option<Rng>,
    /// Hücresi yoksa düz ad.
    pub label: String,
    pub cat: Option<Rng>,
    pub val: Rng,
    /// Dosyada açıkça verilmiş renk.
    pub color: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    pub kind: Kind,
    /// `None`: otomatik (tek seride seri adı), `Some("")`: başlık yok.
    pub title: Option<String>,
    pub series: Vec<Series>,
    pub from: Anchor,
    pub to: Anchor,
    /// Dosyadaki grafik parçası (yeni grafikte yok).
    pub part: Option<String>,
}

impl Rng {
    pub fn parse(s: &str) -> Option<Rng> {
        let s = s.trim();
        let (sheet, area) = match s.rsplit_once('!') {
            Some((a, b)) => {
                let a = a.trim();
                let a = a.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')).map(|x| x.replace("''", "'")).unwrap_or_else(|| a.to_string());
                (Some(a), b)
            }
            None => (None, s),
        };
        let (a, b) = area.split_once(':').unwrap_or((area, area));
        let (c0, r0, ..) = formula::parse_ref(a.trim())?;
        let (c1, r1, ..) = formula::parse_ref(b.trim())?;
        Some(Rng { sheet, r0: r0.min(r1), c0: c0.min(c1), r1: r0.max(r1), c1: c0.max(c1) })
    }

    fn new(sheet: &str, r0: u32, c0: u32, r1: u32, c1: u32) -> Rng {
        Rng { sheet: Some(sheet.to_string()), r0, c0, r1, c1 }
    }

    /// Dosyaya yazılan biçim: `'Ad'!$B$2:$B$13`.
    pub fn to_ref(&self, here: &str) -> String {
        let name = self.sheet.as_deref().unwrap_or(here).replace('\'', "''");
        let a = |r: u32, c: u32| format!("${}${}", formula::col_name(c), r + 1);
        if self.r0 == self.r1 && self.c0 == self.c1 {
            format!("'{name}'!{}", a(self.r0, self.c0))
        } else {
            format!("'{name}'!{}:{}", a(self.r0, self.c0), a(self.r1, self.c1))
        }
    }

    fn cells(&self) -> Vec<(u32, u32)> {
        let mut v = Vec::new();
        for r in self.r0..=self.r1.min(self.r0 + 4000) {
            for c in self.c0..=self.c1.min(self.c0 + 4000) {
                v.push((r, c));
            }
        }
        v
    }

    fn sheet_of(&self, book: &Book, here: usize) -> Option<usize> {
        match &self.sheet {
            None => Some(here),
            Some(n) => book.sheet_index(n),
        }
    }
}
