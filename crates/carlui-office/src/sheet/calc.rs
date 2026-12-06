//! Bu modül "formülleri yeniden hesaplayalım" sorununu
//! çözüyor.

use super::*;

impl Book {
    /// Tüm formülleri yeniden hesaplar. Desteklemediğimiz işlev çıkarsa
    /// dosyadaki son değer korunur.
    pub fn recalc(&mut self) {
        let mut targets = Vec::new();
        for (si, s) in self.sheets.iter().enumerate() {
            for (k, c) in &s.cells {
                if c.f.is_some() {
                    targets.push((si, k.0, k.1));
                }
            }
        }
        if targets.is_empty() {
            return;
        }
        // Uzun bağımlılık zinciri derin özyineleme demek: geniş yığında hesapla.
        let book: &Book = self;
        let results = crate::guard::deep(|| {
            let mut calc = Calc { book, memo: HashMap::new(), stack: HashSet::new(), sheet: 0, cached: false };
            targets.iter().map(|t| {
                calc.sheet = t.0;
                calc.cell(t.0, t.1, t.2)
            }).collect::<Vec<_>>()
        });
        for (t, v) in targets.into_iter().zip(results) {
            if let Some(c) = self.sheets[t.0].cells.get_mut(&(t.1, t.2)) {
                if v == Val::Err(formula::UNSUPPORTED.into()) && c.v != Val::Empty {
                    continue;
                }
                if c.v != v {
                    c.v = v;
                    // Formüllü hücrenin önbellek değeri değişti: ham hali eskidi.
                    if c.si.is_none() {
                        c.raw = None;
                        self.sheets[t.0].dirty.insert((t.1, t.2));
                    }
                }
            }
        }
    }
}

pub(super) struct Calc<'a> {
    pub(super) book: &'a Book,
    pub(super) memo: HashMap<(usize, u32, u32), Val>,
    pub(super) stack: HashSet<(usize, u32, u32)>,
    pub(super) sheet: usize,
    /// Hücreleri yeniden hesaplama, son değerlerini kullan.
    pub(super) cached: bool,
}

impl Calc<'_> {
    pub(super) fn cell(&mut self, sh: usize, r: u32, c: u32) -> Val {
        let key = (sh, r, c);
        if let Some(v) = self.memo.get(&key) {
            return v.clone();
        }
        let Some(cell) = self.book.sheets[sh].get(r, c) else { return Val::Empty };
        let Some(f) = cell.f.as_ref().filter(|_| !self.cached) else { return cell.v.clone() };
        if self.stack.len() >= crate::guard::CALC_DEPTH || !self.stack.insert(key) {
            return Val::Err("#CIRC!".into());
        }
        let prev = self.sheet;
        self.sheet = sh;
        let v = match formula::parse(f) {
            Ok(e) => formula::eval(&e, self),
            Err(_) => Val::Err(formula::UNSUPPORTED.into()),
        };
        // Desteklenmeyen işlevde dosyadaki değeri kullan (zincir kopmasın).
        let v = if v == Val::Err(formula::UNSUPPORTED.into()) && cell.v != Val::Empty { cell.v.clone() } else { v };
        self.sheet = prev;
        self.stack.remove(&key);
        self.memo.insert(key, v.clone());
        v
    }

    fn sheet_of(&self, name: Option<&str>) -> Option<usize> {
        match name {
            None => Some(self.sheet),
            Some(n) => self.book.sheet_index(n),
        }
    }
}

impl formula::Ctx for Calc<'_> {
    fn get(&mut self, sheet: Option<&str>, r: u32, c: u32) -> Val {
        match self.sheet_of(sheet) {
            Some(sh) => self.cell(sh, r, c),
            None => Val::Err("#REF!".into()),
        }
    }

    fn range(&mut self, sheet: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Val> {
        let Some(sh) = self.sheet_of(sheet) else { return vec![Val::Err("#REF!".into())] };
        let (r0, r1, c0, c1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let keys: Vec<(u32, u32)> = self.book.sheets[sh].cells.range((r0, 0)..=(r1, u32::MAX)).filter(|(k, _)| k.1 >= c0 && k.1 <= c1).map(|(k, _)| *k).collect();
        keys.into_iter().map(|k| self.cell(sh, k.0, k.1)).collect()
    }

    fn grid(&mut self, sheet: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Vec<Val>> {
        let Some(sh) = self.sheet_of(sheet) else { return Vec::new() };
        let (ext_r, ext_c) = self.book.sheets[sh].extent();
        let (r0, c0) = (a.0.min(b.0), a.1.min(b.1));
        let r1 = a.0.max(b.0).min(ext_r.max(r0 + 1) - 1);
        let c1 = a.1.max(b.1).min(ext_c.max(c0 + 1) - 1);
        // Uzak köşeye tek hücre koyup dev bir aralık açtırmak belleği tüketirdi.
        if (r1 - r0 + 1) as u64 * (c1 - c0 + 1) as u64 > crate::guard::GRID_CELLS {
            return vec![vec![Val::Err("#NUM!".into())]];
        }
        (r0..=r1).map(|r| (c0..=c1).map(|c| self.cell(sh, r, c)).collect()).collect()
    }
}
