//! Bu modül "ayrıştırılmış formülü hesaplayalım" sorununu çözüyor: işleçler,
//! başvurular ve desteklenen işlevler (TOPLA, EĞER, DÜŞEYARA…) burada.

use super::{formula::Expr, Val};

/// Değerlendirme bağlamı: başvurulan hücrelerin değerleri.
pub trait Ctx {
    fn get(&mut self, sheet: Option<&str>, r: u32, c: u32) -> Val;
    /// Aralığın dolu hücreleri (boşları atlamak hız kazandırır).
    fn range(&mut self, sheet: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Val>;
    /// Aralığın tam boyutu (ETOPLA ölçüt/toplam eşlemesi için) satır satır.
    fn grid(&mut self, sheet: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Vec<Val>>;
}

pub const UNSUPPORTED: &str = "#NAME?";

fn num(v: &Val) -> Result<f64, Val> {
    match v {
        Val::Num(n) => Ok(*n),
        Val::Bool(b) => Ok(*b as i32 as f64),
        Val::Empty => Ok(0.0),
        Val::Str(s) => s.trim().replace(',', ".").parse().map_err(|_| Val::Err("#VALUE!".into())),
        Val::Err(e) => Err(Val::Err(e.clone())),
    }
}

fn text(v: &Val) -> String {
    match v {
        Val::Num(n) => super::general(*n),
        Val::Str(s) => s.clone(),
        Val::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Val::Empty => String::new(),
        Val::Err(e) => e.clone(),
    }
}

fn truthy(v: &Val) -> Result<bool, Val> {
    match v {
        Val::Bool(b) => Ok(*b),
        Val::Str(s) if s.eq_ignore_ascii_case("true") => Ok(true),
        Val::Str(s) if s.eq_ignore_ascii_case("false") => Ok(false),
        Val::Str(_) => Err(Val::Err("#VALUE!".into())),
        other => num(other).map(|n| n != 0.0),
    }
}

/// İşlev bağımsız değişkenini düz değer listesine açar (aralıklar dahil).
fn flat(e: &Expr, ctx: &mut dyn Ctx) -> Vec<(Val, bool)> {
    match e {
        Expr::Range(s, a, b) => ctx.range(s.as_deref(), *a, *b).into_iter().map(|v| (v, true)).collect(),
        Expr::Ref(s, r, c) => vec![(ctx.get(s.as_deref(), *r, *c), true)],
        other => vec![(eval(other, ctx), false)],
    }
}

fn round_to(n: f64, d: i32, mode: i8) -> f64 {
    let m = 10f64.powi(d);
    let x = n * m;
    let r = match mode {
        0 => (x.abs() + 1e-9).round() * x.signum(),
        1 => x.abs().ceil() * x.signum(),
        _ => x.abs().floor() * x.signum(),
    };
    r / m
}

fn criteria(c: &Val) -> impl Fn(&Val) -> bool {
    let s = text(c);
    let (op, rest) = ["<=", ">=", "<>", "<", ">", "="].iter().find_map(|o| s.strip_prefix(o).map(|r| (*o, r.to_string()))).unwrap_or(("=", s.clone()));
    let target_num = rest.trim().replace(',', ".").parse::<f64>().ok();
    let rest_l = rest.to_lowercase();
    move |v: &Val| {
        let vn = match v {
            Val::Num(n) => Some(*n),
            _ => None,
        };
        match (target_num, vn) {
            (Some(t), Some(n)) => match op {
                "<=" => n <= t,
                ">=" => n >= t,
                "<>" => n != t,
                "<" => n < t,
                ">" => n > t,
                _ => n == t,
            },
            _ => {
                let vs = text(v).to_lowercase();
                match op {
                    "<>" => vs != rest_l,
                    "=" => {
                        if rest_l.contains('*') {
                            let parts: Vec<&str> = rest_l.split('*').collect();
                            vs.starts_with(parts[0]) && vs.ends_with(parts[parts.len() - 1])
                        } else {
                            vs == rest_l
                        }
                    }
                    _ => false,
                }
            }
        }
    }
}

fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Val {
    let nums = |ctx: &mut dyn Ctx| -> Result<Vec<f64>, Val> {
        let mut v = Vec::new();
        for a in args {
            for (x, from_ref) in flat(a, ctx) {
                match x {
                    Val::Num(n) => v.push(n),
                    Val::Err(e) => return Err(Val::Err(e)),
                    Val::Bool(b) if !from_ref => v.push(b as i32 as f64),
                    Val::Str(s) if !from_ref => v.push(num(&Val::Str(s))?),
                    _ => {}
                }
            }
        }
        Ok(v)
    };
    let arg = |i: usize, ctx: &mut dyn Ctx| args.get(i).map(|e| eval(e, ctx)).unwrap_or(Val::Empty);
    let r: Result<Val, Val> = (|| match name {
        "SUM" => Ok(Val::Num(nums(ctx)?.iter().sum())),
        "PRODUCT" => Ok(Val::Num(nums(ctx)?.iter().product())),
        "AVERAGE" => {
            let v = nums(ctx)?;
            if v.is_empty() {
                Err(Val::Err("#DIV/0!".into()))
            } else {
                Ok(Val::Num(v.iter().sum::<f64>() / v.len() as f64))
            }
        }
        "MEDIAN" => {
            let mut v = nums(ctx)?;
            if v.is_empty() {
                return Err(Val::Err("#NUM!".into()));
            }
            v.sort_by(|a, b| a.total_cmp(b));
            let m = v.len() / 2;
            Ok(Val::Num(if v.len() % 2 == 0 { (v[m - 1] + v[m]) / 2.0 } else { v[m] }))
        }
        "MIN" => Ok(Val::Num(nums(ctx)?.into_iter().reduce(f64::min).unwrap_or(0.0))),
        "MAX" => Ok(Val::Num(nums(ctx)?.into_iter().reduce(f64::max).unwrap_or(0.0))),
        "COUNT" => Ok(Val::Num(args.iter().flat_map(|a| flat(a, ctx)).filter(|(v, _)| matches!(v, Val::Num(_))).count() as f64)),
        "COUNTA" => Ok(Val::Num(args.iter().flat_map(|a| flat(a, ctx)).filter(|(v, _)| !matches!(v, Val::Empty)).count() as f64)),
        "COUNTBLANK" => {
            let mut n = 0;
            for a in args {
                if let Expr::Range(s, x, y) = a {
                    n += ctx.grid(s.as_deref(), *x, *y).iter().flatten().filter(|v| matches!(v, Val::Empty) || matches!(v, Val::Str(s) if s.is_empty())).count();
                }
            }
            Ok(Val::Num(n as f64))
        }
        "IF" => {
            let c = truthy(&arg(0, ctx))?;
            Ok(if c {
                if args.len() > 1 {
                    arg(1, ctx)
                } else {
                    Val::Bool(true)
                }
            } else if args.len() > 2 {
                arg(2, ctx)
            } else {
                Val::Bool(false)
            })
        }
        "IFERROR" => {
            let v = arg(0, ctx);
            Ok(if matches!(v, Val::Err(_)) { arg(1, ctx) } else { v })
        }
        "AND" | "OR" => {
            let mut acc = name == "AND";
            for a in args {
                for (v, _) in flat(a, ctx) {
                    if matches!(v, Val::Empty) {
                        continue;
                    }
                    let b = truthy(&v)?;
                    acc = if name == "AND" { acc && b } else { acc || b };
                }
            }
            Ok(Val::Bool(acc))
        }
        "NOT" => Ok(Val::Bool(!truthy(&arg(0, ctx))?)),
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
            let n = num(&arg(0, ctx))?;
            let d = num(&arg(1, ctx))? as i32;
            Ok(Val::Num(round_to(n, d, if name == "ROUND" { 0 } else if name == "ROUNDUP" { 1 } else { 2 })))
        }
        "ABS" => Ok(Val::Num(num(&arg(0, ctx))?.abs())),
        "INT" => Ok(Val::Num(num(&arg(0, ctx))?.floor())),
        "SQRT" => {
            let n = num(&arg(0, ctx))?;
            if n < 0.0 {
                Err(Val::Err("#NUM!".into()))
            } else {
                Ok(Val::Num(n.sqrt()))
            }
        }
        "POWER" => Ok(Val::Num(num(&arg(0, ctx))?.powf(num(&arg(1, ctx))?))),
        "MOD" => {
            let (a, b) = (num(&arg(0, ctx))?, num(&arg(1, ctx))?);
            if b == 0.0 {
                Err(Val::Err("#DIV/0!".into()))
            } else {
                Ok(Val::Num(a - b * (a / b).floor()))
            }
        }
        "CONCAT" | "CONCATENATE" => Ok(Val::Str(args.iter().flat_map(|a| flat(a, ctx)).map(|(v, _)| text(&v)).collect())),
        "LEN" => Ok(Val::Num(text(&arg(0, ctx)).chars().count() as f64)),
        "UPPER" => Ok(Val::Str(text(&arg(0, ctx)).replace('i', "İ").to_uppercase())),
        "LOWER" => Ok(Val::Str(text(&arg(0, ctx)).replace('I', "ı").to_lowercase())),
        "TRIM" => Ok(Val::Str(text(&arg(0, ctx)).split_whitespace().collect::<Vec<_>>().join(" "))),
        "LEFT" | "RIGHT" => {
            let s = text(&arg(0, ctx));
            let n = if args.len() > 1 { num(&arg(1, ctx))?.max(0.0) as usize } else { 1 };
            let v: Vec<char> = s.chars().collect();
            let n = n.min(v.len());
            Ok(Val::Str(if name == "LEFT" { v[..n].iter().collect() } else { v[v.len() - n..].iter().collect() }))
        }
        "MID" => {
            let v: Vec<char> = text(&arg(0, ctx)).chars().collect();
            let st = (num(&arg(1, ctx))?.max(1.0) as usize - 1).min(v.len());
            let n = (num(&arg(2, ctx))?.max(0.0) as usize).min(v.len() - st);
            Ok(Val::Str(v[st..st + n].iter().collect()))
        }
        "VALUE" => Ok(Val::Num(num(&Val::Str(text(&arg(0, ctx))))?)),
        "SUMIF" | "COUNTIF" => {
            let (Some(Expr::Range(s, a, b)), Some(c)) = (args.first(), args.get(1)) else { return Err(Val::Err("#VALUE!".into())) };
            let crit = criteria(&eval(c, ctx));
            let test = ctx.grid(s.as_deref(), *a, *b);
            let sums = match args.get(2) {
                Some(Expr::Range(s2, a2, _)) => {
                    let h = (b.0 - a.0, b.1 - a.1);
                    ctx.grid(s2.as_deref(), *a2, (a2.0 + h.0, a2.1 + h.1))
                }
                _ => test.clone(),
            };
            let mut total = 0.0;
            let mut count = 0;
            for (ri, row) in test.iter().enumerate() {
                for (ci, v) in row.iter().enumerate() {
                    if crit(v) {
                        count += 1;
                        if let Some(Val::Num(n)) = sums.get(ri).and_then(|r| r.get(ci)) {
                            total += n;
                        }
                    }
                }
            }
            Ok(Val::Num(if name == "SUMIF" { total } else { count as f64 }))
        }
        "SUMIFS" | "COUNTIFS" | "AVERAGEIFS" | "AVERAGEIF" => {
            // (ölçüt aralığı, ölçüt) çiftleri; SUMIFS/AVERAGEIFS'te ilk bağımsız değişken toplanan aralık.
            let (target, pairs): (Option<&Expr>, Vec<(&Expr, &Expr)>) = match name {
                "COUNTIFS" => (None, args.chunks(2).filter(|c| c.len() == 2).map(|c| (&c[0], &c[1])).collect()),
                "AVERAGEIF" => (args.get(2).or(args.first()), args.first().zip(args.get(1)).into_iter().collect()),
                _ => (args.first(), args[1.min(args.len())..].chunks(2).filter(|c| c.len() == 2).map(|c| (&c[0], &c[1])).collect()),
            };
            if pairs.is_empty() {
                return Err(Val::Err("#VALUE!".into()));
            }
            let Some(Expr::Range(_, a0, b0)) = pairs.first().map(|p| p.0) else { return Err(Val::Err("#VALUE!".into())) };
            let h = (b0.0.abs_diff(a0.0), b0.1.abs_diff(a0.1));
            let corner = |e: &Expr| match e {
                Expr::Range(s, a, b) => Some((s.clone(), (a.0.min(b.0), a.1.min(b.1)))),
                Expr::Ref(s, r, c) => Some((s.clone(), (*r, *c))),
                _ => None,
            };
            let span = |ctx: &mut dyn Ctx, e: &Expr| -> Result<Vec<Vec<Val>>, Val> {
                let (s, a) = corner(e).ok_or(Val::Err("#VALUE!".into()))?;
                Ok(ctx.grid(s.as_deref(), a, (a.0 + h.0, a.1 + h.1)))
            };
            let mut ok: Vec<Vec<bool>> = vec![vec![true; h.1 as usize + 1]; h.0 as usize + 1];
            for (rng, c) in &pairs {
                let crit = criteria(&eval(c, ctx));
                let g = span(ctx, rng)?;
                for (ri, row) in ok.iter_mut().enumerate() {
                    for (ci, o) in row.iter_mut().enumerate() {
                        // Kırpılmış (veri dışı) hücreler boş sayılır.
                        let v = g.get(ri).and_then(|r| r.get(ci)).cloned().unwrap_or(Val::Empty);
                        *o = *o && crit(&v);
                    }
                }
            }
            let vals = match target {
                Some(t) => span(ctx, t)?,
                None => Vec::new(),
            };
            let (mut total, mut count, mut nums_n) = (0.0, 0usize, 0usize);
            for (ri, row) in ok.iter().enumerate() {
                for (ci, o) in row.iter().enumerate() {
                    if *o {
                        count += 1;
                        if let Some(Val::Num(n)) = vals.get(ri).and_then(|r| r.get(ci)) {
                            total += n;
                            nums_n += 1;
                        }
                    }
                }
            }
            match name {
                "COUNTIFS" => Ok(Val::Num(count as f64)),
                "SUMIFS" => Ok(Val::Num(total)),
                _ if nums_n == 0 => Err(Val::Err("#DIV/0!".into())),
                _ => Ok(Val::Num(total / nums_n as f64)),
            }
        }
        "VLOOKUP" | "HLOOKUP" => {
            let key = arg(0, ctx);
            let Some(Expr::Range(s, a, b)) = args.get(1) else { return Err(Val::Err("#VALUE!".into())) };
            let n = num(&arg(2, ctx))? as usize;
            let approx = args.len() < 4 || truthy(&arg(3, ctx))?;
            let g = ctx.grid(s.as_deref(), *a, *b);
            let vert = name == "VLOOKUP";
            let (lines, width) = if vert { (g.len(), b.1.abs_diff(a.1) as usize + 1) } else { (g.first().map_or(0, |r| r.len()), b.0.abs_diff(a.0) as usize + 1) };
            if n < 1 || n > width {
                return Err(Val::Err("#REF!".into()));
            }
            let at = |i: usize, j: usize| -> Val { if vert { g.get(i).and_then(|r| r.get(j)) } else { g.get(j).and_then(|r| r.get(i)) }.cloned().unwrap_or(Val::Empty) };
            let keys: Vec<Val> = (0..lines).map(|i| at(i, 0)).collect();
            let hit = find(&key, &keys, if approx { 1 } else { 0 }).ok_or(Val::Err("#N/A".into()))?;
            Ok(at(hit, n - 1))
        }
        "MATCH" => {
            let key = arg(0, ctx);
            let Some(Expr::Range(s, a, b)) = args.get(1) else { return Err(Val::Err("#N/A".into())) };
            // f64::signum(0.0) 1 verir; 0 tam eşleşme demek.
            let mode = if args.len() > 2 { num(&arg(2, ctx))?.partial_cmp(&0.0).map_or(0, |o| o as i8) } else { 1 };
            let list: Vec<Val> = ctx.grid(s.as_deref(), *a, *b).into_iter().flatten().collect();
            find(&key, &list, mode).map(|i| Val::Num(i as f64 + 1.0)).ok_or(Val::Err("#N/A".into()))
        }
        "XLOOKUP" => {
            let key = arg(0, ctx);
            let (Some(Expr::Range(s1, a1, b1)), Some(Expr::Range(s2, a2, b2))) = (args.get(1), args.get(2)) else { return Err(Val::Err("#VALUE!".into())) };
            let mode = if args.len() > 4 { num(&arg(4, ctx))? as i8 } else { 0 };
            let list: Vec<Val> = ctx.grid(s1.as_deref(), *a1, *b1).into_iter().flatten().collect();
            // 0 tam, -1 tam ya da bir küçük, 1 tam ya da bir büyük (sırasız da çalışır).
            let hit = match mode {
                -1 | 1 => {
                    let mut best: Option<usize> = None;
                    for (i, v) in list.iter().enumerate() {
                        let o = cmp(v, &key);
                        if o == std::cmp::Ordering::Equal {
                            best = Some(i);
                            break;
                        }
                        let fits = if mode == -1 { o.is_lt() } else { o.is_gt() };
                        if fits && !matches!(v, Val::Empty) && best.is_none_or(|b| if mode == -1 { cmp(v, &list[b]).is_gt() } else { cmp(v, &list[b]).is_lt() }) {
                            best = Some(i);
                        }
                    }
                    best
                }
                _ => find(&key, &list, 0),
            };
            match hit {
                Some(i) => {
                    let (r0, c0) = (a2.0.min(b2.0), a2.1.min(b2.1));
                    let (r, c) = if a1.0 == b1.0 { (r0, c0 + i as u32) } else { (r0 + i as u32, c0) };
                    Ok(match ctx.get(s2.as_deref(), r, c) {
                        Val::Empty => Val::Num(0.0),
                        v => v,
                    })
                }
                None if args.len() > 3 => Ok(arg(3, ctx)),
                None => Err(Val::Err("#N/A".into())),
            }
        }
        "INDEX" => {
            let Some(Expr::Range(s, a, b)) = args.first() else { return if args.len() == 1 { Ok(arg(0, ctx)) } else { Err(Val::Err("#REF!".into())) } };
            let (r0, c0, h, w) = (a.0.min(b.0), a.1.min(b.1), a.0.abs_diff(b.0) + 1, a.1.abs_diff(b.1) + 1);
            let i = num(&arg(1, ctx))? as u32;
            let j = if args.len() > 2 { num(&arg(2, ctx))? as u32 } else { 0 };
            // Tek satırlık aralıkta ikinci bağımsız değişken sütundur.
            let (i, j) = if h == 1 && args.len() == 2 { (1, i) } else { (i, j.max(1)) };
            if i < 1 || j < 1 || i > h || j > w {
                return Err(Val::Err("#REF!".into()));
            }
            Ok(match ctx.get(s.as_deref(), r0 + i - 1, c0 + j - 1) {
                Val::Empty => Val::Num(0.0),
                v => v,
            })
        }
        "SUMPRODUCT" => {
            let mut grids = Vec::new();
            for e in args {
                let Expr::Range(s, a, b) = e else { return Err(Val::Err("#VALUE!".into())) };
                let (r0, c0) = (a.0.min(b.0), a.1.min(b.1));
                let (h, w) = (a.0.abs_diff(b.0) as usize + 1, a.1.abs_diff(b.1) as usize + 1);
                if grids.first().is_some_and(|(gh, gw, _)| (*gh, *gw) != (h, w)) {
                    return Err(Val::Err("#VALUE!".into()));
                }
                grids.push((h, w, ctx.grid(s.as_deref(), (r0, c0), (r0 + h as u32 - 1, c0 + w as u32 - 1))));
            }
            let Some((h, w, _)) = grids.first().map(|g| (g.0, g.1, ())) else { return Ok(Val::Num(0.0)) };
            let mut total = 0.0;
            for i in 0..h {
                for j in 0..w {
                    let mut p = 1.0;
                    for (_, _, g) in &grids {
                        p *= match g.get(i).and_then(|r| r.get(j)) {
                            Some(Val::Num(n)) => *n,
                            Some(Val::Err(e)) => return Err(Val::Err(e.clone())),
                            _ => 0.0,
                        };
                    }
                    total += p;
                }
            }
            Ok(Val::Num(total))
        }
        "TODAY" | "NOW" => {
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            let d = super::numfmt::serial(t.wYear as i64, t.wMonth as u32, t.wDay as u32);
            let frac = (t.wHour as f64 * 3600.0 + t.wMinute as f64 * 60.0 + t.wSecond as f64) / 86_400.0;
            Ok(Val::Num(if name == "NOW" { d + frac } else { d }))
        }
        "DATE" => {
            let (y, m, d) = (num(&arg(0, ctx))?.trunc() as i64, num(&arg(1, ctx))?.trunc() as i64, num(&arg(2, ctx))?.trunc());
            let y = if (0..1900).contains(&y) { y + 1900 } else { y };
            // Taşan ay yıla, taşan gün aya eklenir (DATE(2024;13;1) = 2025-01-01).
            let (y, m) = (y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) as u32 + 1);
            if !(0..=9999).contains(&y) {
                return Err(Val::Err("#NUM!".into()));
            }
            Ok(Val::Num(super::numfmt::serial(y, m, 1) + d - 1.0))
        }
        "YEAR" | "MONTH" | "DAY" => {
            let n = num(&arg(0, ctx))?;
            let (y, m, d) = super::numfmt::ymd(n, false);
            Ok(Val::Num(match name {
                "YEAR" => y as f64,
                "MONTH" => m as f64,
                _ => d as f64,
            }))
        }
        "WEEKDAY" => {
            let n = num(&arg(0, ctx))?.floor() as i64;
            let kind = if args.len() > 1 { num(&arg(1, ctx))? as i64 } else { 1 };
            // Seri 1 (1900-01-01) Pazar sayılır (Excel'in 1900 hatasıyla uyumlu).
            let sun0 = (n - 1).rem_euclid(7);
            Ok(Val::Num(match kind {
                2 => (sun0 + 6) % 7 + 1,
                3 => (sun0 + 6) % 7,
                _ => sun0 + 1,
            } as f64))
        }
        "TEXT" => {
            let v = arg(0, ctx);
            let code = text(&arg(1, ctx));
            Ok(Val::Str(match num(&v) {
                Ok(n) if !matches!(&v, Val::Str(s) if s.trim().is_empty()) => super::numfmt::format(n, &code, false),
                _ => text(&v),
            }))
        }
        "TRUNC" => {
            let d = if args.len() > 1 { num(&arg(1, ctx))? as i32 } else { 0 };
            Ok(Val::Num(round_to(num(&arg(0, ctx))?, d, 2)))
        }
        "CEILING" | "FLOOR" | "MROUND" => {
            let n = num(&arg(0, ctx))?;
            let s = if args.len() > 1 { num(&arg(1, ctx))? } else { 1.0 };
            if s == 0.0 {
                return Ok(Val::Num(0.0));
            }
            let q = n / s;
            let q = match name {
                "CEILING" => (q - 1e-9).ceil(),
                "FLOOR" => (q + 1e-9).floor(),
                _ => (q.abs() + 1e-9).round() * q.signum(),
            };
            Ok(Val::Num(q * s))
        }
        "ISBLANK" => Ok(Val::Bool(matches!(args.first().map(|a| flat(a, ctx).remove(0).0), Some(Val::Empty)))),
        "ISNUMBER" => Ok(Val::Bool(matches!(args.first().map(|a| flat(a, ctx).remove(0).0), Some(Val::Num(_))))),
        "ISTEXT" => Ok(Val::Bool(matches!(args.first().map(|a| flat(a, ctx).remove(0).0), Some(Val::Str(_))))),
        "ISERROR" => Ok(Val::Bool(matches!(arg(0, ctx), Val::Err(_)))),
        "IFS" => {
            for c in args.chunks(2) {
                if c.len() == 2 && truthy(&eval(&c[0], ctx))? {
                    return Ok(eval(&c[1], ctx));
                }
            }
            Err(Val::Err("#N/A".into()))
        }
        _ => Err(Val::Err(UNSUPPORTED.into())),
    })();
    r.unwrap_or_else(|e| e)
}

