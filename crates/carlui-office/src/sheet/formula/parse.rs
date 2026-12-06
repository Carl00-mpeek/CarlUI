//! Bu modül "belirteçlerden hesaplanacak ağacı kuralım" sorununu
//! çözüyor.

use super::*;

#[derive(Clone, Debug)]
pub enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Err(String),
    /// (sayfa, satır, sütun)
    Ref(Option<String>, u32, u32),
    Range(Option<String>, (u32, u32), (u32, u32)),
    Un(String, Box<Expr>),
    Bin(String, Box<Expr>, Box<Expr>),
    Pct(Box<Expr>),
    Call(String, Vec<Expr>),
}

struct P<'a> {
    t: &'a [Tok],
    i: usize,
    /// İç içe parantez/işlev/işaret düzeyi (aşırısı yığını taşırırdı).
    depth: usize,
}

impl P<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }

    pub(super) fn next(&mut self) -> Option<Tok> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        t
    }

    pub(super) fn op(&self, ops: &[&str]) -> Option<String> {
        match self.peek() {
            Some(Tok::Op(o)) if ops.contains(&o.as_str()) => Some(o.clone()),
            _ => None,
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut l = self.concat()?;
        while let Some(o) = self.op(&["=", "<>", "<", ">", "<=", ">="]) {
            self.i += 1;
            let r = self.concat()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn concat(&mut self) -> Result<Expr, String> {
        let mut l = self.add()?;
        while self.op(&["&"]).is_some() {
            self.i += 1;
            let r = self.add()?;
            l = Expr::Bin("&".into(), Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn add(&mut self) -> Result<Expr, String> {
        let mut l = self.mul()?;
        while let Some(o) = self.op(&["+", "-"]) {
            self.i += 1;
            let r = self.mul()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn mul(&mut self) -> Result<Expr, String> {
        let mut l = self.pow()?;
        while let Some(o) = self.op(&["*", "/"]) {
            self.i += 1;
            let r = self.pow()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn pow(&mut self) -> Result<Expr, String> {
        let mut l = self.unary()?;
        while self.op(&["^"]).is_some() {
            self.i += 1;
            let r = self.unary()?;
            l = Expr::Bin("^".into(), Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        self.depth += 1;
        if self.depth > crate::guard::FORMULA_NEST {
            return Err("formül çok derin".into());
        }
        let r = self.unary_inner();
        self.depth -= 1;
        r
    }

    fn unary_inner(&mut self) -> Result<Expr, String> {
        if let Some(o) = self.op(&["-", "+"]) {
            self.i += 1;
            let e = self.unary()?;
            return Ok(Expr::Un(o, Box::new(e)));
        }
        let mut e = self.primary()?;
        while self.op(&["%"]).is_some() {
            self.i += 1;
            e = Expr::Pct(Box::new(e));
        }
        Ok(e)
    }

    fn reference(&mut self, sheet: Option<String>, first: &str) -> Result<Expr, String> {
        if self.peek() == Some(&Tok::Colon) {
            self.i += 1;
            let second = match self.next() {
                Some(Tok::Ident(s)) => s,
                Some(Tok::Num(_, s)) => s,
                _ => return Err("aralık bozuk".into()),
            };
            if let (Some(a), Some(b)) = (parse_ref(first), parse_ref(&second)) {
                return Ok(Expr::Range(sheet, (a.1, a.0), (b.1, b.0)));
            }
            // Sütun aralığı (A:C) ya da satır aralığı (1:3).
            let (fa, sa) = (first.trim_start_matches('$'), second.trim_start_matches('$'));
            if let (Some(a), Some(b)) = (col_from(fa), col_from(sa)) {
                return Ok(Expr::Range(sheet, (0, a), (1_048_575, b)));
            }
            if let (Ok(a), Ok(b)) = (fa.parse::<u32>(), sa.parse::<u32>()) {
                if a > 0 && b > 0 {
                    return Ok(Expr::Range(sheet, (a - 1, 0), (b - 1, 16_383)));
                }
            }
            return Err("aralık bozuk".into());
        }
        match parse_ref(first) {
            Some((c, r, _, _)) => Ok(Expr::Ref(sheet, r, c)),
            None => Err(format!("tanınmayan ad: {first}")),
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::Num(n, s)) => {
                if self.peek() == Some(&Tok::Colon) {
                    return self.reference(None, &s);
                }
                Ok(Expr::Num(n))
            }
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::Err(e)) => Ok(Expr::Err(e)),
            Some(Tok::LParen) => {
                let e = self.expr()?;
                if self.next() != Some(Tok::RParen) {
                    return Err("parantez kapanmadı".into());
                }
                Ok(e)
            }
            Some(Tok::Quoted(sheet)) => {
                if self.next() != Some(Tok::Bang) {
                    return Err("sayfa adından sonra ! bekleniyordu".into());
                }
                match self.next() {
                    Some(Tok::Ident(r)) => self.reference(Some(sheet), &r),
                    _ => Err("hücre bekleniyordu".into()),
                }
            }
            Some(Tok::Ident(id)) => {
                if self.peek() == Some(&Tok::Bang) {
                    self.i += 1;
                    return match self.next() {
                        Some(Tok::Ident(r)) => self.reference(Some(id), &r),
                        _ => Err("hücre bekleniyordu".into()),
                    };
                }
                if self.peek() == Some(&Tok::LParen) {
                    self.i += 1;
                    let mut args = Vec::new();
                    if self.peek() == Some(&Tok::RParen) {
                        self.i += 1;
                    } else {
                        loop {
                            // Boş bağımsız değişken: EĞER(A1;;2)
                            if matches!(self.peek(), Some(Tok::Sep) | Some(Tok::RParen)) {
                                args.push(Expr::Str(String::new()));
                            } else {
                                args.push(self.expr()?);
                            }
                            match self.next() {
                                Some(Tok::Sep) => continue,
                                Some(Tok::RParen) => break,
                                _ => return Err("işlev parantezi kapanmadı".into()),
                            }
                        }
                    }
                    let name = id.to_uppercase();
                    let name = name.strip_prefix("_XLFN.").unwrap_or(&name).to_string();
                    return Ok(Expr::Call(name, args));
                }
                match id.to_uppercase().as_str() {
                    "TRUE" | "DOĞRU" => return Ok(Expr::Bool(true)),
                    "FALSE" | "YANLIŞ" => return Ok(Expr::Bool(false)),
                    _ => {}
                }
                self.reference(None, &id)
            }
            _ => Err("ifade bekleniyordu".into()),
        }
    }
}

pub fn parse(src: &str) -> Result<Expr, String> {
    if src.len() > crate::guard::FORMULA_LEN {
        return Err("formül çok uzun".into());
    }
    let t = tokenize(src)?;
    let mut p = P { t: &t, i: 0, depth: 0 };
    let e = p.expr()?;
    if p.i < t.len() {
        return Err("fazladan ifade".into());
    }
    Ok(e)
}
