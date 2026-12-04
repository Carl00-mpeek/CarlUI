//! Bu modül "araç pencerelerinde yazı kutusu" sorununu çözüyor: tek satırlı
//! alan. Yazma, imleç (←/→, Home/End; Shift ile seçerek), Backspace/Delete
//! (Ctrl ile kelime), Ctrl+A tümünü seçme ve Ctrl+V yapıştırma desteklenir;
//! seçim varken yazılan seçimin yerine geçer. Çizimi `Painter` üstündedir;
//! odaklı alan vurgu renginde çerçevelenir.

use carlui_ui::paint::{Align, Painter, R, TEXT};

#[derive(Default, Clone)]
pub struct Field {
    pub text: String,
    /// İmleç (bayt konumu).
    cur: usize,
    /// Seçimin öbür ucu (bayt konumu); `None` = seçim yok.
    anchor: Option<usize>,
    /// Son işlemden sonraki yazı uzunluğu: `text` dışarıdan değiştiyse
    /// imleç sona alınır.
    seen: usize,
}

const MAX: usize = 260;

impl Field {
    pub fn new(s: &str) -> Self {
        Self { text: s.to_string(), cur: s.len(), anchor: None, seen: s.len() }
    }

    /// Yeniden adlandırma (Gezgin gibi): uzantısız ad seçili gelir; yazılan
    /// yalnız adın yerine geçer, uzantı görünür kalır ve istenirse değişir.
    #[allow(dead_code)] // carlui-files kullanır; araçlar aynı dosyayı paylaşır.
    pub fn rename(s: &str, dir: bool) -> Self {
        let mut f = Self::new(s);
        let stem = if dir { s.len() } else { s.rfind('.').filter(|&i| i > 0).unwrap_or(s.len()) };
        f.anchor = Some(0);
        f.cur = stem;
        f
    }

    fn sync(&mut self) {
        if self.text.len() != self.seen || self.cur > self.text.len() || !self.text.is_char_boundary(self.cur) {
            self.cur = self.text.len();
            self.anchor = None;
        }
        if self.anchor.is_some_and(|a| a > self.text.len() || !self.text.is_char_boundary(a) || a == self.cur) {
            self.anchor = None;
        }
    }

    fn done(&mut self) {
        self.seen = self.text.len();
    }

    fn range(&self) -> Option<(usize, usize)> {
        self.anchor.filter(|&a| a != self.cur).map(|a| (a.min(self.cur), a.max(self.cur)))
    }

    /// Seçili yazıyı siler; bir şey silindiyse `true`.
    fn cut_sel(&mut self) -> bool {
        let Some((a, b)) = self.range() else {
            self.anchor = None;
            return false;
        };
        self.text.replace_range(a..b, "");
        self.cur = a;
        self.anchor = None;
        true
    }

    fn prev(&self, i: usize) -> usize {
        self.text[..i].chars().next_back().map_or(i, |c| i - c.len_utf8())
    }

    fn next(&self, i: usize) -> usize {
        self.text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
    }

    fn word_left(&self, i: usize) -> usize {
        let t = self.text[..i].trim_end_matches(|c: char| !c.is_alphanumeric());
        t.rfind(|c: char| !c.is_alphanumeric()).map(|j| j + t[j..].chars().next().map_or(1, char::len_utf8)).unwrap_or(0)
    }

    fn word_right(&self, i: usize) -> usize {
        let rest = &self.text[i..];
        let skip = rest.find(|c: char| c.is_alphanumeric()).unwrap_or(rest.len());
        let tail = &rest[skip..];
        i + skip + tail.find(|c: char| !c.is_alphanumeric()).unwrap_or(tail.len())
    }

    fn insert(&mut self, c: char) {
        if self.text.chars().count() < MAX {
            self.text.insert(self.cur, c);
            self.cur += c.len_utf8();
        }
    }

    pub fn char(&mut self, c: char) {
        self.sync();
        self.cut_sel();
        self.insert(c);
        self.done();
    }

    /// İmleci `to` konumuna götürür; Shift basılıysa seçimi genişletir.
    fn go(&mut self, to: usize, shift: bool) {
        if shift {
            self.anchor.get_or_insert(self.cur);
        } else {
            self.anchor = None;
        }
        self.cur = to;
    }