/// Listede `key` arar. `mode` 0: tam eşleşme (metinde `*` joker), 1: sıralı
/// listede key'den küçük-eşit en büyük, -1: azalan listede büyük-eşit en küçük.
fn find(key: &Val, list: &[Val], mode: i8) -> Option<usize> {
    use std::cmp::Ordering::*;
    if mode == 0 {
        if let Val::Str(s) = key {
            if s.contains('*') {
                let crit = criteria(&Val::Str(format!("={s}")));
                return list.iter().position(|v| matches!(v, Val::Str(_)) && crit(v));
            }
        }
        return list.iter().position(|v| !matches!(v, Val::Empty) && cmp(v, key) == Equal);
    }
    let same = |v: &Val| matches!((v, key), (Val::Num(_), Val::Num(_)) | (Val::Str(_), Val::Str(_)) | (Val::Bool(_), Val::Bool(_)));
    let mut best = None;
    for (i, v) in list.iter().enumerate() {
        if !same(v) {
            continue;
        }
        let o = cmp(v, key);
        if o == Equal || (mode == 1 && o == Less) || (mode == -1 && o == Greater) {
            best = Some(i);
            if o == Equal && mode == -1 {
                break;
            }
        } else {
            break;
        }
    }
    best
}

fn cmp(a: &Val, b: &Val) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Val::Num(x), Val::Num(y)) => x.partial_cmp(y).unwrap_or(Equal),
        (Val::Empty, Val::Num(y)) => 0.0f64.partial_cmp(y).unwrap_or(Equal),
        (Val::Num(x), Val::Empty) => x.partial_cmp(&0.0).unwrap_or(Equal),
        (Val::Num(_), _) => Less,
        (_, Val::Num(_)) => Greater,
        _ => text(a).to_lowercase().cmp(&text(b).to_lowercase()),
    }
}

