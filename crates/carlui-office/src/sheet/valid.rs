//! Bu modül "veri doğrulama: bir hücreye yalnızca listedeki değerler, belli
//! aralıktaki sayılar / tarihler ya da bir formülün izin verdikleri yazılsın"
//! sorununu çözüyor. xlsx'teki kuralları (yeni biçimdekiler dahil) okur, yazar;
//! tanımadığı öznitelikleri korur. Menü ve açılır liste `data.rs`te.

use super::{
    cf::{self, Area},
    formula::{self, Expr},
    Book, Calc, Val,
};
use crate::xml::{self, escape};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    pub areas: Vec<Area>,
    /// `sqref` dışındaki öznitelikler, dosyadaki adlarıyla.
    pub attrs: Vec<(String, String)>,
    /// Formüller ilk aralığın sol üst hücresine göredir.
    pub f1: String,
    pub f2: String,
}

/// Açılır listedeki bir seçenek.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub text: String,
    pub v: Val,
    /// Seçenek bir hücreden geliyorsa onun stili.
    pub s: Option<u32>,
}

impl Rule {
    pub fn covers(&self, r: u32, c: u32) -> bool {
        self.areas.iter().any(|(a, b)| (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c))
    }

    pub fn attr(&self, name: &str) -> &str {
        self.attrs.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
    }

    fn flag(&self, name: &str) -> bool {
        matches!(self.attr(name), "1" | "true")
    }

    pub fn kind(&self) -> &str {
        self.attr("type")
    }

    pub fn op(&self) -> &str {
        match self.attr("operator") {
            "" => "between",
            o => o,
        }
    }

    /// Açılır ok gösterilsin mi (dosyadaki `showDropDown` tersini söyler).
    pub fn arrow(&self) -> bool {
        self.kind() == "list" && !self.flag("showDropDown")
    }

    /// Hücre seçilince gösterilecek (başlık, ileti).
    pub fn prompt(&self) -> Option<(&str, &str)> {
        let (t, m) = (self.attr("promptTitle"), self.attr("prompt"));
        (self.flag("showInputMessage") && !(t.is_empty() && m.is_empty())).then_some((t, m))
    }

    fn base(&self) -> (u32, u32) {
        self.areas.first().map_or((0, 0), |a| a.0)
    }

    /// Kuralın formülü (r, c) hücresi için.
    pub fn at(&self, f: &str, r: u32, c: u32) -> String {
        if f.is_empty() || literal(f).is_some() {
            return f.to_string();
        }
        let b = self.base();
        formula::shift(f, r as i64 - b.0 as i64, c as i64 - b.1 as i64)
    }

    /// Formülleri yeni başlangıç hücresine göre yazar (aralıklar değişmeden önce).
    fn rebase(&mut self, to: (u32, u32)) {
        if to != self.base() {
            self.f1 = self.at(&self.f1, to.0, to.1);
            self.f2 = self.at(&self.f2, to.0, to.1);
        }
    }

    /// `cut` aralığını kuraldan çıkarır.
    fn remove(&mut self, cut: Area) {
        let left: Vec<Area> = self.areas.iter().flat_map(|a| cf::subtract(*a, cut)).collect();
        if let Some(first) = left.first() {
            self.rebase(first.0);
        }
        self.areas = left;
    }

