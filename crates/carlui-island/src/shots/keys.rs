//! Düzenleyici odak almadan açıkken tuşların nereye gideceği.
//!
//! Düzenleyicinin aldığı tuşun bırakılışı da düzenleyicinindir (Esc ile kapanınca
//! oyun menüsü açılmasın); açılmadan önce basılı olan tuşun bırakılışı ise
//! uygulamaya gider (oyun W'yi basılı sanmasın).

/// Alınan tuş bu süre sessiz kaldıysa bırakılışı kaçırılmıştır (en uzun tekrar
/// gecikmesi 1 sn).
const STALE_MS: u64 = 1200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Way {
    /// Uygulamaya gitsin.
    Pass,
    /// Kimseye gitmesin.
    Eat,
    /// Düzenleyiciye gitsin.
    Take,
    /// Uygulamaya gitsin, düzenleyici kapansın (Win, Alt+Tab).
    Leave,
}

#[derive(Default)]
pub(super) struct Keys {
    taken: [u64; 4],
    last: u64,
    /// Düzenleyiciyi açan tuş: basılı tutulunca düzenleyiciye yazılmaz.
    opener: Option<u8>,
}

pub(super) struct Press {
    pub vk: u8,
    pub down: bool,
    /// Düzenleyici odaksız açık.
    pub open: bool,
    /// Windows tuşu zaten basılı biliyor (tekrar).
    pub held: bool,
    pub alt: bool,
    pub now: u64,
}

impl Keys {
    fn has(&self, vk: u8) -> bool {
        self.taken[vk as usize / 64] >> (vk % 64) & 1 != 0
    }

    fn take(&mut self, vk: u8, now: u64) {
        self.taken[vk as usize / 64] |= 1 << (vk % 64);
        self.last = now;
    }

    /// Kısayol tuşu alındı.
    pub fn open_with(&mut self, vk: u8, now: u64) {
        self.take(vk, now);
        self.opener = Some(vk);
    }

    fn drop(&mut self, vk: u8) {
        self.opener = self.opener.filter(|o| *o != vk);
        self.taken[vk as usize / 64] &= !(1 << (vk % 64));
    }

    pub fn way(&mut self, p: &Press) -> Way {
        if self.has(p.vk) {
            if !p.down {
                self.drop(p.vk);
                return Way::Eat;
            }
            let repeat = p.now.saturating_sub(self.last) < STALE_MS;
            self.last = p.now;
            if repeat && (!p.open || self.opener == Some(p.vk)) {
                return Way::Eat;
            }
            if p.open {
                self.opener = None;
                return Way::Take;
            }
            self.drop(p.vk);
            return Way::Pass;
        }
        if !p.open || !p.down || p.held {
            return Way::Pass;
        }
        match p.vk {
            0x5B | 0x5C => Way::Leave,
            0x09 | 0x1B if p.alt => Way::Leave,
            // Shift, Ctrl, Alt; ses ve medya tuşları; Print Screen; CarlUI'nin Alt ve
            // Win menüsünü önlemek için gönderdiği atanmamış tuşlar.
            0x10..=0x12 | 0xA0..=0xA5 | 0xAD..=0xB3 | 0x2C | 0x00 | 0xE8 | 0xFF => Way::Pass,
            vk => {
                self.take(vk, p.now);
                Way::Take
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u8 = 0x57;
    const ESC: u8 = 0x1B;

    fn press(vk: u8, down: bool, open: bool, now: u64) -> Press {
        Press { vk, down, open, held: false, alt: false, now }
    }

    #[test]
    fn key_held_before_opening_is_released_to_the_app() {
        let mut k = Keys::default();
        assert_eq!(k.way(&press(W, true, false, 0)), Way::Pass);
        assert_eq!(k.way(&Press { held: true, ..press(W, true, true, 50) }), Way::Pass);
        assert_eq!(k.way(&press(W, false, true, 90)), Way::Pass);
    }

    #[test]
    fn closing_key_never_reaches_the_app() {
        let mut k = Keys::default();
        assert_eq!(k.way(&press(ESC, true, true, 0)), Way::Take);
        assert_eq!(k.way(&press(ESC, true, false, 500)), Way::Eat);
        assert_eq!(k.way(&press(ESC, false, false, 530)), Way::Eat);
        assert_eq!(k.way(&press(ESC, true, false, 600)), Way::Pass);
    }

    #[test]
    fn held_shortcut_key_is_not_typed() {
        let mut k = Keys::default();
        k.open_with(0x58, 0);
        assert_eq!(k.way(&press(0x58, true, true, 400)), Way::Eat);
        assert_eq!(k.way(&press(0x58, false, true, 430)), Way::Eat);
        assert_eq!(k.way(&press(0x58, true, true, 600)), Way::Take);
    }

    #[test]
    fn missed_release_does_not_eat_the_next_press() {
        let mut k = Keys::default();
        k.take(ESC, 0);
        assert_eq!(k.way(&press(ESC, true, false, 5000)), Way::Pass);
        assert_eq!(k.way(&press(ESC, false, false, 5050)), Way::Pass);
    }

    #[test]
    fn system_keys_still_work() {
        let mut k = Keys::default();
        for vk in [0x10, 0xA2, 0xA4, 0xAF, 0xB3, 0x2C] {
            assert_eq!(k.way(&press(vk, true, true, 0)), Way::Pass);
            assert_eq!(k.way(&press(vk, false, true, 0)), Way::Pass);
        }
        assert_eq!(k.way(&press(0x5B, true, true, 0)), Way::Leave);
        assert_eq!(k.way(&Press { alt: true, ..press(0x09, true, true, 0) }), Way::Leave);
        assert_eq!(k.way(&press(0x09, true, true, 0)), Way::Take);
        // Win+X ile açılırken basılı kalan Win kapatmaz.
        assert_eq!(k.way(&Press { held: true, ..press(0x5B, true, true, 0) }), Way::Pass);
    }
}