pub fn eval(e: &Expr, ctx: &mut dyn Ctx) -> Val {
    match e {
        Expr::Num(n) => Val::Num(*n),
        Expr::Str(s) => Val::Str(s.clone()),
        Expr::Bool(b) => Val::Bool(*b),
        Expr::Err(s) => Val::Err(s.clone()),
        Expr::Ref(s, r, c) => match ctx.get(s.as_deref(), *r, *c) {
            Val::Empty => Val::Num(0.0),
            v => v,
        },
        Expr::Range(s, a, _) => ctx.get(s.as_deref(), a.0, a.1),
        Expr::Pct(x) => match num(&eval(x, ctx)) {
            Ok(n) => Val::Num(n / 100.0),
            Err(e) => e,
        },
        Expr::Un(op, x) => match num(&eval(x, ctx)) {
            Ok(n) => Val::Num(if op == "-" { -n } else { n }),
            Err(e) => e,
        },
        Expr::Call(name, args) => call(name, args, ctx),
        Expr::Bin(op, a, b) => {
            let (va, vb) = (eval(a, ctx), eval(b, ctx));
            if let Val::Err(e) = &va {
                return Val::Err(e.clone());
            }
            if let Val::Err(e) = &vb {
                return Val::Err(e.clone());
            }
            match op.as_str() {
                "&" => Val::Str(text(&va) + &text(&vb)),
                "=" | "<>" | "<" | ">" | "<=" | ">=" => {
                    let o = cmp(&va, &vb);
                    use std::cmp::Ordering::*;
                    Val::Bool(match op.as_str() {
                        "=" => o == Equal,
                        "<>" => o != Equal,
                        "<" => o == Less,
                        ">" => o == Greater,
                        "<=" => o != Greater,
                        _ => o != Less,
                    })
                }
                _ => match (num(&va), num(&vb)) {
                    (Ok(x), Ok(y)) => match op.as_str() {
                        "+" => Val::Num(x + y),
                        "-" => Val::Num(x - y),
                        "*" => Val::Num(x * y),
                        "/" if y == 0.0 => Val::Err("#DIV/0!".into()),
                        "/" => Val::Num(x / y),
                        _ => Val::Num(x.powf(y)),
                    },
                    (Err(e), _) | (_, Err(e)) => e,
                },
            }
        }
    }
}
