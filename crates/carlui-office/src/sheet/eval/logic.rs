//! Bu modül "koşul ve tür işlevleri (EĞER, VE, EHATALIYSA…)" sorununu çözüyor.

use super::*;

pub(super) fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Result<Val, Val> {
    match name {
        "IF" => {
            let c = truthy(&arg(args, 0, ctx))?;
            Ok(if c {
                if args.len() > 1 {
                    arg(args, 1, ctx)
                } else {
                    Val::Bool(true)
                }
            } else if args.len() > 2 {
                arg(args, 2, ctx)
            } else {
                Val::Bool(false)
            })
        }
        "IFERROR" => {
            let v = arg(args, 0, ctx);
            Ok(if matches!(v, Val::Err(_)) { arg(args, 1, ctx) } else { v })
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
        "NOT" => Ok(Val::Bool(!truthy(&arg(args, 0, ctx))?)),
        "ISBLANK" => Ok(Val::Bool(matches!(args.first().map(|a| flat(a, ctx).remove(0).0), Some(Val::Empty)))),
        "ISNUMBER" => Ok(Val::Bool(matches!(args.first().map(|a| flat(a, ctx).remove(0).0), Some(Val::Num(_))))),
        "ISTEXT" => Ok(Val::Bool(matches!(args.first().map(|a| flat(a, ctx).remove(0).0), Some(Val::Str(_))))),
        "ISERROR" => Ok(Val::Bool(matches!(arg(args, 0, ctx), Val::Err(_)))),
        "IFS" => {
            for c in args.chunks(2) {
                if c.len() == 2 && truthy(&eval(&c[0], ctx))? {
                    return Ok(eval(&c[1], ctx));
                }
            }
            Err(Val::Err("#N/A".into()))
        }
        _ => Err(NOT_HERE),
    }
}
