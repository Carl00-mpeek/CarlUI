//! Bu modül "hücre taşınınca, satır eklenince ya da sayfa adı değişince formüldeki başvuruları yeniden yazalım" sorununu
//! çözüyor.

use super::*;

pub(super) fn join(toks: &[Tok]) -> String {
    let mut s = String::new();
    for (i, t) in toks.iter().enumerate() {
        // Yan yana iki başvuru kesişimdir (`A1:B2 B1:B9`): aradaki boşluk korunur.
        if i > 0 && matches!(t, Tok::Ident(_) | Tok::Quoted(_) | Tok::Num(..)) && matches!(toks[i - 1], Tok::Ident(_) | Tok::RParen | Tok::Num(..)) {
            s.push(' ');
        }
        match t {
            Tok::Num(_, raw) => s.push_str(raw),
            Tok::Str(x) => {
                s.push('"');
                s.push_str(&x.replace('"', "\"\""));
                s.push('"');
            }
            Tok::Ident(x) | Tok::Err(x) | Tok::Op(x) => s.push_str(x),
            Tok::Quoted(x) => s.push_str(&quote_sheet(x)),
            Tok::LParen => s.push('('),
            Tok::RParen => s.push(')'),
            Tok::Sep => s.push(','),
            Tok::Colon => s.push(':'),
            Tok::Bang => s.push('!'),
        }
    }
    s
}

/// Başvuru listesindeki bölgeler: `S!$A$1:$B$2,S!$1:$3`. Başvuru olmayan parça varsa boş.
pub fn areas(src: &str) -> Vec<crate::sheet::names::Area> {
    let Ok(t) = tokenize(src) else { return Vec::new() };
    let mut out = Vec::new();
    for part in t.split(|x| *x == Tok::Sep) {
        match parse(&join(part)) {
            Ok(Expr::Ref(_, r, c)) => out.push(((r, c), (r, c))),
            Ok(Expr::Range(_, a, b)) => out.push(((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)))),
            _ => return Vec::new(),
        }
    }
    out
}

/// Tüm satır / sütun aralığının ucu (`$3`, `B`): (satır mı, dizin, sabit mi).
fn line_end(t: &Tok) -> Option<(bool, u32, bool)> {
    let s = match t {
        Tok::Ident(s) | Tok::Num(_, s) => s.as_str(),
        _ => return None,
    };
    let (abs, body) = s.strip_prefix('$').map_or((false, s), |b| (true, b));
    if let Ok(n) = body.parse::<u32>() {
        return (1..=1_048_576).contains(&n).then(|| (true, n - 1, abs));
    }
    col_from(body).filter(|c| body.len() <= 3 && *c < 16_384).map(|c| (false, c, abs))
}

fn line_tok(rows: bool, v: i64, abs: bool) -> Tok {
    let d = if abs { "$" } else { "" };
    Tok::Ident(match v {
        ..0 => "#REF!".into(),
        _ if rows => format!("{d}{}", v + 1),
        _ => format!("{d}{}", col_name(v as u32)),
    })
}

/// `i`'de başlayan tüm satır / sütun aralığı (`1:3`, `$A:$C`): (satır mı, ilk, son).
fn line_range(t: &[Tok], i: usize) -> Option<(bool, (u32, bool), (u32, bool))> {
    if t.get(i + 1) != Some(&Tok::Colon) || (i > 0 && t[i - 1] == Tok::Colon) {
        return None;
    }
    let ((ra, a, aa), (rb, b, ab)) = (line_end(&t[i])?, line_end(t.get(i + 2)?)?);
    (ra == rb).then_some((ra, (a, aa), (b, ab)))
}

/// Paylaşılan formülü başka hücreye taşır: göreli başvurular (dr, dc) kayar.
pub fn shift(src: &str, dr: i64, dc: i64) -> String {
    let Ok(mut t) = tokenize(src) else { return src.to_string() };
    for i in 0..t.len() {
        if let Some((rows, a, b)) = line_range(&t, i) {
            let d = if rows { dr } else { dc };
            let to = |(v, abs): (u32, bool)| line_tok(rows, if abs { v as i64 } else { v as i64 + d }, abs);
            t[i] = to(a);
            t[i + 2] = to(b);
            continue;
        }
        let is_call = matches!(t.get(i + 1), Some(Tok::LParen | Tok::Bang));
        if let Tok::Ident(id) = &t[i] {
            if is_call {
                continue;
            }
            if let Some((c, r, ca, ra)) = parse_ref(id) {
                let nc = if ca { c as i64 } else { c as i64 + dc };
                let nr = if ra { r as i64 } else { r as i64 + dr };
                let s = if nc < 0 || nr < 0 {
                    "#REF!".to_string()
                } else {
                    format!("{}{}{}{}", if ca { "$" } else { "" }, col_name(nc as u32), if ra { "$" } else { "" }, nr + 1)
                };
                t[i] = Tok::Ident(s);
            }
        }
    }
    join(&t)
}

