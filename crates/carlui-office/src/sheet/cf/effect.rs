//! Bu modül "kuralların bir hücredeki etkisini (renk, çubuk) hesaplayalım" sorununu
//! çözüyor.

use super::*;

/// Hücrenin görünümüne kuralların katkısı.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eff {
    pub fill: Option<u32>,
    pub color: Option<u32>,
    pub bold: bool,
    /// Veri çubuğu: (0..1 doluluk, renk).
    pub bar: Option<(f32, u32)>,
}

/// Kural başına önceden hesaplanan aralık bilgisi.
pub enum Stat {
    None,
    Avg(f64),
    /// İlk/son N için eşik.
    Cut(f64),
    /// En küçük, orta (yüzdelik 50), en büyük.
    Span(f64, f64, f64),
    /// Küçük harfli görünen değer → kaç kez geçtiği.
    Count(HashMap<String, u32>),
}

fn nums(book: &Book, sh: usize, rule: &Rule) -> Vec<f64> {
    let s = &book.sheets[sh];
    let mut v = Vec::new();
    for (a, b) in &rule.areas {
        for ((_, c), cell) in s.cells.range(*a..=*b) {
            if (a.1..=b.1).contains(c) {
                if let Val::Num(n) = cell.v {
                    v.push(n);
                }
            }
        }
    }
    v
}

fn texts(book: &Book, sh: usize, rule: &Rule) -> HashMap<String, u32> {
    let s = &book.sheets[sh];
    let mut m = HashMap::new();
    for (a, b) in &rule.areas {
        for ((r, c), cell) in s.cells.range(*a..=*b) {
            if (a.1..=b.1).contains(c) && cell.v != Val::Empty {
                *m.entry(book.display(sh, *r, *c).to_lowercase()).or_insert(0) += 1;
            }
        }
    }
    m
}

/// Görünür hücreler için bir kez: her kuralın aralık istatistiği.
pub fn prepare(book: &Book, sh: usize) -> Vec<Stat> {
    book.sheets[sh]
        .cf
        .iter()
        .map(|rule| match &rule.kind {
            Kind::Avg { .. } => {
                let v = nums(book, sh, rule);
                if v.is_empty() { Stat::None } else { Stat::Avg(v.iter().sum::<f64>() / v.len() as f64) }
            }
            Kind::Top { n, bottom, percent } => {
                let mut v = nums(book, sh, rule);
                if v.is_empty() {
                    return Stat::None;
                }
                v.sort_by(|a, b| if *bottom { a.total_cmp(b) } else { b.total_cmp(a) });
                let k = if *percent { ((v.len() as f64 * *n as f64 / 100.0).floor() as usize).max(1) } else { *n as usize };
                Stat::Cut(v[k.clamp(1, v.len()) - 1])
            }
            Kind::Scale(_) | Kind::Bar(_) => {
                let mut v = nums(book, sh, rule);
                if v.is_empty() {
                    return Stat::None;
                }
                v.sort_by(f64::total_cmp);
                let mid = if v.len() % 2 == 1 { v[v.len() / 2] } else { (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0 };
                Stat::Span(v[0], mid, v[v.len() - 1])
            }
            Kind::Dup(_) => Stat::Count(texts(book, sh, rule)),
            _ => Stat::None,
        })
        .collect()
}

fn mix(a: u32, b: u32, t: f64) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| {
        let x = ((a >> s) & 0xFF) as f64;
        let y = ((b >> s) & 0xFF) as f64;
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// (r, c) hücresine uyan kuralların birleşik etkisi; önce gelen kural baskındır.
pub fn effect(book: &Book, sh: usize, stats: &[Stat], r: u32, c: u32) -> Eff {
    let sheet = &book.sheets[sh];
    let mut e = Eff::default();
    let Some(cell) = sheet.get(r, c) else { return e };
    if cell.v == Val::Empty {
        return e;
    }
    let num = if let Val::Num(n) = cell.v { Some(n) } else { None };
    for (rule, st) in sheet.cf.iter().zip(stats) {
        if !rule.covers(r, c) {
            continue;
        }
        let hit = match (&rule.kind, st) {
            (Kind::Gt(x), _) => num.is_some_and(|n| n > *x),
            (Kind::Lt(x), _) => num.is_some_and(|n| n < *x),
            (Kind::Eq(x), _) => num.is_some_and(|n| (n - x).abs() < 1e-9),
            (Kind::Between(a, b), _) => num.is_some_and(|n| n >= a.min(*b) && n <= a.max(*b)),
            (Kind::Text(t), _) => !t.is_empty() && book.display(sh, r, c).to_lowercase().contains(&t.to_lowercase()),
            (Kind::Dup(unique), Stat::Count(m)) => {
                let k = book.display(sh, r, c).to_lowercase();
                (m.get(&k).copied().unwrap_or(0) > 1) != *unique
            }
            (Kind::Top { bottom, .. }, Stat::Cut(t)) => num.is_some_and(|n| if *bottom { n <= *t } else { n >= *t }),
            (Kind::Avg { below }, Stat::Avg(a)) => num.is_some_and(|n| if *below { n < *a } else { n > *a }),
            (Kind::Scale(cols), Stat::Span(lo, mid, hi)) => {
                if let (Some(n), None) = (num, e.fill) {
                    e.fill = Some(match cols.as_slice() {
                        [a, m, b] => {
                            if n <= *mid {
                                mix(*a, *m, if mid > lo { (n - lo) / (mid - lo) } else { 1.0 })
                            } else {
                                mix(*m, *b, if hi > mid { (n - mid) / (hi - mid) } else { 1.0 })
                            }
                        }
                        [a, b] => mix(*a, *b, if hi > lo { (n - lo) / (hi - lo) } else { 1.0 }),
                        _ => continue,
                    });
                }
                false
            }
            (Kind::Bar(col), Stat::Span(lo, _, hi)) => {
                if let (Some(n), None) = (num, e.bar) {
                    // Excel gibi: en küçük değer de kısa bir çubuk alır.
                    let t = if hi > lo { ((n - lo) / (hi - lo)) as f32 } else { 1.0 };
                    e.bar = Some((0.1 + 0.9 * t.clamp(0.0, 1.0), *col));
                }
                false
            }
            _ => false,
        };
        if hit {
            e.fill = e.fill.or(rule.fx.fill);
            e.color = e.color.or(rule.fx.color);
            e.bold |= rule.fx.bold;
        }
    }
    e
}
