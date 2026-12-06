//! Bu modül "yazılan sayı ya da tarih sütuna sığmayınca ##### görünmesin" sorununu
//! çözüyor: genişliği elle ayarlanmamış sütun, Excel'deki gibi kendiliğinden genişler.

use super::*;

/// 13 px yazıda yaklaşık genişlik: rakam ve harfler 7,5; noktalama 3,5.
fn text_px(s: &str) -> f32 {
    s.chars().map(|c| if matches!(c, '.' | ',' | ':' | ' ') { 3.5 } else { 7.5 }).sum()
}

/// Yazı varsayılan sütuna sığmıyorsa gereken genişlik (Excel karakter birimi).
fn needed(s: &str) -> Option<f32> {
    let px = text_px(s) + 10.0;
    (px > 64.0).then(|| (((px - 5.0) / 7.0).min(40.0) * 100.0).round() / 100.0)
}

impl SheetView {
    pub(super) fn widen_for(&mut self, r: u32, c: u32) {
        let s = &self.book.sheets[self.sh];
        if s.col_w.contains_key(&c) || !matches!(s.get(r, c).map(|x| &x.v), Some(Val::Num(_))) {
            return;
        }
        if let Some(w) = needed(&self.book.display(self.sh, r, c)) {
            let s = &mut self.book.sheets[self.sh];
            s.col_w.insert(c, w);
            s.cols_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::needed;

    #[test]
    fn only_wide_numbers_widen() {
        assert_eq!(needed("1234,5"), None);
        assert!(needed("07.12.2026").is_some_and(|w| w > 8.43));
    }
}