/// `from`daki formülü devrik kopyada `to`ya taşır: göreli başvurunun satır ve
/// sütun uzaklığı yer değiştirir; `$`lı olanlar aynı hücreyi göstermeye devam eder.
pub fn transpose(src: &str, from: (u32, u32), to: (u32, u32)) -> String {
    let Ok(mut t) = tokenize(src) else { return src.to_string() };
    let mut i = 0;
    while i < t.len() {
        if let Some((rows, a, b)) = line_range(&t, i) {
            t[i] = line_tok(rows, a.0 as i64, true);
            t[i + 2] = line_tok(rows, b.0 as i64, true);
            i += 3;
            continue;
        }
        if let (Tok::Ident(id), false) = (&t[i], matches!(t.get(i + 1), Some(Tok::LParen | Tok::Bang))) {
            if let Some((c, r, ca, ra)) = parse_ref(id) {
                let nr = to.0 as i64 + c as i64 - from.1 as i64;
                let nc = to.1 as i64 + r as i64 - from.0 as i64;
                t[i] = match (ca || ra, nr >= 0 && (0..16_384).contains(&nc)) {
                    (true, _) => Tok::Ident(format!("${}${}", col_name(c), r + 1)),
                    (_, true) => Tok::Ident(cell_name(nr as u32, nc as u32)),
                    _ => Tok::Err("#REF!".into()),
                };
            }
        }
        i += 1;
    }
    join(&t)
}

/// Formüldeki hücre başvurularını sabitler: `A1:B2` → `$A$1:$B$2`.
pub fn absolute(src: &str) -> String {
    let Ok(mut t) = tokenize(src) else { return src.to_string() };
    for i in 0..t.len() {
        if let (Tok::Ident(id), false) = (&t[i], matches!(t.get(i + 1), Some(Tok::LParen | Tok::Bang))) {
            if let Some((c, r, _, _)) = parse_ref(id) {
                t[i] = Tok::Ident(format!("${}${}", col_name(c), r + 1));
            }
        }
    }
    join(&t)
}

/// Sayfa adı değişince (`new` = Some) ya da sayfa silinince (`None`) o sayfaya
/// adla verilen başvuruları düzeltir; silinen sayfaya başvuru `#REF!` olur.
pub fn rename_refs(src: &str, old: &str, new: Option<&str>) -> String {
    let Ok(t) = tokenize(src) else { return src.to_string() };
    let mut out = Vec::with_capacity(t.len());
    let mut i = 0;
    while i < t.len() {
        let hit = matches!(&t[i], Tok::Ident(s) | Tok::Quoted(s) if s.eq_ignore_ascii_case(old)) && t.get(i + 1) == Some(&Tok::Bang);
        if !hit {
            out.push(t[i].clone());
            i += 1;
            continue;
        }
        match new {
            Some(n) => {
                out.push(Tok::Quoted(n.to_string()));
                i += 1;
            }
            None => {
                // Sayfa!A1 ya da Sayfa!A1:B2 → #REF!
                i += 3;
                if t.get(i) == Some(&Tok::Colon) && matches!(t.get(i + 1), Some(Tok::Ident(_) | Tok::Num(..))) {
                    i += 2;
                }
                out.push(Tok::Err("#REF!".into()));
            }
        }
    }
    join(&out)
}

