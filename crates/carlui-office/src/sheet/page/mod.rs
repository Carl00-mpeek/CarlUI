//! Bu modül "tablo kâğıda nasıl dökülecek" sorununu çözüyor. Sayfa ayarları
//! burada; işin parçaları ayrı dosyalarda:
//! - `store`: ayarların sayfa XML'inden okunması ve yazılması
//! - `cut`: dolu alanın (ya da yazdırma alanının) kâğıtlara bölünmesi
//! - `draw`: bir kâğıdın çizilmesi, üst ve alt bilgi
//! - `menu`: "Sayfa düzeni" menüsü

mod cut;
mod draw;
mod menu;
mod store;
#[cfg(test)]
mod tests;

pub use cut::Cut;
pub use store::{load, save};

#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub landscape: bool,
    /// Excel kâğıt kodu (9: A4).
    pub paper: u32,
    /// Yüzde.
    pub scale: u32,
    /// En çok şu kadar sayfa genişliğe / yüksekliğe sığdır (0: sınırsız).
    pub fit: Option<(u32, u32)>,
    /// Sol, sağ, üst, alt, üst bilgi, alt bilgi (inç).
    pub margins: [f32; 6],
    /// Kılavuz çizgileri basılsın.
    pub lines: bool,
    /// Excel kodlarıyla (`&P` sayfa numarası gibi).
    pub header: String,
    pub footer: String,
}

const NORMAL: [f32; 6] = [0.7, 0.7, 0.75, 0.75, 0.3, 0.3];
const NARROW: [f32; 6] = [0.25, 0.25, 0.75, 0.75, 0.3, 0.3];
const WIDE: [f32; 6] = [1.0, 1.0, 1.0, 1.0, 0.5, 0.5];

impl Default for Setup {
    fn default() -> Self {
        Setup { landscape: false, paper: 9, scale: 100, fit: None, margins: NORMAL, lines: false, header: String::new(), footer: String::new() }
    }
}

impl Setup {
    /// 96 dpi'de kâğıt boyutu (yön uygulanmış).
    pub fn size(&self) -> (f32, f32) {
        let (w, h) = match self.paper {
            1 | 2 => (816.0, 1056.0),
            5 => (816.0, 1344.0),
            8 => (1122.5, 1587.4),
            11 => (559.4, 793.7),
            13 => (665.2, 944.9),
            _ => crate::print::A4,
        };
        if self.landscape {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// 96 dpi'de kenar boşlukları.
    fn margins_px(&self) -> [f32; 6] {
        self.margins.map(|v| v * 96.0)
    }
}
