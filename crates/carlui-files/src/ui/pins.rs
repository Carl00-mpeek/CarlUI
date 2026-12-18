//! Kenar çubuğu: sabitlenen klasörler ve sürücüler.

use super::*;

impl Ui {
    pub fn pinned(&self, p: &Path) -> bool {
        self.pins.iter().any(|q| fsx::same(q, p))
    }

    /// Sabitle / kaldır: sol menü hemen değişir, dock'un Hızlı Erişim'i de
    /// (kısayol eklenir ya da silinir) arkada güncellenir.
    pub(super) fn pin(&mut self, p: PathBuf, on: bool) {
        self.pins.retain(|q| !fsx::same(q, &p));
        if on {
            self.pins.push(p.clone());
        }
        self.save();
        work(&self.mail, move |m| {
            use carlui_core::quick_access as qa;
            if on {
                if !qa::contains(&p) {
                    qa::add(&p.display().to_string());
                }
            } else {
                qa::remove(&p);
            }
            m.send(Msg::Pins(qa::folders()));
        });
    }

    /// Dock'ta eklenen / çıkarılan klasörler sol menüye de yansısın.
    pub(super) fn scan_pins(&mut self) {
        // İlk kez: eski (yalnızca Dosyalar'da duran) sabitlemeler Hızlı Erişim'e taşınır.
        let old = if self.pins_linked { Vec::new() } else { self.pins.clone() };
        if !self.pins_linked {
            self.pins_linked = true;
            self.save();
        }
        work(&self.mail, move |m| {
            use carlui_core::quick_access as qa;
            for p in old.iter().filter(|p| p.is_dir()) {
                if !qa::contains(p) {
                    qa::add(&p.display().to_string());
                }
            }
            m.send(Msg::Pins(qa::folders()));
        });
    }

    pub(super) fn scan_drives(&self) {
        work(&self.mail, |m| m.send(Msg::Drives(fsx::drives())));
    }
}
