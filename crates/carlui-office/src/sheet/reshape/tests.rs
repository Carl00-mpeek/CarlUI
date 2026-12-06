//! Metni bölme, temizleme ve özel yapıştırma testleri.

use super::{special::Paste, split::pieces, tidy::*, *};
use crate::sheet::{xlsx, Sheet};

fn book(cells: &[(&str, &str)]) -> Book {
    let mut b = Book { sheets: vec![Sheet::new("S")], ..Default::default() };
    for (at, v) in cells {
        set(&mut b, at, v);
    }
    b
}

fn at(a: &str) -> (u32, u32) {
    let (c, r, ..) = formula::parse_ref(a).unwrap();
    (r, c)
}

fn set(b: &mut Book, a: &str, v: &str) {
    let (r, c) = at(a);
    b.set_input(0, r, c, v);
}

fn val(b: &Book, a: &str) -> Val {
    let (r, c) = at(a);
    b.sheets[0].get(r, c).map(|x| x.v.clone()).unwrap_or_default()
}

fn f(b: &Book, a: &str) -> Option<String> {
    let (r, c) = at(a);
    b.sheets[0].get(r, c).and_then(|x| x.f.clone())
}

fn s(x: &str) -> Val {
    Val::Str(x.into())
}

#[test]
fn pieces_respects_quotes_and_spaces() {
    assert_eq!(pieces("a, \"b, c\" ,d", ","), ["a", "b, c", "d"]);
    assert_eq!(pieces("5\" boru,x", ","), ["5\" boru", "x"]);
    assert_eq!(pieces("\"açık,x", ","), ["\"açık", "x"]);
    assert_eq!(pieces("\"a\"\"b\",c", ","), ["a\"b", "c"]);
    assert_eq!(pieces("Ali  Veli Can", " "), ["Ali", "Veli", "Can"]);
    assert_eq!(pieces("a--b", "--"), ["a", "b"]);
    assert_eq!(pieces("a,,b", ","), ["a", "", "b"]);
}

#[test]
fn split_writes_types_and_undoes() {
    let mut b = book(&[("A1", "Ali;12;=1+1"), ("A2", "tek"), ("A3", "x;y"), ("B3", "dolu"), ("E1", "=B1*2")]);
    assert_eq!(b.split_size(0, (0, 2), 0, ";"), (3, 1));
    let u = b.split_text(0, (0, 2), 0, ";");
    assert_eq!((val(&b, "A1"), val(&b, "B1"), val(&b, "C1")), (s("Ali"), Val::Num(12.0), s("=1+1")));
    assert_eq!(f(&b, "C1"), None);
    assert_eq!(val(&b, "E1"), Val::Num(24.0));
    assert_eq!((val(&b, "A2"), val(&b, "B3")), (s("tek"), s("y")));
    b.restore(u);
    assert_eq!((val(&b, "A1"), val(&b, "B1"), val(&b, "B3")), (s("Ali;12;=1+1"), Val::Empty, s("dolu")));
}

#[test]
fn tidy_text_and_numbers() {
    assert_eq!(tidy("\u{A0} a \u{200B} b\t\r\n c  d "), "a b\nc d");
    assert_eq!(as_number(" 42\u{A0}"), Some(Val::Num(42.0)));
    for keep in ["00532", "1234567890123456", "abc", "", "+90555"] {
        assert_eq!(as_number(keep), None, "{keep}");
    }
    let mut b = book(&[("B1", "=1+1")]);
    b.put(0, 0, 0, Cell { v: s(" 5 "), ..Default::default() });
    let all = ((0, 0), (5, 5));
    assert_eq!(b.text_to_numbers(0, all).0, 1);
    assert_eq!(val(&b, "A1"), Val::Num(5.0));
    assert_eq!(b.tidy_text(0, all).0, 0);
}

#[test]
fn paste_values_formulas_formats() {
    let mut b = book(&[("A1", "2"), ("B1", "=A1*3"), ("A2", "10")]);
    let c = b.clip(0, (0, 1), (0, 1), false);
    b.paste_special(0, (1, 1), &c, (1, 1), Paste::Values);
    assert_eq!((val(&b, "B2"), f(&b, "B2")), (Val::Num(6.0), None));
    b.paste_special(0, (1, 1), &c, (1, 1), Paste::Formulas);
    assert_eq!((val(&b, "B2"), f(&b, "B2").as_deref()), (Val::Num(30.0), Some("A2*3")));
    // Tarih değeri "Genel" hücreye kendi biçimiyle gelir; yalnız biçim değeri bozmaz.
    set(&mut b, "D1", "01.02.2024");
    let d = b.clip(0, (0, 3), (0, 3), false);
    b.paste_special(0, (5, 0), &d, (2, 1), Paste::Values);
    assert_eq!(b.display(0, 6, 0), b.display(0, 0, 3));
    b.paste_special(0, (0, 0), &d, (1, 1), Paste::Formats);
    assert_eq!(val(&b, "A1"), Val::Num(2.0));
    assert_eq!(b.sheets[0].get(0, 0).unwrap().s, b.sheets[0].get(0, 3).unwrap().s);
}

