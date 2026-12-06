//! Bu modül "toplama, ortalama, yuvarlama gibi sayı işlevleri" sorununu çözüyor.

use super::*;

pub(super) fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Result<Val, Val> {
    match name {
        "SUM" => Ok(Val::Num(nums(args, ctx)?.iter().sum())),
        "PRODUCT" => Ok(Val::Num(nums(args, ctx)?.iter().product())),
        "AVERAGE" => {
            let v = nums(args, ctx)?;
            if v.is_empty() {
                Err(Val::Err("#DIV/0!".into()))
            } else {
                Ok(Val::Num(v.iter().sum::<f64>() / v.len() as f64))
            }
        }
        "MEDIAN" => {
            let mut v = nums(args, ctx)?;
            if v.is_empty() {
                return Err(Val::Err("#NUM!".into()));
            }
            v.sort_by(|a, b| a.total_cmp(b));
            let m = v.len() / 2;
            Ok(Val::Num(if v.len() % 2 == 0 { (v[m - 1] + v[m]) / 2.0 } else { v[m] }))
        }
        "MIN" => Ok(Val::Num(nums(args, ctx)?.into_iter().reduce(f64::min).unwrap_or(0.0))),
        "MAX" => Ok(Val::Num(nums(args, ctx)?.into_iter().reduce(f64::max).unwrap_or(0.0))),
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
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
            let n = num(&arg(args, 0, ctx))?;
            let d = num(&arg(args, 1, ctx))? as i32;
            Ok(Val::Num(round_to(n, d, if name == "ROUND" { 0 } else if name == "ROUNDUP" { 1 } else { 2 })))
        }
        "ABS" => Ok(Val::Num(num(&arg(args, 0, ctx))?.abs())),
        "INT" => Ok(Val::Num(num(&arg(args, 0, ctx))?.floor())),
        "SQRT" => {
            let n = num(&arg(args, 0, ctx))?;
            if n < 0.0 {
                Err(Val::Err("#NUM!".into()))
            } else {
                Ok(Val::Num(n.sqrt()))
            }
        }
        "POWER" => Ok(Val::Num(num(&arg(args, 0, ctx))?.powf(num(&arg(args, 1, ctx))?))),
        "MOD" => {
            let (a, b) = (num(&arg(args, 0, ctx))?, num(&arg(args, 1, ctx))?);
            if b == 0.0 {
                Err(Val::Err("#DIV/0!".into()))
            } else {
                Ok(Val::Num(a - b * (a / b).floor()))
            }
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
        "TRUNC" => {
            let d = if args.len() > 1 { num(&arg(args, 1, ctx))? as i32 } else { 0 };
            Ok(Val::Num(round_to(num(&arg(args, 0, ctx))?, d, 2)))
        }
        "CEILING" | "FLOOR" | "MROUND" => {
            let n = num(&arg(args, 0, ctx))?;
            let s = if args.len() > 1 { num(&arg(args, 1, ctx))? } else { 1.0 };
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
        _ => Err(NOT_HERE),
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