    /// Klavye tuşu; `true` = işlendi.
    pub fn key(&mut self, vk: u16, ctrl: bool) -> bool {
        self.sync();
        let shift = carlui_ui::view::shift();
        match (vk, ctrl) {
            (0x08, _) => {
                if !self.cut_sel() {
                    let from = if ctrl { self.word_left(self.cur) } else { self.prev(self.cur) };
                    self.text.replace_range(from..self.cur, "");
                    self.cur = from;
                }
            }
            (0x2E, _) => {
                if !self.cut_sel() {
                    let to = if ctrl { self.word_right(self.cur) } else { self.next(self.cur) };
                    self.text.replace_range(self.cur..to, "");
                }
            }
            (0x25, _) => {
                // Seçim varken Shift'siz ←: seçimin başına.
                let to = match self.range() {
                    Some((a, _)) if !shift => a,
                    _ if ctrl => self.word_left(self.cur),
                    _ => self.prev(self.cur),
                };
                self.go(to, shift);
            }
            (0x27, _) => {
                let to = match self.range() {
                    Some((_, b)) if !shift => b,
                    _ if ctrl => self.word_right(self.cur),
                    _ => self.next(self.cur),
                };
                self.go(to, shift);
            }
            (0x24, _) => self.go(0, shift),
            (0x23, _) => self.go(self.text.len(), shift),
            (0x41, true) => {
                self.anchor = Some(0);
                self.cur = self.text.len();
            }
            (0x56, true) => {
                let paste = carlui_clip::capture::plain_text().unwrap_or_default();
                self.cut_sel();
                for c in paste.chars().filter(|c| !c.is_control()) {
                    self.insert(c);
                }
            }
            _ => return false,
        }
        self.done();
        true
    }

    pub fn paint<A: Clone>(&self, p: &mut Painter<A>, r: R, focused: bool, placeholder: &str, act: A) {
        let hot = p.hover(r);
        p.round(r, 6.0, 0x000000, 0.22);
        if focused {
            p.outline(r, 6.0, p.accent, 0.9);
        } else {
            p.outline(r, 6.0, 0xFFFFFF, if hot { 0.22 } else { 0.12 });
        }
        let inner = R::new(r.x + 10.0, r.y, r.w - 20.0, r.h);
        if self.text.is_empty() {
            p.text(placeholder, inner, 13.0, false, TEXT, 0.35, Align::Left);
        }
        // Dışarıdan değişmiş yazıda imleç sondadır (bir sonraki tuşta da öyle olur).
        let stale = self.text.len() != self.seen || self.cur > self.text.len() || !self.text.is_char_boundary(self.cur);
        let cur = if stale { self.text.len() } else { self.cur };
        let sel = if stale { None } else { self.range().filter(|&(a, b)| b <= self.text.len() && self.text.is_char_boundary(a) && self.text.is_char_boundary(b)) };
        let tw = p.fonts.width(&self.text, 13.0, false);
        // Taşan yazı sağa yaslanır: imleç hep görünür.
        let align = if tw > inner.w - 4.0 { Align::Right } else { Align::Left };
        let x0 = if align == Align::Right { inner.right() - tw } else { inner.x };
        let at = |p: &Painter<A>, i: usize| (x0 + p.fonts.width(&self.text[..i], 13.0, false)).clamp(inner.x, inner.right());
        if focused {
            if let Some((a, b)) = sel {
                let (xa, xb) = (at(p, a), at(p, b));
                p.fill(R::new(xa, r.y + r.h / 2.0 - 10.0, (xb - xa).max(1.0), 20.0), p.accent, 0.45);
            }
        }
        p.text(&self.text, inner, 13.0, false, TEXT, 0.92, align);
        if focused {
            let cx = at(p, cur) + if cur == self.text.len() && align == Align::Left { 1.0 } else { 0.0 };
            p.fill(R::new(cx, r.y + r.h / 2.0 - 8.0, 1.2, 16.0), TEXT, 0.85);
        }
        p.hit(r, act);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_delete() {
        let mut f = Field::new("tatil fotoğraf ");
        f.key(0x08, true);
        assert_eq!(f.text, "tatil ");
        f.key(0x08, true);
        assert_eq!(f.text, "");
        let mut f = Field::new("ab");
        f.key(0x08, false);
        assert_eq!(f.text, "a");
    }

    #[test]
    fn rename_keeps_extension() {
        let mut f = Field::rename("rapor.final.pdf", false);
        f.char('x');
        assert_eq!(f.text, "x.pdf");
        f.key(0x23, false);
        f.key(0x08, false);
        f.char('n');
        assert_eq!(f.text, "x.pdn");
        // Klasör ve uzantısız / noktayla başlayan adlar: tümü seçili.
        let mut f = Field::rename("klasör.v2", true);
        f.char('a');
        assert_eq!(f.text, "a");
        let mut f = Field::rename(".gitignore", false);
        f.char('a');
        assert_eq!(f.text, "a");
    }

    #[test]
    fn edit_in_middle() {
        let mut f = Field::new("aç");
        f.key(0x25, false);
        f.char('ğ');
        assert_eq!(f.text, "ağç");
        f.key(0x2E, false);
        assert_eq!(f.text, "ağ");
        // Dışarıdan değişen yazı: imleç sona.
        f.text = "yeni".into();
        f.char('!');
        assert_eq!(f.text, "yeni!");
    }
}
