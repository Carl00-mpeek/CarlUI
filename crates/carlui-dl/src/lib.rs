//! CarlUI indirme motoru: parçalı (çok bağlantılı) indirme, kaldığı yerden
//! sürdürme, tür klasörleri, indirme geçmişi. Ada (tarayıcıdan yakalanan
//! indirmeler) ve İndirmeler uygulaması bunu kullanır.

#[macro_use]
extern crate carlui_core;

pub mod category;
pub mod cmd;
pub mod fetch;
pub mod http;
pub mod names;
pub mod page;
pub mod probe;
pub mod segments;
pub mod side;
pub mod store;

pub use category::Category;
pub use fetch::{fetch, Ctl, End};
pub use probe::{probe, Info};

/// Ayarlarda seçilebilen bağlantı sayıları.
pub const CONNECTIONS: [u32; 4] = [8, 16, 32, 64];
