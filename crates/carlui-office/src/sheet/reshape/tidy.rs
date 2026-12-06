//! Bu modül "başka yerden gelen metindeki fazla boşluk ve görünmez
//! karakterler gitsin, metin olarak duran sayılar sayı olsun" sorununu çözüyor.

use super::*;

/// KIRP: baştaki, sondaki ve yan yana fazla boşluklar gider.
pub fn trim(s: &str) -> String {
    s.split(' ').filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
}

/// TEMİZ: yazdırılamayan denetim karakterleri gider.
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| *c as u32 >= 32).collect()
}

/// Menüdeki temizlik: web'den gelen bölünmez boşluk ve sıfır genişlikli
/// karakterler de gider, hücre içi satır sonları kalır.
pub(super) fn tidy(s: &str) -> String {
    let s: String = s
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{2060}' | '\u{FEFF}' | '\u{AD}'))
        .map(|c| if matches!(c, '\u{A0}' | '\u{2007}' | '\u{202F}' | '\t') { ' ' } else { c })
        .collect();
    s.split('\n').map(|l| trim(&clean(l))).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// Metin duran sayı; telefon, posta kodu gibi 0 ile başlayan ve 15 basamaktan
/// uzun (sayıya dönünce bozulan) numaralar metin kalır.
pub(super) fn as_number(s: &str) -> Option<Val> {
    let t = tidy(s);
    let digits = t.chars().filter(char::is_ascii_digit).count();
    let lead = t.trim_start_matches(['-', '+']);
    if digits > 15 || t.starts_with('+') || (lead.starts_with('0') && lead.chars().nth(1).is_some_and(|c| c.is_ascii_digit())) {
        return None;
    }
    Some(parse_input(&t)).filter(|v| matches!(v, Val::Num(_)))
}

impl Book {
    /// Aralıktaki metinleri `f` ile değiştirir: (değişen hücre sayısı, geri alma).
    fn each_text(&mut self, sh: usize, (a, b): Area, f: impl Fn(&str) -> Option<Val>) -> (usize, Undo) {
        let jobs: Vec<((u32, u32), Val)> = self.sheets[sh]
            .cells
            .range((a.0, 0)..=(b.0, u32::MAX))
            .filter(|(k, c)| (a.1..=b.1).contains(&k.1) && c.f.is_none())
            .filter_map(|(k, c)| match &c.v {
                Val::Str(s) => f(s).filter(|v| *v != c.v).map(|v| (*k, v)),
                _ => None,
            })
            .collect();
        let undo = self.snapshot(sh, jobs.iter().map(|j| j.0));
        let n = jobs.len();
        for ((r, c), v) in jobs {
            let mut s = self.sheets[sh].get(r, c).map_or(0, |x| x.s);
            // "Metin" biçimli hücrede sayı yine metin gibi görünürdü.
            if matches!(v, Val::Num(_)) && self.fmt_code(s) == "@" {
                s = self.restyle(s, Some("General"), |_| {});
            }
            self.put(sh, r, c, Cell { v, s, ..Default::default() });
        }
        self.recalc();
        (n, undo)
    }

    pub fn tidy_text(&mut self, sh: usize, area: Area) -> (usize, Undo) {
        self.each_text(sh, area, |s| {
            let t = tidy(s);
            Some(if t.is_empty() { Val::Empty } else { Val::Str(t) })
        })
    }

    pub fn text_to_numbers(&mut self, sh: usize, area: Area) -> (usize, Undo) {
        self.each_text(sh, area, as_number)
    }
}
