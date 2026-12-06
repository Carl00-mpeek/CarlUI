//! Bu modül "koşullu biçimlendirme: değeri bir koşulu sağlayan hücreleri
//! renklendir (büyüktür, arasında, metin içerir, yinelenen, ilk N, ortalamanın
//! üstü), renk ölçeği ve veri çubuğu çiz; xlsx'teki kuralları oku, yaz ve
//! tanımadığı kuralları olduğu gibi koru" sorununu çözüyor.

mod area;
mod effect;
mod store;
#[cfg(test)]
mod tests;

use super::{formula, Book, Val};
use crate::xml::{self, escape};
use std::collections::HashMap;
pub use area::*;
pub use effect::*;
pub use store::*;

/// (sol üst (satır, sütun), sağ alt (satır, sütun)).
pub type Area = ((u32, u32), (u32, u32));

/// Kuralın hücreye uyguladığı biçim (xlsx `dxf`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fx {
    pub fill: Option<u32>,
    pub color: Option<u32>,
    pub bold: bool,
}

/// Excel'in varsayılanı: açık kırmızı dolgu, koyu kırmızı yazı.
pub const RED: Fx = Fx { fill: Some(0xFFC7CE), color: Some(0x9C0006), bold: false };

pub const YELLOW: Fx = Fx { fill: Some(0xFFEB9C), color: Some(0x9C5700), bold: false };
pub const GREEN: Fx = Fx { fill: Some(0xC6EFCE), color: Some(0x006100), bold: false };

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Gt(f64),
    Lt(f64),
    Between(f64, f64),
    Eq(f64),
    Text(String),
    /// true: benzersiz değerler.
    Dup(bool),
    Top { n: u32, bottom: bool, percent: bool },
    Avg { below: bool },
    /// En küçükten en büyüğe 2 ya da 3 renk.
    Scale(Vec<u32>),
    Bar(u32),
    /// Tanınmayan kural: `<cfRule>` XML'i olduğu gibi.
    Raw(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub areas: Vec<Area>,
    pub kind: Kind,
    pub fx: Fx,
}

impl Rule {
    pub fn covers(&self, r: u32, c: u32) -> bool {
        self.areas.iter().any(|(a, b)| (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c))
    }

    fn uses_fx(&self) -> bool {
        !matches!(self.kind, Kind::Scale(_) | Kind::Bar(_) | Kind::Raw(_))
    }
}
