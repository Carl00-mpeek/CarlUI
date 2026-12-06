//! Bu modül "dağınık verinin biçimini değiştirelim: bir sütundaki metni
//! sütunlara böl, fazla boşlukları temizle, metin duran sayıları sayıya çevir,
//! yalnızca değeri / biçimi yapıştır ya da devrik yapıştır" sorununu çözüyor.
//! Hesabı yapan dosyalar kitaba, `menu` ekrandaki seçimlere bakar.

mod menu;
mod special;
mod split;
mod tidy;
#[cfg(test)]
mod tests;

use super::{formula, names::Area, parse_input, Book, Cell, Clip, Undo, Val};
pub use special::Paste;
pub use tidy::{clean, trim};

const MAX_R: u32 = 1_048_575;
const MAX_C: u32 = 16_383;
