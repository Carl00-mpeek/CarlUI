//! Bu modül "kopyalananın yalnızca değerini, formülünü ya da biçimini, devrik
//! olarak ya da bir işlemle yapıştıralım" sorununu çözüyor.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paste {
    Values,
    Formulas,
    Formats,
    Transpose,
    /// Hedefteki sayıyla işlem: `+ - * /`.
    Math(char),
}

impl Clip {
    /// Başka uygulamadan gelen sekmeli metin.
    pub fn from_text(text: &str) -> Clip {
        let cell = |v: &str| Some(Cell { v: parse_input(v), ..Default::default() }).filter(|c| c.v != Val::Empty);
        let mut cells: Vec<Vec<Option<Cell>>> = text.trim_end_matches(['\r', '\n']).split('\n').map(|l| l.trim_end_matches('\r').split('\t').map(cell).collect()).collect();
        let w = cells.iter().map(Vec::len).max().unwrap_or(0);
        cells.iter_mut().for_each(|r| r.resize(w, None));
        Clip { text: text.into(), origin: (0, 0), cells, cut: false }
    }

    /// (satır, sütun) sayısı.
    pub fn size(&self) -> (u32, u32) {
        (self.cells.len().max(1) as u32, self.cells.first().map_or(1, |r| r.len().max(1)) as u32)
    }

    /// Satırlar sütun, sütunlar satır olur; göreli başvurular da devrilir.
    pub fn transposed(&self) -> Clip {
        let (h, w) = self.size();
        let turn = |i: u32, j: u32| {
            let mut x = self.cells.get(i as usize)?.get(j as usize)?.clone()?;
            let (from, to) = ((self.origin.0 + i, self.origin.1 + j), (self.origin.0 + j, self.origin.1 + i));
            x.f = x.f.map(|f| formula::transpose(&f, from, to));
            Some(x)
        };
        let cells = (0..w).map(|j| (0..h).map(|i| turn(i, j)).collect()).collect();
        // Devrik başvurular yeni yerine göre yazıldı; yapıştırırken kalan yol kadar kayar.
        Clip { text: self.text.clone(), origin: self.origin, cells, cut: false }
    }
}

impl Book {
    /// `clip`i `at`'tan başlayarak `tiles` (satır, sütun) kez `how` biçiminde yapıştırır.
    pub fn paste_special(&mut self, sh: usize, at: (u32, u32), clip: &Clip, tiles: (u32, u32), how: Paste) -> Undo {
        let (h, w) = clip.size();
        let keys: Vec<(u32, u32)> = (0..h * tiles.0).flat_map(|i| (0..w * tiles.1).map(move |j| (i, j))).filter(|(i, j)| at.0 + i <= MAX_R && at.1 + j <= MAX_C).collect();
        let undo = self.snapshot(sh, keys.iter().map(|(i, j)| (at.0 + i, at.1 + j)));
        for (i, j) in keys {
            let (r, c, si, sj) = (at.0 + i, at.1 + j, i % h, j % w);
            let src = clip.cells.get(si as usize).and_then(|x| x.get(sj as usize)).cloned().flatten().unwrap_or_default();
            let old = self.sheets[sh].get(r, c).cloned().unwrap_or_default();
            let by = if clip.cut { (0, 0) } else { (r as i64 - (clip.origin.0 + si) as i64, c as i64 - (clip.origin.1 + sj) as i64) };
            let moved = |f: &String| formula::shift(f, by.0, by.1);
            let new = match how {
                Paste::Values => Cell { s: self.value_style(old.s, src.s, &src.v), v: src.v, ..Default::default() },
                Paste::Formulas => Cell { f: src.f.as_ref().map(moved), v: src.v, s: old.s, ..Default::default() },
                Paste::Formats => Cell { s: src.s, raw: None, si: None, ..old },
                Paste::Transpose => Cell { f: src.f.as_ref().map(moved), raw: None, si: None, ..src },
                Paste::Math(op) => match math(&old, &src.v, op) {
                    Some(x) => x,
                    None => continue,
                },
            };
            self.put(sh, r, c, new);
        }
        self.recalc();
        undo
    }

    /// Değer yapışırken hedefin biçimi kalır; hedef "Genel" ise sayı biçimi
    /// kaynaktan gelir (tarih 45292 gibi görünmesin).
    fn value_style(&mut self, dst: u32, src: u32, v: &Val) -> u32 {
        let code = self.fmt_code(src).to_string();
        let plain = |c: &str| c.eq_ignore_ascii_case("general");
        if matches!(v, Val::Num(_)) && plain(self.fmt_code(dst)) && !plain(&code) {
            return self.restyle(dst, Some(&code), |_| {});
        }
        dst
    }
}

/// Hedef hücre `op` kaynak; sayı olmayanlara dokunulmaz (None).
fn math(old: &Cell, src: &Val, op: char) -> Option<Cell> {
    let Val::Num(y) = *src else { return None };
    if let Some(f) = &old.f {
        return Some(Cell { f: Some(format!("({f}){op}{}", if y < 0.0 { format!("({y})") } else { y.to_string() })), s: old.s, ..Default::default() });
    }
    let x = match old.v {
        Val::Num(x) => x,
        Val::Empty => 0.0,
        _ => return None,
    };
    let v = match op {
        '+' => x + y,
        '-' => x - y,
        '*' => x * y,
        _ if y == 0.0 => return Some(Cell { v: Val::Err("#DIV/0!".into()), s: old.s, ..Default::default() }),
        _ => x / y,
    };
    Some(Cell { v: Val::Num(v), s: old.s, ..Default::default() })
}
