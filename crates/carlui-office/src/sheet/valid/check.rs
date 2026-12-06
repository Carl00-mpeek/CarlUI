//! Bu modül "hücredeki değer kurala uyuyor mu, listede neler var" sorununu
//! çözüyor.

use super::*;

impl Rule {
    /// Listenin seçenekleri; çözemediğimiz kaynakta (ör. tanımsız ad) None.
    pub fn items(&self, book: &Book, sh: usize, r: u32, c: u32) -> Option<Vec<Item>> {
        if let Some(lit) = literal(&self.f1) {
            return Some(
                lit.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| Item { text: s.to_string(), v: crate::sheet::parse_input(s), s: None })
                    .collect(),
            );
        }
        let (name, a, b) = match formula::parse(&self.at(&self.f1, r, c)).ok()? {
            Expr::Ref(n, r, c) => (n, (r, c), (r, c)),
            Expr::Range(n, a, b) => (n, a, b),
            _ => return None,
        };
        let src = match name {
            Some(n) => book.sheets.iter().position(|s| s.name.to_lowercase() == n.to_lowercase())?,
            None => sh,
        };
        let (lo, hi) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
        Some(
            book.sheets[src]
                .cells
                .range(lo..=hi)
                .filter(|((_, c), x)| (lo.1..=hi.1).contains(c) && x.v != Val::Empty)
                .map(|((r, c), x)| Item { text: book.display(src, *r, *c), v: x.v.clone(), s: Some(x.s) })
                .collect(),
        )
    }

    /// Hücredeki değer kurala uyuyor mu? Değerlendiremediğimiz kural engellemez.
    fn ok(&self, book: &Book, sh: usize, r: u32, c: u32) -> bool {
        let Some(v) = book.sheets[sh].get(r, c).map(|x| &x.v).filter(|v| **v != Val::Empty) else { return true };
        let eval = |f: &str| -> Option<Val> {
            let e = formula::parse(&self.at(f, r, c)).ok()?;
            let mut calc = Calc { book, memo: HashMap::new(), stack: HashSet::new(), sheet: sh, cached: true };
            Some(formula::eval(&e, &mut calc)).filter(|v| !matches!(v, Val::Err(e) if e.as_str() == formula::UNSUPPORTED))
        };
        let within = |n: f64| -> bool {
            let get = |f: &str| if let Some(Val::Num(x)) = eval(f) { Some(x) } else { None };
            let Some(a) = get(&self.f1) else { return true };
            match self.op() {
                "equal" => n == a,
                "notEqual" => n != a,
                "greaterThan" => n > a,
                "lessThan" => n < a,
                "greaterThanOrEqual" => n >= a,
                "lessThanOrEqual" => n <= a,
                op => {
                    let Some(b) = get(&self.f2) else { return true };
                    (n >= a && n <= b) == (op != "notBetween")
                }
            }
        };
        match (self.kind(), v) {
            ("whole", Val::Num(n)) => n.fract() == 0.0 && within(*n),
            ("decimal" | "date" | "time", Val::Num(n)) => within(*n),
            ("whole" | "decimal" | "date" | "time", _) => false,
            ("textLength", v) => {
                let t = match v {
                    Val::Num(n) => crate::sheet::general(*n),
                    _ => book.display(sh, r, c),
                };
                within(t.chars().count() as f64)
            }
            ("list", v) => {
                let Some(items) = self.items(book, sh, r, c) else { return true };
                let exact = literal(&self.f1).is_some();
                items.iter().any(|i| match (v, &i.v) {
                    // Excel gibi: elle yazılan listede büyük/küçük harf ayrımı var, aralıkta yok.
                    (Val::Str(a), _) if exact => *a == i.text,
                    (Val::Str(a), Val::Str(b)) => a.to_lowercase() == b.to_lowercase(),
                    (a, b) => a == b || exact && book.display(sh, r, c) == i.text,
                })
            }
            ("custom", _) => match eval(&self.f1) {
                None => true,
                Some(Val::Bool(b)) => b,
                Some(Val::Num(n)) => n != 0.0,
                Some(_) => false,
            },
            _ => true,
        }
    }

    /// Geçersiz girişte söylenecek ileti ve girişin engellenip engellenmeyeceği.
    /// Kural sessizse None.
    pub fn alert(&self) -> Option<(String, bool)> {
        if !self.flag("showErrorMessage") {
            return None;
        }
        let (t, m) = (self.attr("errorTitle").trim(), self.attr("error").trim());
        let msg = match (t.is_empty(), m.is_empty()) {
            (false, false) => format!("{t}: {m}"),
            (true, false) => m.to_string(),
            (false, true) => t.to_string(),
            _ => carlui_core::t!("Bu değer hücrenin doğrulama kuralına uymuyor", "This value doesn't match the cell's validation rule").into(),
        };
        Some((msg, !matches!(self.attr("errorStyle"), "warning" | "information")))
    }
}

/// `"a,b"` biçimindeki elle yazılmış listenin içi.
pub fn literal(f: &str) -> Option<String> {
    let f = f.trim();
    (f.len() >= 2 && f.starts_with('"') && f.ends_with('"')).then(|| f[1..f.len() - 1].replace("\"\"", "\""))
}

/// Hücreye uygulanan kural.
pub fn rule_at(book: &Book, sh: usize, r: u32, c: u32) -> Option<&Rule> {
    book.sheets[sh].valid.iter().find(|x| x.covers(r, c))
}

/// Hücredeki değerin çiğnediği kural.
pub fn broken(book: &Book, sh: usize, r: u32, c: u32) -> Option<&Rule> {
    rule_at(book, sh, r, c).filter(|x| !x.ok(book, sh, r, c))
}
