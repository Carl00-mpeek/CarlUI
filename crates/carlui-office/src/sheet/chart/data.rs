//! Bu modül "grafiğin göstereceği değerleri kitaptan okuyalım; seçimden ya da
//! dolu bölgeden yeni grafik kuralım" sorununu çözüyor.

use super::*;

// ---------------------------------------------------------------- veri

/// Çizilecek değerler.
pub struct Data {
    pub cats: Vec<String>,
    /// (ad, değerler, renk)
    pub series: Vec<(String, Vec<Option<f64>>, u32)>,
    /// Değer ekseninin sayı biçimi.
    pub fmt: String,
}

pub fn data(book: &Book, here: usize, ch: &Chart) -> Data {
    let mut fmt = String::from("General");
    let mut series = Vec::new();
    let mut cats: Vec<String> = Vec::new();
    for (i, s) in ch.series.iter().enumerate() {
        let mut vals = Vec::new();
        if let Some(sh) = s.val.sheet_of(book, here) {
            for (k, (r, c)) in s.val.cells().into_iter().enumerate() {
                let cell = book.sheets[sh].get(r, c);
                if i == 0 && k == 0 {
                    if let Some(cell) = cell {
                        fmt = book.fmt_code(cell.s).to_string();
                    }
                }
                vals.push(match cell.map(|c| &c.v) {
                    Some(Val::Num(n)) => Some(*n),
                    _ => None,
                });
            }
        }
        let name = match &s.name {
            Some(n) => n.sheet_of(book, here).map(|sh| book.display(sh, n.r0, n.c0)).unwrap_or_default(),
            None => s.label.clone(),
        };
        let name = if name.is_empty() { format!("{} {}", t!("Seri", "Series"), i + 1) } else { name };
        if cats.is_empty() {
            if let Some(cr) = &s.cat {
                if let Some(sh) = cr.sheet_of(book, here) {
                    cats = cr.cells().into_iter().map(|(r, c)| book.display(sh, r, c)).collect();
                }
            }
        }
        series.push((name, vals, s.color.unwrap_or(PALETTE[i % PALETTE.len()])));
    }
    let n = series.iter().map(|s| s.1.len()).max().unwrap_or(0);
    if cats.len() < n {
        for i in cats.len()..n {
            cats.push((i + 1).to_string());
        }
    }
    cats.truncate(n);
    Data { cats, series, fmt }
}

/// Seçimden grafik: ilk satır metinse seri adları, ilk sütun metinse kategoriler.
/// Satırlar sütunlardan çoksa seriler sütunlardır.
pub fn from_selection(book: &Book, sh: usize, a: (u32, u32), b: (u32, u32), kind: Kind) -> Option<Chart> {
    let s = &book.sheets[sh];
    let name = s.name.clone();
    let text = |r: u32, c: u32| matches!(s.get(r, c).map(|c| &c.v), Some(Val::Str(_)));
    let (r0, c0, r1, c1) = (a.0, a.1, b.0, b.1);
    let head_row = r1 > r0 && (c0..=c1).any(|c| text(r0, c));
    let head_col = c1 > c0 && ((r0 + head_row as u32)..=r1).any(|r| text(r, c0));
    let (dr, dc) = (r0 + head_row as u32, c0 + head_col as u32);
    if dr > r1 || dc > c1 {
        return None;
    }
    let num = (dr..=r1).any(|r| (dc..=c1).any(|c| matches!(s.get(r, c).map(|c| &c.v), Some(Val::Num(_)))));
    if !num {
        return None;
    }
    let by_col = r1 - dr >= c1 - dc;
    let mut series = Vec::new();
    if by_col {
        for c in dc..=c1 {
            series.push(Series { name: head_row.then(|| Rng::new(&name, r0, c, r0, c)), label: String::new(), cat: head_col.then(|| Rng::new(&name, dr, c0, r1, c0)), val: Rng::new(&name, dr, c, r1, c), color: None });
        }
    } else {
        for r in dr..=r1 {
            series.push(Series { name: head_col.then(|| Rng::new(&name, r, c0, r, c0)), label: String::new(), cat: head_row.then(|| Rng::new(&name, r0, dc, r0, c1)), val: Rng::new(&name, r, dc, r, c1), color: None });
        }
    }
    if kind == Kind::Pie {
        series.truncate(1);
    }
    // Sağa, verinin yanına; 480 × 288 px.
    let from = Anchor { c: c1 + 2, dx: 0, r: r0, dy: 0 };
    let to = shift_y(s, shift_x(s, from, 480.0), 288.0);
    Some(Chart { kind, title: None, series, from, to, part: None })
}

/// Seçim tek hücreyse çevresindeki dolu blok (Excel'in "geçerli bölge"si).
pub fn region(s: &Sheet, at: (u32, u32)) -> ((u32, u32), (u32, u32)) {
    let full = |r: u32, c: u32| s.get(r, c).is_some_and(|c| c.v != Val::Empty || c.f.is_some());
    let (mut r0, mut c0, mut r1, mut c1) = (at.0, at.1, at.0, at.1);
    loop {
        let mut grew = false;
        if r0 > 0 && (c0.saturating_sub(1)..=c1 + 1).any(|c| full(r0 - 1, c)) {
            r0 -= 1;
            grew = true;
        }
        if r1 < 1_048_575 && (c0.saturating_sub(1)..=c1 + 1).any(|c| full(r1 + 1, c)) {
            r1 += 1;
            grew = true;
        }
        if c0 > 0 && (r0..=r1).any(|r| full(r, c0 - 1)) {
            c0 -= 1;
            grew = true;
        }
        if c1 < 16_383 && (r0..=r1).any(|r| full(r, c1 + 1)) {
            c1 += 1;
            grew = true;
        }
        if !grew || r1 - r0 > 100_000 {
            break;
        }
    }
    ((r0, c0), (r1, c1))
}
