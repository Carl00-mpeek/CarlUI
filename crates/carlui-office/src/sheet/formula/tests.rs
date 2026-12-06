//! Bu modül "formül ayrıştırma ve başvuru kaydırma doğru mu" sorununu çözüyor.

use super::*;
use crate::sheet::Val;
use std::collections::HashMap;

struct M(HashMap<(u32, u32), Val>);
impl Ctx for M {
    fn get(&mut self, _: Option<&str>, r: u32, c: u32) -> Val {
        self.0.get(&(r, c)).cloned().unwrap_or(Val::Empty)
    }
    fn range(&mut self, _: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Val> {
        self.0.iter().filter(|((r, c), _)| *r >= a.0 && *r <= b.0 && *c >= a.1 && *c <= b.1).map(|(_, v)| v.clone()).collect()
    }
    fn grid(&mut self, s: Option<&str>, a: (u32, u32), b: (u32, u32)) -> Vec<Vec<Val>> {
        (a.0..=b.0).map(|r| (a.1..=b.1).map(|c| self.get(s, r, c)).collect()).collect()
    }
}

fn run(f: &str, m: &mut M) -> Val {
    eval(&parse(&normalize(f)).unwrap(), m)
}

#[test]
fn basics() {
    let mut m = M(HashMap::new());
    m.0.insert((0, 0), Val::Num(2.0));
    m.0.insert((1, 0), Val::Num(3.0));
    m.0.insert((2, 0), Val::Str("x".into()));
    assert_eq!(run("SUM(A1:A3)*2", &mut m), Val::Num(10.0));
    assert_eq!(run("TOPLA(A1;A2;5)", &mut m), Val::Num(10.0));
    assert_eq!(run("EĞER(A1>A2;\"büyük\";\"küçük\")", &mut m), Val::Str("küçük".into()));
    assert_eq!(run("1+2*3^2", &mut m), Val::Num(19.0));
    assert_eq!(run("-A1&\"tl\"", &mut m), Val::Str("-2tl".into()));
    assert_eq!(run("1/0", &mut m), Val::Err("#DIV/0!".into()));
    assert_eq!(run("COUNTA(A1:A3)", &mut m), Val::Num(3.0));
    assert_eq!(run("ROUND(2.345,2)", &mut m), Val::Num(2.35));
    assert_eq!(run("50%", &mut m), Val::Num(0.5));
    assert_eq!(run("ETOPLA(A1:A3;\">2\")", &mut m), Val::Num(3.0));
    assert_eq!(run("BÜYÜKHARF(\"istanbul\")", &mut m), Val::Str("İSTANBUL".into()));
    assert_eq!(run("LAMBDA(1)", &mut m), Val::Err(UNSUPPORTED.into()));
}

#[test]
fn names_and_shift() {
    assert_eq!(normalize("topla(a1;b2)"), "SUM(A1,B2)");
    assert_eq!(shift("A1+$B$2+B$3+'Sayfa 2'!C4", 2, 1), "B3+$B$2+C$3+'Sayfa 2'!D6");
    assert_eq!(col_name(0), "A");
    assert_eq!(col_name(26), "AA");
    assert_eq!(col_from("AB"), Some(27));
    assert_eq!(parse_ref("$C$10"), Some((2, 9, true, true)));
}

#[test]
fn whole_lines_and_intersection() {
    let here = |s: Option<&str>| s.is_none();
    assert_eq!(shift("SUM(A:B,$C:C,1:2)", 1, 2), "SUM(C:D,$C:E,2:3)");
    assert_eq!(restructure("SUM(A:C)+SUM($2:$4)", here, true, 2, 1), "SUM(A:C)+SUM($2:$5)");
    assert_eq!(restructure("SUM(A:C)+SUM(E:E)", here, false, 0, -1), "SUM(A:B)+SUM(D:D)");
    assert_eq!(restructure("SUM(A:A)+S2!A:A", here, false, 0, -1), "SUM(#REF!)+S2!A:A");
    assert_eq!(rename_refs("SUM(S!1:3)", "s", None), "SUM(#REF!)");
    assert_eq!(shift("A1:B2 B1:B9", 1, 0), "A2:B3 B2:B10");
    assert_eq!(areas("S!$A$1:$B$2,S!$C$3"), vec![((0, 0), (1, 1)), ((2, 2), (2, 2))]);
    assert!(areas("OFFSET(A1,1,1)").is_empty());
}

#[test]
fn insert_delete_refs() {
    let me = |s: Option<&str>| s.is_none() || s == Some("S1");
    // A3'ten önce 2 satır ekle.
    assert_eq!(restructure("A1+A3+$B$5+SUM(A2:A4)", me, true, 2, 2), "A1+A5+$B$7+SUM(A2:A6)");
    // Başka sayfaya başvuru değişmez; aynı sayfanın adıyla verilen değişir.
    assert_eq!(restructure("S2!A5+S1!A5", me, true, 0, 1), "S2!A5+S1!A6");
    // Satır 3-4 (dizin 2..4) silinir.
    assert_eq!(restructure("A3+A5+SUM(A1:A4)+SUM(A3:A4)", me, true, 2, -2), "#REF!+A3+SUM(A1:A2)+SUM(#REF!)");
    assert_eq!(restructure("SUM(A3:A9)", me, true, 2, -2), "SUM(A3:A7)");
    // Sütun B ekle.
    assert_eq!(restructure("A1+B1+C1:D2", me, false, 1, 1), "A1+C1+D1:E2");
    assert_eq!(restructure("SUM(A1:C1)", me, false, 1, -1), "SUM(A1:B1)");
}
