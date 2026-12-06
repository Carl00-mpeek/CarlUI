//! Bu modül "arama işlevleri (DÜŞEYARA, KAÇINCI, ÇAPRAZARA, İNDİS)" sorununu çözüyor.

use super::*;

pub(super) fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Result<Val, Val> {
    match name {
        "VLOOKUP" | "HLOOKUP" => {
            let key = arg(args, 0, ctx);
            let Some(Expr::Range(s, a, b)) = args.get(1) else { return Err(Val::Err("#VALUE!".into())) };
            let n = num(&arg(args, 2, ctx))? as usize;
            let approx = args.len() < 4 || truthy(&arg(args, 3, ctx))?;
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
            let key = arg(args, 0, ctx);
            let Some(Expr::Range(s, a, b)) = args.get(1) else { return Err(Val::Err("#N/A".into())) };
            // f64::signum(0.0) 1 verir; 0 tam eşleşme demek.
            let mode = if args.len() > 2 { num(&arg(args, 2, ctx))?.partial_cmp(&0.0).map_or(0, |o| o as i8) } else { 1 };
            let list: Vec<Val> = ctx.grid(s.as_deref(), *a, *b).into_iter().flatten().collect();
            find(&key, &list, mode).map(|i| Val::Num(i as f64 + 1.0)).ok_or(Val::Err("#N/A".into()))
        }
        "XLOOKUP" => {
            let key = arg(args, 0, ctx);
            let (Some(Expr::Range(s1, a1, b1)), Some(Expr::Range(s2, a2, b2))) = (args.get(1), args.get(2)) else { return Err(Val::Err("#VALUE!".into())) };
            let mode = if args.len() > 4 { num(&arg(args, 4, ctx))? as i8 } else { 0 };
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
                None if args.len() > 3 => Ok(arg(args, 3, ctx)),
                None => Err(Val::Err("#N/A".into())),
            }
        }
        "INDEX" => {
            let Some(Expr::Range(s, a, b)) = args.first() else { return if args.len() == 1 { Ok(arg(args, 0, ctx)) } else { Err(Val::Err("#REF!".into())) } };
            let (r0, c0, h, w) = (a.0.min(b.0), a.1.min(b.1), a.0.abs_diff(b.0) + 1, a.1.abs_diff(b.1) + 1);
            let i = num(&arg(args, 1, ctx))? as u32;
            let j = if args.len() > 2 { num(&arg(args, 2, ctx))? as u32 } else { 0 };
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
        _ => Err(NOT_HERE),
    }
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
