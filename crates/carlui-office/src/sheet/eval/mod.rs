//! Bu modül "ayrıştırılmış formülü hesaplayalım" sorununu çözüyor: işleçler ve
//! başvurular burada, desteklenen işlevler konusuna göre ayrı dosyalarda. Yeni
//! işlev eklemek için konusunun dosyasındaki `call`a bir kol eklemek yeter.

mod criteria;
mod date;
mod find;
mod logic;
mod lookup;
mod math;
mod text;

use super::{formula::Expr, numfmt, Val};
use criteria::criteria;

/// Değerlendirme bağlamı: başvurulan hücrelerin değerleri.
pub trait Ctx {
    fn get(&mut self, sheet: Option<&str>, r: u32, c: u32) -> Val;
    /// Aralığın dolu hücreleri (boşları atlamak hız kazandırır).
    fn range(&mut self, sheet: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Val>;
    /// Aralığın tam boyutu (ETOPLA ölçüt/toplam eşlemesi için) satır satır.
    fn grid(&mut self, sheet: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Vec<Val>>;
}

pub const UNSUPPORTED: &str = "#NAME?";

/// Bir işlev dosyasının "bu ad bende yok" yanıtı (gerçek hata hep `Val::Err`).
const NOT_HERE: Val = Val::Empty;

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

/// `i`. bağımsız değişkenin değeri (verilmemişse boş).
fn arg(args: &[Expr], i: usize, ctx: &mut dyn Ctx) -> Val {
    args.get(i).map(|e| eval(e, ctx)).unwrap_or(Val::Empty)
}

/// Bağımsız değişkenlerdeki sayılar (başvurulan metin ve boşlar atlanır).
fn nums(args: &[Expr], ctx: &mut dyn Ctx) -> Result<Vec<f64>, Val> {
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
}

fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Val {
    for group in [math::call, criteria::call, logic::call, text::call, find::call, date::call, lookup::call] {
        match group(name, args, ctx) {
            Err(Val::Empty) => {}
            r => return r.unwrap_or_else(|e| e),
        }
    }
    Val::Err(UNSUPPORTED.into())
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
