//! Bu modül "tablodaki formülleri (=TOPLA(A1:A5)*2 gibi) hesaplayalım"
//! sorununu çözüyor: belirteçlere ayırma, ayrıştırma ve değerlendirme. Dosyada
//! işlev adları her zaman İngilizce tutulur; kullanıcı Türkçe Excel adlarını
//! (TOPLA, EĞER…) ve `;` ayırıcısını yazabilir, `normalize` bunları çevirir.
//! Paylaşılan formüller (xlsx `t="shared"`) `shift` ile her hücreye açılır.

mod future;
mod local;
mod parse;
mod refs;
mod rewrite;
mod token;
#[cfg(test)]
mod tests;

pub use super::eval::{eval, Ctx, UNSUPPORTED};
pub use future::*;
pub use local::*;
pub use parse::*;
pub use refs::*;
pub use rewrite::*;
pub use token::*;