#[test]
fn paste_transposed() {
    let mut b = book(&[("A1", "1"), ("B1", "2"), ("C1", "=A1+B1+$A$1"), ("A2", "x")]);
    let c = b.clip(0, (0, 0), (1, 2), false).transposed();
    assert_eq!(c.size(), (3, 2));
    let u = b.paste_special(0, (4, 4), &c, (1, 1), Paste::Transpose);
    assert_eq!((val(&b, "E5"), val(&b, "E6"), val(&b, "F5")), (Val::Num(1.0), Val::Num(2.0), s("x")));
    assert_eq!(f(&b, "E7").as_deref(), Some("E5+E6+$A$1"));
    assert_eq!(val(&b, "E7"), Val::Num(4.0));
    b.restore(u);
    assert_eq!(val(&b, "E5"), Val::Empty);
}

#[test]
fn paste_math() {
    let mut b = book(&[("A1", "10"), ("A2", "metin"), ("A3", "=A1*2"), ("C1", "5"), ("C2", "0")]);
    let five = b.clip(0, (0, 2), (0, 2), false);
    b.paste_special(0, (0, 0), &five, (4, 1), Paste::Math('+'));
    assert_eq!((val(&b, "A1"), val(&b, "A2"), val(&b, "A3"), val(&b, "A4")), (Val::Num(15.0), s("metin"), Val::Num(35.0), Val::Num(5.0)));
    let zero = b.clip(0, (1, 2), (1, 2), false);
    b.paste_special(0, (0, 0), &zero, (1, 1), Paste::Math('/'));
    assert_eq!(val(&b, "A1"), Val::Err("#DIV/0!".into()));
}

#[test]
fn outside_text_becomes_clip() {
    let c = Clip::from_text("1\tb\r\n\t3\r\n");
    assert_eq!(c.size(), (2, 2));
    assert_eq!(c.cells[0][0].as_ref().unwrap().v, Val::Num(1.0));
    assert!(c.cells[1][0].is_none());
}

#[test]
fn text_functions() {
    let mut b = book(&[("A1", "elma-armut-elma"), ("A2", "x"), ("A4", "y")]);
    for (src, want) in [
        ("=YERİNEKOY(A1;\"elma\";\"muz\")", s("muz-armut-muz")),
        ("=YERİNEKOY(A1;\"elma\";\"muz\";2)", s("elma-armut-muz")),
        ("=BUL(\"armut\";A1)", Val::Num(6.0)),
        ("=BUL(\"Armut\";A1)", Val::Err("#VALUE!".into())),
        ("=MBUL(\"A?MUT\";A1)", Val::Num(6.0)),
        ("=BUL(\"elma\";A1;2)", Val::Num(12.0)),
        ("=DEĞİŞTİR(A1;1;4;\"kiraz\")", s("kiraz-armut-elma")),
        ("=YAZIM.DÜZENİ(\"istanbul IĞDIR\")", s("İstanbul Iğdır")),
        ("=YİNELE(\"ab\";3)", s("ababab")),
        ("=YİNELE(\"ab\";1e9)", Val::Err("#VALUE!".into())),
        ("=ÖZDEŞ(\"a\";\"A\")", Val::Bool(false)),
        ("=METİNBİRLEŞTİR(\"-\";DOĞRU;A2:A4)", s("x-y")),
        ("=METİNBİRLEŞTİR(\"-\";YANLIŞ;A2:A4)", s("x--y")),
        ("=KIRP(\"  a   b \")", s("a b")),
        ("=TEMİZ(A9)", s("")),
    ] {
        set(&mut b, "H1", src);
        assert_eq!(val(&b, "H1"), want, "{src}");
    }
}

#[test]
fn new_functions_carry_prefix_in_file() {
    assert_eq!(formula::to_file("IFS(A1>1,XLOOKUP(1,A:A,B:B))"), "_xlfn.IFS(A1>1,_xlfn.XLOOKUP(1,A:A,B:B))");
    assert_eq!(formula::from_file("_xlfn._xlws.FILTER(A1:A3,B1:B3)"), "FILTER(A1:A3,B1:B3)");
    assert_eq!(formula::from_file("_xlfn.BILINMEYEN(A1)"), "_xlfn.BILINMEYEN(A1)");
    let mut b = Book::new_blank();
    set(&mut b, "A1", "=ARALIKBİRLEŞTİR(\"a\";\"b\")");
    let bytes = xlsx::save(&mut b).unwrap();
    let z = crate::zip::Zip::parse(&bytes).unwrap();
    let xml = z.read_str("xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains("<f>_xlfn.CONCAT("));
    assert_eq!(f(&xlsx::load(&bytes).unwrap(), "A1").as_deref(), Some("CONCAT(\"a\",\"b\")"));
}
