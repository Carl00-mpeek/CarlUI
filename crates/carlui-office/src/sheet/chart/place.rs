//! Bu modül "grafik hücrelere bağlı dursun: köşesini kaydıralım, satır/sütun
//! eklenince ya da sayfa adı değişince izlesin" sorununu çözüyor.

use super::*;

// ---------------------------------------------------------------- konum (sayfa pikseli, yakınlaştırmasız)

fn col_w(s: &Sheet, c: u32) -> f64 {
    s.col_w.get(&c).map(|w| *w as f64 * 7.0 + 5.0).unwrap_or(64.0)
}

fn row_h(s: &Sheet, r: u32) -> f64 {
    s.row_h.get(&r).map(|h| *h as f64 * 4.0 / 3.0).unwrap_or(20.0).max(4.0)
}

/// Bağlantıyı yatayda `d` piksel kaydırır.
pub fn shift_x(s: &Sheet, a: Anchor, d: f64) -> Anchor {
    let (mut c, mut x) = (a.c, a.dx as f64 / EMU + d);
    while x < 0.0 && c > 0 {
        c -= 1;
        x += col_w(s, c);
    }
    while x >= col_w(s, c) && c < 16_383 {
        x -= col_w(s, c);
        c += 1;
    }
    Anchor { c, dx: (x.max(0.0) * EMU).round() as i64, ..a }
}

pub fn shift_y(s: &Sheet, a: Anchor, d: f64) -> Anchor {
    let (mut r, mut y) = (a.r, a.dy as f64 / EMU + d);
    while y < 0.0 && r > 0 {
        r -= 1;
        y += row_h(s, r);
    }
    while y >= row_h(s, r) && r < 1_048_575 {
        y -= row_h(s, r);
        r += 1;
    }
    Anchor { r, dy: (y.max(0.0) * EMU).round() as i64, ..a }
}

/// İki bağlantı arası genişlik / yükseklik (piksel).
pub(super) fn span(s: &Sheet, a: Anchor, b: Anchor) -> (f64, f64) {
    let mut w = (b.dx - a.dx) as f64 / EMU;
    if b.c >= a.c {
        w += (a.c..b.c.min(a.c + 20_000)).map(|c| col_w(s, c)).sum::<f64>();
    } else {
        w -= (b.c..a.c).map(|c| col_w(s, c)).sum::<f64>();
    }
    let mut h = (b.dy - a.dy) as f64 / EMU;
    if b.r >= a.r {
        h += (a.r..b.r.min(a.r + 20_000)).map(|r| row_h(s, r)).sum::<f64>();
    } else {
        h -= (b.r..a.r).map(|r| row_h(s, r)).sum::<f64>();
    }
    (w, h)
}

/// Satır / sütun ekleme-silme: bağlantılar ve bu sayfaya bakan aralıklar kayar.
pub fn shift(sheets: &mut [Sheet], here: usize, rows: bool, at: u32, n: i64) {
    let name = sheets[here].name.clone();
    let limit = if rows { 1_048_575 } else { 16_383 };
    for (i, s) in sheets.iter_mut().enumerate() {
        let mut changed = false;
        for ch in s.charts.iter_mut() {
            let before = ch.clone();
            if i == here {
                let (a, b) = if rows { (ch.from.r, ch.to.r) } else { (ch.from.c, ch.to.c) };
                let (a, b) = cf::shift_span(a, b, at, n, limit).unwrap_or((at.min(a), at.min(a)));
                if rows {
                    ch.from.r = a;
                    ch.to.r = b.max(a);
                } else {
                    ch.from.c = a;
                    ch.to.c = b.max(a);
                }
            }
            let mine = |r: &Rng| r.sheet.as_deref().map_or(i == here, |x| x.eq_ignore_ascii_case(&name));
            let fix = |r: &mut Rng| {
                if !mine(r) {
                    return;
                }
                let (a, b) = if rows { (r.r0, r.r1) } else { (r.c0, r.c1) };
                if let Some((a, b)) = cf::shift_span(a, b, at, n, limit) {
                    if rows {
                        (r.r0, r.r1) = (a, b);
                    } else {
                        (r.c0, r.c1) = (a, b);
                    }
                }
            };
            for se in ch.series.iter_mut() {
                fix(&mut se.val);
                if let Some(r) = se.name.as_mut() {
                    fix(r);
                }
                if let Some(r) = se.cat.as_mut() {
                    fix(r);
                }
            }
            changed |= *ch != before;
        }
        if changed {
            s.charts_dirty = true;
        }
    }
}

/// Sayfa adı değişince grafik aralıkları da yeni adı alır.
pub fn rename(sheets: &mut [Sheet], old: &str, new: &str) {
    for s in sheets.iter_mut() {
        let mut changed = false;
        for ch in s.charts.iter_mut() {
            for se in ch.series.iter_mut() {
                for r in [Some(&mut se.val), se.name.as_mut(), se.cat.as_mut()].into_iter().flatten() {
                    if r.sheet.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(old)) {
                        r.sheet = Some(new.to_string());
                        changed = true;
                    }
                }
            }
        }
        if changed {
            s.charts_dirty = true;
        }
    }
}