    /// Listenin seçenekleri; çözemediğimiz kaynakta (ör. tanımsız ad) None.
    pub fn items(&self, book: &Book, sh: usize, r: u32, c: u32) -> Option<Vec<Item>> {
        if let Some(lit) = literal(&self.f1) {
            return Some(
                lit.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| Item { text: s.to_string(), v: super::parse_input(s), s: None })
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
                    Val::Num(n) => super::general(*n),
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

/// Aralıktaki eski kuralları kaldırır, istenirse yenisini koyar.
pub fn set(rules: &mut Vec<Rule>, area: Area, new: Option<Rule>) {
    for r in rules.iter_mut() {
        r.remove(area);
    }
    rules.retain(|r| !r.areas.is_empty());
    rules.extend(new);
}

/// Satır/sütun ekleme-silmede kuralların kapsadığı aralıklar. Formüllerdeki
/// başvurular ayrıca `formula::restructure` ile düzeltilir.
pub fn shift(rules: &mut Vec<Rule>, rows: bool, at: u32, n: i64) {
    let limit = if rows { 1_048_575 } else { 16_383 };
    let end = at as i64 - n.min(0);
    for rule in rules.iter_mut() {
        let mut base = None;
        let mut areas = Vec::new();
        for &(a, b) in &rule.areas {
            let (lo, hi) = if rows { (a.0, b.0) } else { (a.1, b.1) };
            let Some((nlo, nhi)) = cf::shift_span(lo, hi, at, n, limit) else { continue };
            // Baştaki satırlar silindiyse kuralın yeni ilk hücresi eskiden neredeydi?
            let old = if n < 0 && lo >= at && (lo as i64) < end { end as u32 } else { lo };
            base.get_or_insert(if rows { (old, a.1) } else { (a.0, old) });
            areas.push(if rows { ((nlo, a.1), (nhi, b.1)) } else { ((a.0, nlo), (b.0, nhi)) });
        }
        if let Some(b) = base {
            rule.rebase(b);
        }
        rule.areas = areas;
    }
    rules.retain(|r| !r.areas.is_empty());
}

/// Formülleri `f` ile yeniden yazar; değişen oldu mu?
pub fn rewrite(rules: &mut [Rule], f: impl Fn(&str) -> String) -> bool {
    let mut changed = false;
    for rule in rules {
        for src in [&mut rule.f1, &mut rule.f2] {
            if src.is_empty() || literal(src).is_some() {
                continue;
            }
            let n = f(src);
            if n != *src {
                *src = n;
                changed = true;
            }
        }
    }
    changed
}

// ---------------------------------------------------------------- xlsx

fn attrs(n: &xml::Node) -> Vec<(String, String)> {
    n.attrs.iter().filter(|(k, _)| k != "sqref" && !k.contains(':')).cloned().collect()
}

/// Uzantı listesindeki (başka sayfaya başvuran kurallar için Excel'in yazdığı) bölümler.
fn ext_nodes(root: &xml::Node) -> Vec<&xml::Node> {
    root.child("extLst").map(|l| l.children_named("ext").filter(|e| e.child("dataValidations").is_some()).collect()).unwrap_or_default()
}

pub fn load(root: &xml::Node, src: &str) -> Vec<Rule> {
    let mut out = Vec::new();
    for n in root.child("dataValidations").into_iter().flat_map(|d| d.children_named("dataValidation")) {
        let f = |name: &str| n.child(name).map(|x| x.text(src).trim().to_string()).unwrap_or_default();
        out.push(Rule { areas: cf::parse_sqref(n.attr("sqref").unwrap_or("")), attrs: attrs(n), f1: f("formula1"), f2: f("formula2") });
    }
    for n in ext_nodes(root).into_iter().filter_map(|e| e.child("dataValidations")).flat_map(|d| d.children_named("dataValidation")) {
        let f = |name: &str| n.child(name).and_then(|x| x.child("f")).map(|x| x.text(src).trim().to_string()).unwrap_or_default();
        let sq = n.child("sqref").map(|x| x.text(src).to_string()).unwrap_or_default();
        out.push(Rule { areas: cf::parse_sqref(&sq), attrs: attrs(n), f1: f("formula1"), f2: f("formula2") });
    }
    out.retain(|r| !r.areas.is_empty());
    out
}

fn attr_text(s: &str) -> String {
    escape(s).replace('\r', "&#13;").replace('\n', "&#10;").replace('\t', "&#9;")
}

fn rule_xml(r: &Rule) -> String {
    let mut s = String::from("<dataValidation");
    for (k, v) in &r.attrs {
        s.push_str(&format!(" {k}=\"{}\"", attr_text(v)));
    }
    s.push_str(&format!(" sqref=\"{}\">", cf::sqref(&r.areas)));
    for (name, f) in [("formula1", &r.f1), ("formula2", &r.f2)] {
        if !f.is_empty() {
            s.push_str(&format!("<{name}>{}</{name}>", escape(f)));
        }
    }
    s.push_str("</dataValidation>");
    s
}

/// `<worksheet>` içinde `dataValidations`tan sonra gelebilecek öğeler.
const AFTER: &[&str] = &[
    "hyperlinks", "printOptions", "pageMargins", "pageSetup", "headerFooter", "rowBreaks", "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags",
    "drawing", "legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts", "extLst",
];

/// Sayfa XML'i için düzenlemeler: eski kurallar gider, hepsi tek listede yazılır.
pub fn sheet_edits(root: &xml::Node, rules: &[Rule]) -> Vec<(usize, usize, String)> {
    let old = root.child("dataValidations");
    let new = if rules.is_empty() {
        String::new()
    } else {
        let keep: String = old
            .map(|o| o.attrs.iter().filter(|(k, _)| k != "count" && !k.contains(':')).map(|(k, v)| format!(" {k}=\"{}\"", attr_text(v))).collect())
            .unwrap_or_default();
        format!("<dataValidations{keep} count=\"{}\">{}</dataValidations>", rules.len(), rules.iter().map(rule_xml).collect::<String>())
    };
    let mut edits = Vec::new();
    match old {
        Some(o) => edits.push((o.start, o.end, new)),
        None if !new.is_empty() => {
            let at = root.children.iter().find(|c| AFTER.contains(&c.local())).map_or(root.inner.1, |c| c.start);
            edits.push((at, at, new));
        }
        None => {}
    }
    let ext = ext_nodes(root);
    if let Some(l) = root.child("extLst").filter(|_| !ext.is_empty()) {
        if ext.len() == l.children_named("ext").count() {
            edits.push((l.start, l.end, String::new()));
        } else {
            edits.extend(ext.iter().map(|e| (e.start, e.end, String::new())));
        }
    }
    edits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(area: Area, kind: &str, op: &str, f1: &str, f2: &str) -> Rule {
        let mut attrs = vec![("type".to_string(), kind.to_string()), ("showErrorMessage".into(), "1".into())];
        if !op.is_empty() {
            attrs.push(("operator".into(), op.into()));
        }
        Rule { areas: vec![area], attrs, f1: f1.into(), f2: f2.into() }
    }

    fn reload(b: &mut Book) -> Book {
        super::super::xlsx::load(&super::super::xlsx::save(b).unwrap()).unwrap()
    }

    fn bad(b: &mut Book, r: u32, c: u32, v: &str) -> bool {
        b.set_input(0, r, c, v);
        broken(b, 0, r, c).is_some()
    }

    #[test]
    fn checks() {
        let _lang = crate::test_lang("en");
        let mut b = Book::new_blank();
        b.set_input(0, 0, 9, "Elma");
        b.set_input(0, 1, 9, "7");
        b.sheets[0].valid = vec![
            rule(((0, 0), (9, 0)), "list", "", "\"Evet, Hayır,5\"", ""),
            rule(((0, 1), (9, 1)), "whole", "", "1", "100"),
            rule(((0, 2), (9, 2)), "date", "", "45292", "45657"),
            rule(((0, 3), (9, 3)), "list", "", "$J$1:$J$5", ""),
            rule(((0, 4), (9, 4)), "textLength", "lessThanOrEqual", "3", ""),
            rule(((0, 5), (9, 5)), "custom", "", "B1>10", ""),
            rule(((0, 6), (9, 6)), "decimal", "greaterThan", "B1", ""),
            rule(((0, 7), (9, 7)), "list", "", "Adlar", ""),
            rule(((0, 8), (9, 8)), "whole", "notBetween", "1", "5"),
        ];
        assert!(!bad(&mut b, 1, 0, "Hayır"));
        assert!(!bad(&mut b, 1, 0, "5"));
        assert!(bad(&mut b, 1, 0, "evet"));
        assert!(!bad(&mut b, 1, 0, ""));
        assert!(!bad(&mut b, 1, 1, "100"));
        for v in ["150", "0", "3.5", "abc"] {
            assert!(bad(&mut b, 1, 1, v), "{v}");
        }
        assert!(!bad(&mut b, 1, 2, "15.06.2024"));
        assert!(bad(&mut b, 1, 2, "15.06.2025"));
        assert!(!bad(&mut b, 1, 3, "elma"));
        assert!(!bad(&mut b, 1, 3, "7"));
        assert!(bad(&mut b, 1, 3, "armut"));
        assert!(bad(&mut b, 1, 4, "dört"));
        assert!(!bad(&mut b, 1, 4, "üç"));
        // Göreli formül: F2 → B2, F3 → B3.
        b.set_input(0, 1, 1, "20");
        assert!(!bad(&mut b, 1, 5, "x"));
        assert!(bad(&mut b, 2, 5, "x"));
        assert!(bad(&mut b, 1, 6, "19"));
        assert!(!bad(&mut b, 1, 6, "=B2+1"));
        // Çözülemeyen ad engellemez.
        assert!(!bad(&mut b, 1, 7, "x"));
        assert!(bad(&mut b, 1, 8, "3"));
        assert!(!bad(&mut b, 1, 8, "6"));
    }

    #[test]
    fn shift_and_split() {
        let mut v = vec![rule(((1, 0), (9, 0)), "custom", "", "B2>0", "")];
        // Ortadan çıkar: ilk parça aynı kalır.
        set(&mut v, ((4, 0), (5, 0)), None);
        assert_eq!(cf::sqref(&v[0].areas), "A2:A4 A7:A10");
        assert_eq!(v[0].f1, "B2>0");
        // Baş parça gidince formül yeni ilk hücreye göre yazılır.
        set(&mut v, ((0, 0), (3, 0)), None);
        assert_eq!((cf::sqref(&v[0].areas).as_str(), v[0].f1.as_str()), ("A7:A10", "B7>0"));
        // Elle yazılmış liste kaymaz.
        let mut l = vec![rule(((1, 0), (9, 0)), "list", "", "\"A1,B2\"", "")];
        set(&mut l, ((0, 0), (3, 0)), None);
        assert_eq!(l[0].f1, "\"A1,B2\"");
        // İlk satırlar silinir: A7:A8 gider, kural A9'dan sürer.
        let mut b = Book::new_blank();
        b.sheets[0].valid = v;
        b.shift_lines(0, true, 6, -2);
        assert_eq!((cf::sqref(&b.sheets[0].valid[0].areas).as_str(), b.sheets[0].valid[0].f1.as_str()), ("A7:A8", "B7>0"));
        b.shift_lines(0, false, 1, 1);
        assert_eq!(b.sheets[0].valid[0].f1, "C7>0");
        b.shift_lines(0, true, 6, -2);
        assert!(b.sheets[0].valid.is_empty() && b.sheets[0].valid_dirty);
    }

    #[test]
    fn other_sheet_and_rename() {
        let _lang = crate::test_lang("en");
        let mut b = Book::new_blank();
        b.add_sheet();
        b.set_input(1, 0, 0, "x");
        let name = b.sheets[1].name.clone();
        b.sheets[0].valid = vec![rule(((0, 0), (9, 0)), "list", "", &format!("{name}!$A$1:$A$3"), "")];
        assert!(bad(&mut b, 0, 0, "y"));
        assert!(!bad(&mut b, 0, 0, "X"));
        b.rename_sheet(1, "Veri 1").unwrap();
        assert_eq!(b.sheets[0].valid[0].f1, "'Veri 1'!$A$1:$A$3");
        assert!(b.sheets[0].valid_dirty);
        b.shift_lines(1, true, 0, 2);
        assert_eq!(b.sheets[0].valid[0].f1, "'Veri 1'!$A$3:$A$5");
    }

    #[test]
    fn xml_roundtrip() {
        let src = concat!(
            r#"<worksheet xmlns:x14="u"><sheetData/><dataValidations count="1" disablePrompts="1"><dataValidation type="list" allowBlank="1" showInputMessage="1" showErrorMessage="1" prompt="a&#10;b" xr:uid="{1}" imeMode="off" sqref="A2:A20 C1"><formula1>"Evet,Hayır"</formula1></dataValidation></dataValidations><pageMargins/>"#,
            r#"<extLst><ext uri="{CCE6A557}"><x14:dataValidations count="1"><x14:dataValidation type="list" allowBlank="1"><x14:formula1><xm:f>Veri!$A$1:$A$3</xm:f></x14:formula1><xm:sqref>B2:B5</xm:sqref></x14:dataValidation></x14:dataValidations></ext><ext uri="{78C0D931}"><x14:other/></ext></extLst></worksheet>"#
        );
        let root = xml::parse(src).unwrap();
        let rules = load(&root, src);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].prompt(), Some(("", "a\nb")));
        assert_eq!((rules[1].f1.as_str(), cf::sqref(&rules[1].areas).as_str()), ("Veri!$A$1:$A$3", "B2:B5"));
        let out = xml::splice(src, sheet_edits(&root, &rules));
        let r2 = xml::parse(&out).unwrap();
        assert_eq!(load(&r2, &out), rules);
        assert!(out.contains("disablePrompts=\"1\" count=\"2\"") && out.contains("prompt=\"a&#10;b\"") && out.contains("imeMode"));
        assert!(!out.contains("x14:dataValidation") && out.contains("<x14:other/>"));
        // Hepsi silinince öğe de gider.
        let none = xml::splice(&out, sheet_edits(&r2, &[]));
        assert!(!none.contains("dataValidation"));
        // Yeni öğe doğru yere girer.
        let bare = "<worksheet><sheetData/><pageMargins/></worksheet>";
        let o = xml::splice(bare, sheet_edits(&xml::parse(bare).unwrap(), &rules));
        assert!(o.find("</dataValidations>").unwrap() < o.find("<pageMargins").unwrap());
    }

    #[test]
    fn saved_in_book() {
        let _lang = crate::test_lang("en");
        let mut b = Book::new_blank();
        b.set_input(0, 0, 0, "Yes");
        b.sheets[0].valid = vec![rule(((0, 0), (9, 0)), "list", "", "\"Yes,No\"", "")];
        b.sheets[0].valid_dirty = true;
        let want = b.sheets[0].valid.clone();
        let mut r = reload(&mut b);
        assert_eq!(r.sheets[0].valid, want);
        // Yalnızca kural değişince de sayfa yazılır.
        r.sheets[0].valid.clear();
        r.sheets[0].valid_dirty = true;
        assert!(reload(&mut r).sheets[0].valid.is_empty());
    }
}
