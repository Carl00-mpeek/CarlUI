//! Ctrl+A: tek satırlık basit yazı alanlarında metnin tamamını seçme.
//!
//! Bu alanlarda imleç hep sondadır, yani seçim ya hiç yoktur ya da yazının
//! tamamıdır. Durum tek bir bayraktır: Ctrl+A açar; Geri ve Delete hepsini
//! siler, yazılan ya da yapıştırılan metin seçilinin yerine geçer, başka her
//! tuş seçimi bırakır.

/// Bir karakterin seçime etkisi.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Seçimle ilgisi yok; alan karakteri her zamanki gibi işler.
    Keep,
    /// Yazı seçildi; yapılacak başka iş yok.
    Selected,
    /// Ctrl+C: seçili yazı kopyalanır, seçim kalır (gizli alanlar yok sayar).
    Copy,
    /// Seçili yazı silinir; yapılacak başka iş yok.
    Erase,
    /// Seçili yazı silinir, sonra karakter her zamanki gibi işlenir.
    Replace,
}

/// Yazının tamamı seçili mi?
#[derive(Clone, Copy, Default, Debug)]
pub struct All(bool);

impl All {
    pub fn on(&self) -> bool {
        self.0
    }

    pub fn clear(&mut self) {
        self.0 = false;
    }

    /// WM_CHAR karakteri; `empty`: alan şu an boş.
    pub fn step(&mut self, c: u32, empty: bool) -> Step {
        self.advance(c, empty, clipboard_has_text)
    }

    fn advance(&mut self, c: u32, empty: bool, has_text: impl Fn() -> bool) -> Step {
        if c == 0x01 {
            self.0 = !empty;
            return Step::Selected;
        }
        if !self.0 {
            return Step::Keep;
        }
        // Panoda metin yokken Ctrl+V yazıyı silmesin.
        if c == 0x03 || (c == 0x16 && !has_text()) {
            return if c == 0x03 { Step::Copy } else { Step::Selected };
        }
        self.0 = false;
        match c {
            0x08 | 0x7F => Step::Erase,
            0x16 => Step::Replace,
            c if c >= 0x20 => Step::Replace,
            _ => Step::Keep,
        }
    }

    /// Düz metin alanı için `step`: gerekeni yapar, karakterin işi bittiyse
    /// true döner. `secret`: Ctrl+C kopyalamaz (ekranda maskelenen alanlar).
    pub fn apply(&mut self, text: &mut String, c: u32, secret: bool) -> bool {
        match self.step(c, text.is_empty()) {
            Step::Keep => false,
            Step::Selected => true,
            Step::Copy => {
                if !secret {
                    crate::textarea::set_clipboard(text);
                }
                true
            }
            Step::Erase => {
                text.clear();
                true
            }
            Step::Replace => {
                text.clear();
                false
            }
        }
    }
}

fn clipboard_has_text() -> bool {
    // 13: CF_UNICODETEXT
    unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(13).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str, keys: &[u32]) -> (String, All) {
        let (mut t, mut all) = (text.to_string(), All::default());
        for c in keys {
            if !all.apply(&mut t, *c, true) && *c >= 0x20 {
                t.push(char::from_u32(*c).unwrap());
            }
        }
        (t, all)
    }

    #[test]
    fn typing_replaces_and_backspace_clears() {
        assert_eq!(typed("eski", &[1, 'y' as u32, 'e' as u32]).0, "ye");
        assert_eq!(typed("eski", &[1, 8]).0, "");
        assert_eq!(typed("eski", &[1, 0x7F]).0, "");
        assert_eq!(typed("eski", &['x' as u32]).0, "eskix");
    }

    #[test]
    fn other_keys_drop_the_selection_and_keep_the_text() {
        for c in [0x0D, 0x1B, 0x09] {
            let (t, all) = typed("eski", &[1, c]);
            assert_eq!(t, "eski");
            assert!(!all.on());
        }
        // Kopyalamak seçimi bırakmaz; boş alanda seçim olmaz.
        assert!(typed("eski", &[1, 3]).1.on());
        assert!(!typed("", &[1]).1.on());
    }

    #[test]
    fn paste_without_text_keeps_the_field() {
        let mut all = All(true);
        assert_eq!(all.advance(0x16, false, || false), Step::Selected);
        assert!(all.on());
        assert_eq!(all.advance(0x16, false, || true), Step::Replace);
        assert!(!all.on());
    }
}
