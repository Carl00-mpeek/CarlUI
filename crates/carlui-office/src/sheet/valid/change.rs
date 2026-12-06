//! Bu modül "kuralı alana koyalım, alandan çıkaralım, satır eklenince kaydıralım" sorununu
//! çözüyor.

use super::*;

impl Rule {
    /// Formülleri yeni başlangıç hücresine göre yazar (aralıklar değişmeden önce).
    fn rebase(&mut self, to: (u32, u32)) {
        if to != self.base() {
            self.f1 = self.at(&self.f1, to.0, to.1);
            self.f2 = self.at(&self.f2, to.0, to.1);
        }
    }

    /// `cut` aralığını kuraldan çıkarır.
    fn remove(&mut self, cut: Area) {
        let left: Vec<Area> = self.areas.iter().flat_map(|a| cf::subtract(*a, cut)).collect();
        if let Some(first) = left.first() {
            self.rebase(first.0);
        }
        self.areas = left;
    }
}

/// Aralıktaki eski kuralları kaldırır, istenirse yenisini koyar.
pub fn set(rules: &mut Vec<Rule>, area: Area, new: Option<Rule>) {
    for r in rules.iter_mut() {
        r.remove(area);
    }
    rules.retain(|r| !r.areas.is_empty());
    rules.extend(new);
}

/// Satır/sütun ekleme-silmede kuralların kapsadığı aralıklar. Formüllerdeki
/// başvurular ayrıca `formula::restructure` ile düzeltilir.
pub fn shift(rules: &mut Vec<Rule>, rows: bool, at: u32, n: i64) {
    let limit = if rows { 1_048_575 } else { 16_383 };
    let end = at as i64 - n.min(0);
    for rule in rules.iter_mut() {
        let mut base = None;
        let mut areas = Vec::new();
        for &(a, b) in &rule.areas {
            let (lo, hi) = if rows { (a.0, b.0) } else { (a.1, b.1) };
            let Some((nlo, nhi)) = cf::shift_span(lo, hi, at, n, limit) else { continue };
            // Baştaki satırlar silindiyse kuralın yeni ilk hücresi eskiden neredeydi?
            let old = if n < 0 && lo >= at && (lo as i64) < end { end as u32 } else { lo };
            base.get_or_insert(if rows { (old, a.1) } else { (a.0, old) });
            areas.push(if rows { ((nlo, a.1), (nhi, b.1)) } else { ((a.0, nlo), (b.0, nhi)) });
        }
        if let Some(b) = base {
            rule.rebase(b);
        }
        rule.areas = areas;
    }
    rules.retain(|r| !r.areas.is_empty());
}

/// Formülleri `f` ile yeniden yazar; değişen oldu mu?
pub fn rewrite(rules: &mut [Rule], f: impl Fn(&str) -> String) -> bool {
    let mut changed = false;
    for rule in rules {
        for src in [&mut rule.f1, &mut rule.f2] {
            if src.is_empty() || literal(src).is_some() {
                continue;
            }
            let n = f(src);
            if n != *src {
                *src = n;
                changed = true;
            }
        }
    }
    changed
}
