//! Bu modül "yazılan metin sayı mı, tarih mi, yüzde mi" sorununu
//! çözüyor.

use super::*;

/// "Genel" biçimli sayı: en çok 10 anlamlı basamak, gereksiz sıfırlar yok.
pub fn general(n: f64) -> String {
    if !n.is_finite() {
        return "#NUM!".into();
    }
    let s = if n != 0.0 && (n.abs() >= 1e11 || n.abs() < 1e-9) {
        format!("{n:.5E}")
    } else {
        let digits = 10 - (n.abs().log10().floor() as i32 + 1).clamp(0, 10);
        let mut s = format!("{:.*}", digits.max(0) as usize, n);
        if s.contains('.') {
            s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        }
        if s == "-0" {
            s = "0".into();
        }
        s
    };
    if carlui_core::lang::is_tr() {
        s.replace('.', ",")
    } else {
        s
    }
}

/// Kullanıcının yazdığı metni değere çevirir: sayı, yüzde, tarih, mantıksal.
pub fn parse_input(s: &str) -> Val {
    let t = s.trim();
    if t.is_empty() {
        return Val::Empty;
    }
    let tr = carlui_core::lang::is_tr();
    let norm = |x: &str| -> Option<f64> {
        let x = x.replace(' ', "");
        let x = if tr {
            // 1.234,5 → 1234.5 ; "3.5" de kabul edilir.
            if x.contains(',') {
                x.replace('.', "").replace(',', ".")
            } else if x.matches('.').count() > 1 {
                x.replace('.', "")
            } else {
                x
            }
        } else {
            x.replace(',', "")
        };
        if x.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')) && x.chars().any(|c| c.is_ascii_digit()) {
            x.parse().ok()
        } else {
            None
        }
    };
    if let Some(n) = norm(t) {
        return Val::Num(n);
    }
    if let Some(p) = t.strip_suffix('%').or_else(|| t.strip_prefix('%')) {
        if let Some(n) = norm(p) {
            return Val::Num(n / 100.0);
        }
    }
    match t.to_uppercase().as_str() {
        "TRUE" | "DOĞRU" => return Val::Bool(true),
        "FALSE" | "YANLIŞ" => return Val::Bool(false),
        _ => {}
    }
    Val::Str(s.to_string())
}

/// Tarih girişi (gg.aa.yyyy) → seri gün.
pub fn parse_date(s: &str) -> Option<f64> {
    let p: Vec<&str> = s.trim().split(['.', '/', '-']).collect();
    if p.len() != 3 {
        return None;
    }
    let (a, b, c): (u32, u32, i64) = (p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?);
    let (d, m, y) = if p[0].len() == 4 { (c as u32, b, a as i64) } else { (a, b, if c < 100 { 2000 + c } else { c }) };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(numfmt::serial(y, m, d))
}