/// Satır/sütun eklenince ya da silinince formüldeki başvuruları düzeltir.
/// `rows`: satır mı sütun mu; `at`: ilk etkilenen dizin; `n` > 0 ekler,
/// < 0 `at..at+|n|` aralığını siler. Yalnızca `target(sayfa)` doğru olan
/// başvurular değişir (sayfasız başvuru için `None` gelir). Silinen tek hücreye
/// başvuru `#REF!` olur; aralıklar daralır, tamamen silinmişse `#REF!`.
/// Excel'deki gibi `$` sabitleri de kayar.
pub fn restructure(src: &str, target: impl Fn(Option<&str>) -> bool, rows: bool, at: u32, n: i64) -> String {
    let Ok(mut t) = tokenize(src) else { return src.to_string() };
    let del = if n < 0 { Some((at as i64, at as i64 - n)) } else { None };
    // Dizini yeni yerine taşır; silinen bölgedeyse None.
    let moved = |v: u32| -> Option<i64> {
        let v = v as i64;
        match del {
            None => Some(if v >= at as i64 { (v + n).min(if rows { 1_048_575 } else { 16_383 }) } else { v }),
            Some((a, b)) if v >= b => Some(v - (b - a)),
            Some((a, _)) if v >= a => None,
            _ => Some(v),
        }
    };
    // Aralığın silinmeden kalan ilk ve son dizini (uç silindiyse bölgenin hemen dışı).
    let span = |lo: u32, hi: u32| -> Option<(i64, i64)> {
        let first = moved(lo).or_else(|| del.and_then(|(_, b)| if b as u32 <= hi { moved(b as u32) } else { None }))?;
        let last = moved(hi).or_else(|| del.and_then(|(a, _)| if a > lo as i64 { moved(a as u32 - 1) } else { None }))?;
        (first <= last).then_some((first, last))
    };
    let sheet_at = |t: &[Tok], i: usize| -> Option<String> {
        if i >= 2 && t[i - 1] == Tok::Bang {
            match &t[i - 2] {
                Tok::Ident(s) | Tok::Quoted(s) => return Some(s.clone()),
                _ => {}
            }
        }
        None
    };
    let fmt = |c: i64, r: i64, ca: bool, ra: bool| format!("{}{}{}{}", if ca { "$" } else { "" }, col_name(c as u32), if ra { "$" } else { "" }, r + 1);
    let mut i = 0;
    while i < t.len() {
        if let Some((r, a, b)) = line_range(&t, i) {
            if r == rows && target(sheet_at(&t, i).as_deref()) {
                let (lo, hi) = if a.0 <= b.0 { (a, b) } else { (b, a) };
                let Some((f, l)) = span(lo.0, hi.0) else {
                    t.splice(i..i + 3, [Tok::Err("#REF!".into())]);
                    i += 1;
                    continue;
                };
                t[i] = line_tok(rows, f, lo.1);
                t[i + 2] = line_tok(rows, l, hi.1);
            }
            i += 3;
            continue;
        }
        let is_ref = |x: &Tok| matches!(x, Tok::Ident(id) if parse_ref(id).is_some());
        // "S2!A1" içindeki S2 sayfa adıdır, başvuru değil.
        if !is_ref(&t[i]) || matches!(t.get(i + 1), Some(Tok::LParen | Tok::Bang)) {
            i += 1;
            continue;
        }
        let sheet = sheet_at(&t, i);
        if !target(sheet.as_deref()) {
            i += if t.get(i + 1) == Some(&Tok::Colon) && t.get(i + 2).is_some_and(is_ref) { 3 } else { 1 };
            continue;
        }
        let Tok::Ident(id) = &t[i] else { unreachable!() };
        let (c, r, ca, ra) = parse_ref(id).unwrap();
        let range_end = if t.get(i + 1) == Some(&Tok::Colon) { t.get(i + 2).filter(|x| is_ref(x)).cloned() } else { None };
        if let Some(Tok::Ident(id2)) = range_end {
            let (c2, r2, ca2, ra2) = parse_ref(&id2).unwrap();
            let (a, b) = if rows { (r, r2) } else { (c, c2) };
            match span(a.min(b), a.max(b)) {
                Some((f, l)) => {
                    let (s1, s2) = if rows { (fmt(c as i64, f, ca, ra), fmt(c2 as i64, l, ca2, ra2)) } else { (fmt(f, r as i64, ca, ra), fmt(l, r2 as i64, ca2, ra2)) };
                    t[i] = Tok::Ident(s1);
                    t[i + 2] = Tok::Ident(s2);
                }
                None => {
                    t.splice(i..i + 3, [Tok::Err("#REF!".into())]);
                    i += 1;
                    continue;
                }
            }
            i += 3;
            continue;
        }
        let v = if rows { r } else { c };
        t[i] = match moved(v) {
            Some(nv) if rows => Tok::Ident(fmt(c as i64, nv, ca, ra)),
            Some(nv) => Tok::Ident(fmt(nv, r as i64, ca, ra)),
            None => Tok::Err("#REF!".into()),
        };
        i += 1;
    }
    join(&t)
}
