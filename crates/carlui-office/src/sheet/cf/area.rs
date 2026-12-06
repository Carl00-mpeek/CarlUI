//! Bu modül "kuralın uygulandığı alanları okuyalım, keselim, satır eklenince kaydıralım" sorununu
//! çözüyor.

use super::*;

// ---------------------------------------------------------------- aralıklar

pub fn parse_sqref(s: &str) -> Vec<Area> {
    s.split_whitespace()
        .filter_map(|part| {
            let (a, b) = part.split_once(':').unwrap_or((part, part));
            let a = formula::parse_ref(a)?;
            let b = formula::parse_ref(b)?;
            Some(((a.1.min(b.1), a.0.min(b.0)), (a.1.max(b.1), a.0.max(b.0))))
        })
        .collect()
}

pub(super) fn cell_name(r: u32, c: u32) -> String {
    format!("{}{}", formula::col_name(c), r + 1)
}

pub fn sqref(areas: &[Area]) -> String {
    areas
        .iter()
        .map(|(a, b)| if a == b { cell_name(a.0, a.1) } else { format!("{}:{}", cell_name(a.0, a.1), cell_name(b.0, b.1)) })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `a`dan `cut` çıkarılınca kalan dikdörtgenler.
pub fn subtract(a: Area, cut: Area) -> Vec<Area> {
    let ((r0, c0), (r1, c1)) = a;
    let ((s0, d0), (s1, d1)) = cut;
    if s0 > r1 || s1 < r0 || d0 > c1 || d1 < c0 {
        return vec![a];
    }
    let mut out = Vec::new();
    if s0 > r0 {
        out.push(((r0, c0), (s0 - 1, c1)));
    }
    if s1 < r1 {
        out.push(((s1 + 1, c0), (r1, c1)));
    }
    let (m0, m1) = (r0.max(s0), r1.min(s1));
    if d0 > c0 {
        out.push(((m0, c0), (m1, d0 - 1)));
    }
    if d1 < c1 {
        out.push(((m0, d1 + 1), (m1, c1)));
    }
    out
}

/// Satır/sütun ekleme-silmede bir eksenin [lo, hi] aralığı; tümü silindiyse None.
pub fn shift_span(lo: u32, hi: u32, at: u32, n: i64, limit: u32) -> Option<(u32, u32)> {
    let (lo, hi, at, lim) = (lo as i64, hi as i64, at as i64, limit as i64);
    if n >= 0 {
        let f = |v: i64| if v >= at { (v + n).min(lim) } else { v };
        return Some((f(lo) as u32, f(hi) as u32));
    }
    let end = at - n;
    if lo >= at && hi < end {
        return None;
    }
    let f = |v: i64, top: bool| {
        if v >= end {
            v + n
        } else if v >= at {
            if top { at } else { at - 1 }
        } else {
            v
        }
    };
    Some((f(lo, true) as u32, f(hi, false) as u32))
}

pub fn shift(rules: &mut Vec<Rule>, rows: bool, at: u32, n: i64) {
    let limit = if rows { 1_048_575 } else { 16_383 };
    for rule in rules.iter_mut() {
        rule.areas = rule
            .areas
            .iter()
            .filter_map(|&((r0, c0), (r1, c1))| {
                if rows {
                    shift_span(r0, r1, at, n, limit).map(|(a, b)| ((a, c0), (b, c1)))
                } else {
                    shift_span(c0, c1, at, n, limit).map(|(a, b)| ((r0, a), (r1, b)))
                }
            })
            .collect();
    }
    rules.retain(|r| !r.areas.is_empty());
}
