//! Bu modül "tabloda toplu düzenlemeler: formülleriyle kopyala-yapıştır,
//! doldurma tutamacıyla seri, sıralama, bul / değiştir, sayfa adını değiştirme
//! ve sayfa silme" sorununu çözüyor. Her işlem geri alma kaydı döndürür.

use super::{formula, numfmt, parse_input, Book, Cell, Undo, Val};
use std::cmp::Ordering;

const MAX_R: u32 = 1_048_575;
const MAX_C: u32 = 16_383;

/// Uygulama içinde kopyalanan hücreler: yapıştırırken formüller kayar.
/// Panodaki metin `text` ile aynıysa kullanılır; değilse dışarıdan gelen metin yapıştırılır.
#[derive(Clone)]
pub struct Clip {
    pub text: String,
    pub origin: (u32, u32),
    pub cells: Vec<Vec<Option<Cell>>>,
    /// Kesildi: formüller olduğu gibi taşınır.
    pub cut: bool,
}

/// Doldururken sırayla ilerleyen adlar (gün, ay).
const LISTS: &[&[&str]] = &[
    &["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"],
    &["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"],
    &["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"],
    &["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"],
    &["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    &["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
];

fn list_pos(s: &str) -> Option<(usize, usize)> {
    let l = s.trim().to_lowercase();
    LISTS.iter().enumerate().find_map(|(li, list)| list.iter().position(|x| x.to_lowercase() == l).map(|i| (li, i)))
}

/// "Ürün 7" → ("Ürün ", 7, 1).
fn trailing_num(s: &str) -> Option<(&str, i64, usize)> {
    let digits = s.chars().rev().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits == s.len() || digits > 15 {
        return None;
    }
    let (head, num) = s.split_at(s.len() - digits);
    Some((head, num.parse().ok()?, digits))
}

/// Sıralama karşılaştırması: sayılar metinlerden önce, metin büyük/küçük harf duyarsız.
fn order(a: &Val, b: &Val) -> Ordering {
    let rank = |v: &Val| match v {
        Val::Num(_) => 0,
        Val::Str(_) => 1,
        Val::Bool(_) => 2,
        Val::Err(_) => 3,
        Val::Empty => 4,
    };
    match (a, b) {
        (Val::Num(x), Val::Num(y)) => x.total_cmp(y),
        (Val::Str(x), Val::Str(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Val::Bool(x), Val::Bool(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// Büyük/küçük harf duyarsız değiştirme; kaç kez değiştiğini de döner.
pub fn replace_ci(s: &str, what: &str, with: &str) -> (String, usize) {
    if what.is_empty() {
        return (s.to_string(), 0);
    }
    let (ls, lw) = (s.to_lowercase(), what.to_lowercase());
    // Küçültme uzunluğu değiştirdiyse (İ gibi) birebir eşleşmeye dön.
    if ls.len() != s.len() || lw.len() != what.len() {
        let n = s.matches(what).count();
        return (s.replace(what, with), n);
    }
    let mut out = String::new();
    let mut p = 0;
    let mut n = 0;
    while let Some(i) = ls[p..].find(&lw) {
        out.push_str(&s[p..p + i]);
        out.push_str(with);
        p += i + what.len();
        n += 1;
    }
    out.push_str(&s[p..]);
    (out, n)
}

impl Book {
    /// Aralığın hücrelerini (formül ve stilleriyle) kopyalar.
    pub fn clip(&self, sh: usize, a: (u32, u32), b: (u32, u32), cut: bool) -> Clip {
        let cells = (a.0..=b.0)
            .map(|r| {
                (a.1..=b.1)
                    .map(|c| {
                        self.sheets[sh].get(r, c).cloned().map(|mut x| {
                            x.raw = None;
                            x.si = None;
                            x
                        })
                    })
                    .collect()
            })
            .collect();
        Clip { text: self.copy_tsv(sh, a, b), origin: a, cells, cut }
    }

    /// Kopyalanan hücreleri `at`'tan başlayarak `tiles` (satır, sütun) kez
    /// yan yana yapıştırır; göreli başvurular yeni yere göre kayar.
    pub fn paste_cells(&mut self, sh: usize, at: (u32, u32), clip: &Clip, tiles: (u32, u32)) -> Undo {
        let h = clip.cells.len() as u32;
        let w = clip.cells.first().map_or(0, |r| r.len()) as u32;
        let mut jobs = Vec::new();
        for ti in 0..tiles.0 {
            for tj in 0..tiles.1 {
                for i in 0..h {
                    for j in 0..w {
                        let (r, c) = (at.0 + ti * h + i, at.1 + tj * w + j);
                        if r <= MAX_R && c <= MAX_C {
                            jobs.push(((r, c), (i, j)));
                        }
                    }
                }
            }
        }
        let undo = self.snapshot(sh, jobs.iter().map(|j| j.0));
        for ((r, c), (i, j)) in jobs {
            let src = &clip.cells[i as usize][j as usize];
            let mut cell = src.clone().unwrap_or_default();
            if let (Some(f), false) = (&cell.f, clip.cut) {
                let dr = r as i64 - (clip.origin.0 + i) as i64;
                let dc = c as i64 - (clip.origin.1 + j) as i64;
                cell.f = Some(formula::shift(f, dr, dc));
            }
            self.put(sh, r, c, cell);
        }
        self.recalc();
        undo
    }

    /// Doldurma tutamacı: `a..b` kaynağını dikeyde (`vertical`) ya da yatayda
    /// `n` hücre uzatır (`n` < 0 yukarı / sola). Sayılar aralıklı seri, tarih
    /// günlük seri, "Ürün 1" → "Ürün 2", gün/ay adları sırayla ilerler;
    /// formüller kayarak kopyalanır.
    pub fn fill(&mut self, sh: usize, a: (u32, u32), b: (u32, u32), vertical: bool, n: i64) -> Undo {
        let (s0, s1) = if vertical { (a.0, b.0) } else { (a.1, b.1) };
        let lanes = if vertical { a.1..=b.1 } else { a.0..=b.0 };
        let max = if vertical { MAX_R } else { MAX_C } as i64;
        let k = (s1 - s0 + 1) as i64;
        let targets: Vec<i64> = if n > 0 { (s1 as i64 + 1..=(s1 as i64 + n).min(max)).collect() } else { ((s0 as i64 + n).max(0)..s0 as i64).collect() };
        let at = |lane: u32, p: u32| if vertical { (p, lane) } else { (lane, p) };
        let keys: Vec<(u32, u32)> = lanes.clone().flat_map(|l| targets.iter().map(move |p| at(l, *p as u32))).collect();
        let undo = self.snapshot(sh, keys);
        for lane in lanes {
            let src: Vec<Option<Cell>> = (s0..=s1).map(|p| self.sheets[sh].get(at(lane, p).0, at(lane, p).1).cloned()).collect();
            let plain: Option<Vec<f64>> = src.iter().map(|c| c.as_ref().filter(|c| c.f.is_none()).and_then(|c| if let Val::Num(x) = c.v { Some(x) } else { None })).collect();
            let date = src[0].as_ref().is_some_and(|c| numfmt::is_date(self.fmt_code(c.s)));
            let series = plain.filter(|_| k >= 2 || date).map(|v| {
                let step = if k >= 2 { (v[v.len() - 1] - v[0]) / (k - 1) as f64 } else { 1.0 };
                (v[0], step)
            });
            // Gün / ay adı dizisi: hepsi aynı listedeyse.
            let lists: Option<Vec<(usize, usize)>> = src.iter().map(|c| c.as_ref().and_then(|c| if let Val::Str(s) = &c.v { list_pos(s) } else { None })).collect();
            let list = lists.filter(|l| l.iter().all(|x| x.0 == l[0].0)).map(|l| {
                let step = if l.len() >= 2 { l[1].1 as i64 - l[0].1 as i64 } else { 1 };
                (l[0].0, l[0].1 as i64, step)
            });
            for p in &targets {
                let t = p - s0 as i64;
                let idx = t.rem_euclid(k) as usize;
                let q = t.div_euclid(k);
                let (r, c) = at(lane, *p as u32);
                let base = src[idx].clone().map(|mut x| {
                    x.raw = None;
                    x.si = None;
                    x
                });
                let cell = if let Some((first, step)) = series {
                    let v = first + step * t as f64;
                    // Kayan nokta kırıntısını temizle (0,1+0,2 gibi).
                    let v = (v * 1e9).round() / 1e9;
                    Cell { v: Val::Num(v), s: base.map(|b| b.s).unwrap_or(0), ..Default::default() }
                } else if let Some((li, i0, step)) = list {
                    let items = LISTS[li];
                    let i = (i0 + step * t).rem_euclid(items.len() as i64) as usize;
                    Cell { v: Val::Str(items[i].to_string()), s: base.map(|b| b.s).unwrap_or(0), ..Default::default() }
                } else {
                    let mut cell = base.unwrap_or_default();
                    if let Some(f) = &cell.f {
                        let d = *p - (s0 as i64 + idx as i64);
                        cell.f = Some(if vertical { formula::shift(f, d, 0) } else { formula::shift(f, 0, d) });
                    } else if let Val::Str(s) = &cell.v {
                        if let Some((head, num, width)) = trailing_num(s) {
                            let nv = (num + q * k).max(0);
                            cell.v = Val::Str(format!("{head}{nv:0width$}"));
                        }
                    }
                    cell
                };
                self.put(sh, r, c, cell);
            }
        }
        self.recalc();
        undo
    }

    /// `a..b` satırlarını `col` sütununa göre sıralar (`header`: ilk satır yerinde kalır).
    /// Boş değerler hep sona gider; satırdaki formüller yeni satırına göre kayar.
    pub fn sort_rows(&mut self, sh: usize, a: (u32, u32), b: (u32, u32), col: u32, desc: bool, header: bool) -> Undo {
        let r0 = if header { a.0 + 1 } else { a.0 };
        if r0 > b.0 {
            return Undo { sheet: sh, ..Default::default() };
        }
        let mut rows: Vec<(u32, Vec<Option<Cell>>)> = (r0..=b.0).map(|r| (r, (a.1..=b.1).map(|c| self.sheets[sh].get(r, c).cloned()).collect())).collect();
        let ci = (col - a.1) as usize;
        let key = |row: &(u32, Vec<Option<Cell>>)| row.1[ci].as_ref().map(|c| c.v.clone()).unwrap_or(Val::Empty);
        rows.sort_by(|x, y| {
            let (kx, ky) = (key(x), key(y));
            match (kx == Val::Empty, ky == Val::Empty) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                _ if desc => order(&ky, &kx),
                _ => order(&kx, &ky),
            }
        });
        let keys: Vec<(u32, u32)> = (r0..=b.0).flat_map(|r| (a.1..=b.1).map(move |c| (r, c))).collect();
        let undo = self.snapshot(sh, keys);
        for (i, (orig, cells)) in rows.into_iter().enumerate() {
            let r = r0 + i as u32;
            for (j, cell) in cells.into_iter().enumerate() {
                let c = a.1 + j as u32;
                let mut cell = cell.unwrap_or_default();
                cell.raw = None;
                cell.si = None;
                if let Some(f) = &cell.f {
                    if orig != r {
                        cell.f = Some(formula::shift(f, r as i64 - orig as i64, 0));
                    }
                }
                self.put(sh, r, c, cell);
            }
        }
        self.recalc();
        undo
    }

    /// `a..b` aralığında `cols` sütunlarındaki görünen değerleri aynı olan satırlardan
    /// ilkini bırakır (büyük/küçük harf ayrılmaz). Kalanlar aralığın içinde yukarı
    /// kayar, dışındaki hücrelere dokunulmaz. Silinen satır sayısını döner.
    pub fn remove_dups(&mut self, sh: usize, a: (u32, u32), b: (u32, u32), cols: &[u32], header: bool) -> (u32, Undo) {
        let r0 = if header { a.0 + 1 } else { a.0 };
        let mut seen = std::collections::HashSet::new();
        let keep: Vec<u32> = (r0..=b.0).filter(|r| seen.insert(cols.iter().map(|c| self.display(sh, *r, *c).to_lowercase()).collect::<Vec<_>>())).collect();
        let total = (b.0 + 1).saturating_sub(r0);
        let gone = total - keep.len() as u32;
        let undo = self.snapshot(sh, (r0..=b.0).flat_map(|r| (a.1..=b.1).map(move |c| (r, c))));
        if gone == 0 {
            return (0, undo);
        }
        for i in 0..total {
            let r = r0 + i;
            // Kaynak satır hep hedefin altındadır ya da kendisidir: henüz ezilmemiştir.
            let from = keep.get(i as usize).copied();
            if from == Some(r) {
                continue;
            }
            for c in a.1..=b.1 {
                let mut cell = from.and_then(|f| self.sheets[sh].get(f, c).cloned()).unwrap_or_default();
                cell.raw = None;
                cell.si = None;
                if let (Some(f), Some(from)) = (&cell.f, from) {
                    cell.f = Some(formula::shift(f, r as i64 - from as i64, 0));
                }
                self.put(sh, r, c, cell);
            }
        }
        self.recalc();
        (gone, undo)
    }

    /// `from`'dan sonraki ilk eşleşen hücre (görünen değerde ya da formülde),
    /// sayfanın sonundan başa sarar; önce satır, sonra sütun sırası.
    pub fn find_next(&self, sh: usize, from: (u32, u32), what: &str) -> Option<(u32, u32)> {
        if what.is_empty() {
            return None;
        }
        let w = what.to_lowercase();
        let hit = |k: &(u32, u32)| {
            self.display(sh, k.0, k.1).to_lowercase().contains(&w) || self.sheets[sh].get(k.0, k.1).and_then(|c| c.f.as_ref()).is_some_and(|f| f.to_lowercase().contains(&w))
        };
        let cells = &self.sheets[sh].cells;
        cells.range((from.0, from.1.saturating_add(1))..).map(|(k, _)| *k).find(|k| hit(k)).or_else(|| cells.range(..=from).map(|(k, _)| *k).find(|k| hit(k)))
    }

    /// Hücrenin metnindeki (ya da formülündeki) eşleşmeleri değiştirir.
    pub fn replace_in(&mut self, sh: usize, r: u32, c: u32, what: &str, with: &str) -> usize {
        let Some(cell) = self.sheets[sh].get(r, c).cloned() else { return 0 };
        let src = self.edit_text(sh, r, c);
        let (out, n) = replace_ci(&src, what, with);
        if n == 0 {
            return 0;
        }
        let mut nc = Cell { s: cell.s, ..Default::default() };
        if let Some(f) = out.strip_prefix('=').filter(|_| cell.f.is_some()) {
            nc.f = Some(formula::normalize(f));
        } else {
            nc.v = parse_input(&out);
        }
        self.put(sh, r, c, nc);
        n
    }

    /// Sayfadaki tüm eşleşmeleri değiştirir: (değişen hücre sayısı, geri alma).
    pub fn replace_all(&mut self, sh: usize, what: &str, with: &str) -> (usize, Undo) {
        let w = what.to_lowercase();
        let keys: Vec<(u32, u32)> = self.sheets[sh].cells.keys().copied().filter(|k| self.edit_text(sh, k.0, k.1).to_lowercase().contains(&w)).collect();
        let undo = self.snapshot(sh, keys.iter().copied());
        let mut n = 0;
        for (r, c) in keys {
            if self.replace_in(sh, r, c, what, with) > 0 {
                n += 1;
            }
        }
        self.recalc();
        (n, undo)
    }

    /// Tüm sayfalardaki formülleri `f` ile yeniden yazar; değişen hücreler kaydedilecek.
    fn rewrite_formulas(&mut self, f: impl Fn(&str) -> String) {
        for sheet in &mut self.sheets {
            if super::valid::rewrite(&mut sheet.valid, &f) {
                sheet.valid_dirty = true;
            }
            let mut changed = Vec::new();
            for (k, cell) in sheet.cells.iter_mut() {
                if let Some(src) = &cell.f {
                    let nf = f(src);
                    if &nf != src {
                        cell.f = Some(nf);
                        cell.raw = None;
                        changed.push((*k, cell.si.take()));
                    }
                }
            }
            for (k, si) in changed {
                if let Some(si) = si {
                    for (k2, c2) in sheet.cells.iter_mut() {
                        if c2.si == Some(si) {
                            c2.si = None;
                            c2.raw = None;
                            sheet.dirty.insert(*k2);
                        }
                    }
                }
                sheet.dirty.insert(k);
            }
        }
    }

    /// Sayfa adını değiştirir; geçersizse nedenini döner.
    pub fn rename_sheet(&mut self, i: usize, name: &str) -> Result<Undo, &'static str> {
        let name = name.trim();
        if name.is_empty() {
            return Err(carlui_core::t!("Ad boş olamaz", "The name can't be empty"));
        }
        if name.chars().count() > 31 || name.contains(['[', ']', ':', '*', '?', '/', '\\']) || name.starts_with('\'') || name.ends_with('\'') {
            return Err(carlui_core::t!("Ad en çok 31 karakter olmalı ve [ ] : * ? / \\ içermemeli", "Names are at most 31 characters, without [ ] : * ? / \\"));
        }
        if self.sheets.iter().enumerate().any(|(j, s)| j != i && s.name.eq_ignore_ascii_case(name)) {
            return Err(carlui_core::t!("Bu adda bir sayfa zaten var", "A sheet with this name already exists"));
        }
        let undo = self.snapshot_all(i);
        let old = std::mem::replace(&mut self.sheets[i].name, name.to_string());
        super::chart::rename(&mut self.sheets, &old, name);
        self.rewrite_formulas(|f| formula::rename_refs(f, &old, Some(name)));
        self.rewrite_names(|n| formula::rename_refs(&n.refers, &old, Some(name)));
        self.recalc();
        Ok(undo)
    }

    /// Sayfayı siler (son sayfa silinmez); ona başvuran formüller `#REF!` olur.
    pub fn delete_sheet(&mut self, i: usize) -> Option<Undo> {
        if self.sheets.len() < 2 || i >= self.sheets.len() {
            return None;
        }
        let undo = self.snapshot_all(i);
        let old = self.sheets.remove(i).name;
        self.rewrite_formulas(|f| formula::rename_refs(f, &old, None));
        self.drop_sheet_names(i);
        self.rewrite_names(|n| formula::rename_refs(&n.refers, &old, None));
        self.recalc();
        Some(undo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(rows: &[&[&str]]) -> Book {
        let mut b = Book::new_blank();
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                if !v.is_empty() {
                    b.set_input(0, r as u32, c as u32, v);
                }
            }
        }
        b
    }

    #[test]
    fn paste_shifts_formulas() {
        let _lang = crate::test_lang("en");
        let mut b = book(&[&["1", "=A1*2"], &["5", ""]]);
        let clip = b.clip(0, (0, 1), (0, 1), false);
        b.paste_cells(0, (1, 1), &clip, (3, 1));
        assert_eq!(b.sheets[0].get(1, 1).unwrap().f.as_deref(), Some("A2*2"));
        assert_eq!(b.display(0, 1, 1), "10");
        assert_eq!(b.sheets[0].get(3, 1).unwrap().f.as_deref(), Some("A4*2"));
        let cut = Clip { cut: true, ..clip };
        b.paste_cells(0, (5, 3), &cut, (1, 1));
        assert_eq!(b.sheets[0].get(5, 3).unwrap().f.as_deref(), Some("A1*2"));
    }

    #[test]
    fn fill_series() {
        let _lang = crate::test_lang("en");
        let mut b = book(&[&["1", "Item 9", "=A1+1", "Monday", "5"], &["3", "", "", "", ""]]);
        b.fill(0, (0, 0), (1, 0), true, 2);
        assert_eq!((b.display(0, 2, 0), b.display(0, 3, 0)), ("5".into(), "7".into()));
        b.fill(0, (0, 1), (0, 4), true, 2);
        assert_eq!(b.display(0, 2, 1), "Item 11");
        assert_eq!(b.sheets[0].get(2, 2).unwrap().f.as_deref(), Some("A3+1"));
        assert_eq!(b.display(0, 2, 3), "Wednesday");
        assert_eq!(b.display(0, 2, 4), "5");
        // Yukarı doğru.
        let mut b = book(&[&[""], &[""], &["10"], &["20"]]);
        b.fill(0, (2, 0), (3, 0), true, -2);
        assert_eq!(b.display(0, 0, 0), "-10");
        // Tarih günlük ilerler.
        let mut b = book(&[&["01.03.2024"]]);
        b.fill(0, (0, 0), (0, 0), true, 1);
        assert_eq!(b.edit_text(0, 1, 0), "02.03.2024");
    }

    #[test]
    fn sort_and_replace() {
        let _lang = crate::test_lang("en");
        let mut b = book(&[&["Name", "Qty"], &["pear", "3"], &["Apple", "1"], &["fig", ""], &["kiwi", "2"]]);
        b.set_input(0, 1, 2, "=B2*10");
        b.sort_rows(0, (0, 0), (4, 2), 1, false, true);
        let col: Vec<String> = (1..5).map(|r| b.display(0, r, 0)).collect();
        assert_eq!(col, ["Apple", "kiwi", "pear", "fig"]);
        assert_eq!(b.sheets[0].get(3, 2).unwrap().f.as_deref(), Some("B4*10"));
        assert_eq!(b.display(0, 3, 2), "30");
        b.sort_rows(0, (1, 0), (4, 0), 0, true, false);
        assert_eq!(b.display(0, 1, 0), "pear");
        let (n, _) = b.replace_all(0, "P", "b");
        assert_eq!(n, 2);
        assert_eq!(b.display(0, 4, 0), "Abble");
        assert_eq!(b.find_next(0, (0, 0), "KIW"), Some((2, 0)));
    }

    #[test]
    fn duplicates() {
        let _lang = crate::test_lang("en");
        let mut b = book(&[&["Ad", "N"], &["a", "1"], &["A", "1"], &["b", "2"], &["a", "3"], &["b", "2"]]);
        b.set_input(0, 4, 2, "=B5*2");
        b.set_input(0, 5, 5, "dış");
        // C sütunu karşılaştırmaya girmez.
        let (n, u) = b.remove_dups(0, (0, 0), (5, 2), &[0, 1], true);
        assert_eq!(n, 2);
        assert_eq!([b.display(0, 2, 0), b.display(0, 3, 0), b.display(0, 4, 0)], ["b", "a", ""]);
        assert_eq!(b.sheets[0].get(3, 2).unwrap().f.as_deref(), Some("B4*2"));
        assert_eq!([b.display(0, 3, 2), b.display(0, 5, 5)], ["6", "dış"]);
        b.restore(u);
        assert_eq!([b.display(0, 5, 0), b.display(0, 4, 2)], ["b", "6"]);
        assert_eq!(b.remove_dups(0, (0, 0), (5, 1), &[0], true).0, 3);
        assert_eq!(b.remove_dups(0, (0, 0), (0, 1), &[0], true).0, 0);
    }

    #[test]
    fn rename_and_delete_sheet() {
        let _lang = crate::test_lang("en");
        let mut b = book(&[&["4"]]);
        b.add_sheet();
        b.set_input(1, 0, 0, "=Sheet1!A1*2");
        b.rename_sheet(0, "Data 1").unwrap();
        assert_eq!(b.sheets[1].get(0, 0).unwrap().f.as_deref(), Some("'Data 1'!A1*2"));
        assert_eq!(b.display(1, 0, 0), "8");
        assert!(b.rename_sheet(1, "data 1").is_err());
        b.delete_sheet(0).unwrap();
        assert_eq!(b.sheets[0].get(0, 0).unwrap().f.as_deref(), Some("#REF!*2"));
        assert!(b.delete_sheet(0).is_none());
    }
}
