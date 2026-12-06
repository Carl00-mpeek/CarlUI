//! Bu modül "tek sütundaki 'Ali;Veli;3' metnini sütunlara bölelim" sorununu
//! çözüyor.

use super::*;

/// Metni ayırıcıdan böler; tırnak içindeki ayırıcıya dokunmaz. Boşlukla
/// bölerken yan yana boşluklar tek ayırıcı sayılır.
pub(super) fn pieces(s: &str, d: &str) -> Vec<String> {
    if d.is_empty() {
        return vec![s.to_string()];
    }
    if d == " " {
        return s.split([' ', '\u{A0}']).filter(|x| !x.is_empty()).map(String::from).collect();
    }
    let (mut out, mut cur, mut rest) = (Vec::new(), String::new(), s);
    while let Some(ch) = rest.chars().next() {
        if ch == '"' && cur.trim().is_empty() {
            // Kapanmayan tırnak sıradan karakterdir.
            if let Some((inside, after)) = quoted(&rest[1..]) {
                cur = inside;
                rest = after;
                continue;
            }
        }
        if let Some(r) = rest.strip_prefix(d) {
            out.push(std::mem::take(&mut cur));
            rest = r;
        } else {
            cur.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out.push(cur);
    out.into_iter().map(|x| x.trim().to_string()).collect()
}

/// Açılış tırnağından sonrası → (içi, kapanıştan sonrası); `""` tırnağın kendisidir.
fn quoted(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c != '"' {
            out.push(c);
        } else if it.peek().is_some_and(|x| x.1 == '"') {
            out.push('"');
            it.next();
        } else {
            return Some((out, &s[i + 1..]));
        }
    }
    None
}

impl Book {
    /// Bölünecek hücreler ve parçaları (formüller ve ayırıcısı olmayanlar atlanır).
    fn split_plan(&self, sh: usize, rows: (u32, u32), col: u32, d: &str) -> Vec<(u32, Vec<String>)> {
        (rows.0..=rows.1)
            .filter(|r| self.sheets[sh].get(*r, col).is_some_and(|c| c.f.is_none() && c.v != Val::Empty))
            .map(|r| (r, pieces(&self.edit_text(sh, r, col), d)))
            .filter(|(_, p)| p.len() > 1)
            .collect()
    }

    /// Bölünürse kaç sütun olur ve sağda kaç dolu hücrenin üstüne yazılır.
    pub fn split_size(&self, sh: usize, rows: (u32, u32), col: u32, d: &str) -> (u32, usize) {
        let plan = self.split_plan(sh, rows, col, d);
        let n = plan.iter().map(|p| p.1.len()).max().unwrap_or(1) as u32;
        let full = |r: u32, c: u32| self.sheets[sh].get(r, c).is_some_and(|x| x.v != Val::Empty || x.f.is_some());
        let hit = plan.iter().map(|(r, p)| (1..p.len() as u32).filter(|j| full(*r, col + j)).count()).sum();
        (n, hit)
    }

    /// Sütunu böler: ilk parça yerinde kalır, ötekiler sağa yazılır.
    pub fn split_text(&mut self, sh: usize, rows: (u32, u32), col: u32, d: &str) -> Undo {
        let plan = self.split_plan(sh, rows, col, d);
        let cells = |r: u32, n: usize| (0..n as u32).map(move |j| (r, col + j)).filter(|k| k.1 <= MAX_C);
        let undo = self.snapshot(sh, plan.iter().flat_map(|(r, p)| cells(*r, p.len())));
        for (r, parts) in plan {
            let src = self.sheets[sh].get(r, col).map_or(0, |c| c.s);
            for ((r, c), text) in cells(r, parts.len()).zip(&parts) {
                let own = self.sheets[sh].get(r, c).map_or(0, |x| x.s);
                let s = if own == 0 { src } else { own };
                if text.starts_with('=') {
                    self.put(sh, r, c, Cell { v: Val::Str(text.clone()), s, ..Default::default() });
                } else {
                    self.put(sh, r, c, Cell { s, ..Default::default() });
                    self.write_input(sh, r, c, text);
                }
            }
        }
        self.recalc();
        undo
    }
}
