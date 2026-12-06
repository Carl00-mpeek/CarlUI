//! Bu modül "metnin içinde arayalım, değiştirelim, birleştirelim, temizleyelim
//! (BUL, YERİNEKOY, METİNBİRLEŞTİR, KIRP, TEMİZ…)" sorununu çözüyor.

use super::*;

/// Excel'in bir hücreye sığdırdığı en uzun metin.
const MAX_LEN: usize = 32_767;

fn bad() -> Val {
    Val::Err("#VALUE!".into())
}

/// Metin bağımsız değişkeni; hata değeri olduğu gibi geçer.
fn str_arg(args: &[Expr], i: usize, ctx: &mut dyn Ctx) -> Result<String, Val> {
    match arg(args, i, ctx) {
        Val::Err(e) => Err(Val::Err(e)),
        // Boş hücre başvurusu 0 değil boş metindir.
        Val::Num(_) if matches!(args.get(i), Some(Expr::Ref(s, r, c)) if ctx.get(s.as_deref(), *r, *c) == Val::Empty) => Ok(String::new()),
        v => Ok(text(&v)),
    }
}

/// 1'den başlayan konum bağımsız değişkeni (verilmemişse 1).
fn pos(args: &[Expr], i: usize, ctx: &mut dyn Ctx) -> Result<usize, Val> {
    let n = if args.len() > i { num(&arg(args, i, ctx))? } else { 1.0 };
    if n < 1.0 { Err(bad()) } else { Ok(n as usize) }
}

fn low(c: char) -> char {
    match c {
        'İ' | 'ı' | 'I' => 'i',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// `p` deseni `s`nin başıyla eşleşiyor mu (`?` bir, `*` herhangi sayıda, `~` kaçış).
fn starts(s: &[char], p: &[char]) -> bool {
    match p {
        [] => true,
        ['*', rest @ ..] => (0..=s.len()).any(|i| starts(&s[i..], rest)),
        ['?', rest @ ..] => !s.is_empty() && starts(&s[1..], rest),
        ['~', c @ ('*' | '?' | '~'), rest @ ..] | [c, rest @ ..] => s.first().is_some_and(|x| low(*x) == low(*c)) && starts(&s[1..], rest),
    }
}

/// Her sözcüğün ilk harfi büyük, kalanı küçük (Türkçe i/ı ile).
fn proper(s: &str) -> String {
    let mut out = String::new();
    let mut word = false;
    for c in s.chars() {
        match (c, word) {
            ('i', false) => out.push('İ'),
            ('I', true) => out.push('ı'),
            ('İ', true) => out.push('i'),
            (c, false) => out.extend(c.to_uppercase()),
            (c, true) => out.extend(c.to_lowercase()),
        }
        word = c.is_alphabetic();
    }
    out
}

pub(super) fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Result<Val, Val> {
    let s = match name {
        "TRIM" => crate::sheet::reshape::trim(&str_arg(args, 0, ctx)?),
        "CLEAN" => crate::sheet::reshape::clean(&str_arg(args, 0, ctx)?),
        "PROPER" => proper(&str_arg(args, 0, ctx)?),
        "EXACT" => return Ok(Val::Bool(str_arg(args, 0, ctx)? == str_arg(args, 1, ctx)?)),
        "REPT" => {
            let (s, n) = (str_arg(args, 0, ctx)?, num(&arg(args, 1, ctx))?);
            if n < 0.0 || s.chars().count() as f64 * n.floor() > MAX_LEN as f64 {
                return Err(bad());
            }
            s.repeat(if s.is_empty() { 0 } else { n as usize })
        }
        "FIND" | "SEARCH" => {
            let what: Vec<char> = str_arg(args, 0, ctx)?.chars().collect();
            let hay: Vec<char> = str_arg(args, 1, ctx)?.chars().collect();
            let from = pos(args, 2, ctx)? - 1;
            let hit = |i: &usize| if name == "FIND" { hay[*i..].starts_with(&what) } else { starts(&hay[*i..], &what) };
            return (from..=hay.len()).find(hit).map(|i| Val::Num(i as f64 + 1.0)).ok_or_else(bad);
        }
        "REPLACE" => {
            let v: Vec<char> = str_arg(args, 0, ctx)?.chars().collect();
            let st = (pos(args, 1, ctx)? - 1).min(v.len());
            let n = num(&arg(args, 2, ctx))?;
            if n < 0.0 {
                return Err(bad());
            }
            let end = st.saturating_add(n as usize).min(v.len());
            let new = str_arg(args, 3, ctx)?;
            v[..st].iter().collect::<String>() + &new + &v[end..].iter().collect::<String>()
        }
        "SUBSTITUTE" => {
            let (s, old, new) = (str_arg(args, 0, ctx)?, str_arg(args, 1, ctx)?, str_arg(args, 2, ctx)?);
            if old.is_empty() {
                s
            } else if args.len() > 3 {
                // Yalnızca n. geçiş.
                let at = s.match_indices(&old).nth(pos(args, 3, ctx)? - 1).map(|m| m.0);
                at.map_or(s.clone(), |i| format!("{}{new}{}", &s[..i], &s[i + old.len()..]))
            } else {
                s.replace(&old, &new)
            }
        }
        "TEXTJOIN" => {
            let d = str_arg(args, 0, ctx)?;
            let skip = truthy(&arg(args, 1, ctx))?;
            let mut parts = Vec::new();
            for a in args.iter().skip(2) {
                // Boşlar da sayılacaksa aralık tam boyutuyla okunur.
                let vals: Vec<Val> = match a {
                    Expr::Range(s, x, y) if !skip => ctx.grid(s.as_deref(), *x, *y).into_iter().flatten().collect(),
                    a => flat(a, ctx).into_iter().map(|v| v.0).collect(),
                };
                for v in vals {
                    if let Val::Err(_) = v {
                        return Err(v);
                    }
                    parts.push(text(&v));
                }
            }
            parts.retain(|p| !skip || !p.is_empty());
            parts.join(&d)
        }
        _ => return Err(NOT_HERE),
    };
    if s.chars().count() > MAX_LEN {
        return Err(bad());
    }
    Ok(Val::Str(s))
}
