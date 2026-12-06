//! Bu modül "ölçütlü toplama ve sayma (ETOPLA, ÇOKEĞERSAY…)" sorununu çözüyor.

use super::*;

pub(super) fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Result<Val, Val> {
    match name {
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
        _ => Err(NOT_HERE),
    }
}

pub(super) fn criteria(c: &Val) -> impl Fn(&Val) -> bool {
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
