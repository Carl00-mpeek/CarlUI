//! Bu modül "metin işlevleri (SOLDAN, PARÇAAL, METNEÇEVİR…)" sorununu çözüyor.

use super::*;

pub(super) fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Result<Val, Val> {
    match name {
        "CONCAT" | "CONCATENATE" => Ok(Val::Str(args.iter().flat_map(|a| flat(a, ctx)).map(|(v, _)| text(&v)).collect())),
        "LEN" => Ok(Val::Num(text(&arg(args, 0, ctx)).chars().count() as f64)),
        "UPPER" => Ok(Val::Str(text(&arg(args, 0, ctx)).replace('i', "İ").to_uppercase())),
        "LOWER" => Ok(Val::Str(text(&arg(args, 0, ctx)).replace('I', "ı").to_lowercase())),
        "TRIM" => Ok(Val::Str(text(&arg(args, 0, ctx)).split_whitespace().collect::<Vec<_>>().join(" "))),
        "LEFT" | "RIGHT" => {
            let s = text(&arg(args, 0, ctx));
            let n = if args.len() > 1 { num(&arg(args, 1, ctx))?.max(0.0) as usize } else { 1 };
            let v: Vec<char> = s.chars().collect();
            let n = n.min(v.len());
            Ok(Val::Str(if name == "LEFT" { v[..n].iter().collect() } else { v[v.len() - n..].iter().collect() }))
        }
        "MID" => {
            let v: Vec<char> = text(&arg(args, 0, ctx)).chars().collect();
            let st = (num(&arg(args, 1, ctx))?.max(1.0) as usize - 1).min(v.len());
            let n = (num(&arg(args, 2, ctx))?.max(0.0) as usize).min(v.len() - st);
            Ok(Val::Str(v[st..st + n].iter().collect()))
        }
        "VALUE" => Ok(Val::Num(num(&Val::Str(text(&arg(args, 0, ctx))))?)),
        "TEXT" => {
            let v = arg(args, 0, ctx);
            let code = text(&arg(args, 1, ctx));
            Ok(Val::Str(match num(&v) {
                Ok(n) if !matches!(&v, Val::Str(s) if s.trim().is_empty()) => numfmt::format(n, &code, false),
                _ => text(&v),
            }))
        }
        _ => Err(NOT_HERE),
    }
}
