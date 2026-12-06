//! Bu modül "kitapta yazma, hesaplama, satır ekleme ve bozuk dosya doğru işliyor mu" sorununu çözüyor.

use super::{lines::set_row_attr, *};

#[test]
fn input_and_recalc() {
    let _lang = crate::test_lang("tr");
    let mut b = Book::new_blank();
    b.set_input(0, 0, 0, "1.234,5");
    assert_eq!(b.sheets[0].get(0, 0).unwrap().v, Val::Num(1234.5));
    b.set_input(0, 1, 0, "10");
    b.set_input(0, 2, 0, "=TOPLA(A1:A2)");
    assert_eq!(b.sheets[0].get(2, 0).unwrap().f.as_deref(), Some("SUM(A1:A2)"));
    assert_eq!(b.sheets[0].get(2, 0).unwrap().v, Val::Num(1244.5));
    b.set_input(0, 1, 0, "20");
    assert_eq!(b.sheets[0].get(2, 0).unwrap().v, Val::Num(1254.5));
    b.set_input(0, 3, 0, "=A4+1");
    assert_eq!(b.sheets[0].get(3, 0).unwrap().v, Val::Err("#CIRC!".into()));
    b.set_input(0, 4, 0, "01.11.2023");
    assert_eq!(b.display(0, 4, 0), "01.11.2023");
    b.set_input(0, 5, 0, "%15");
    assert_eq!(b.display(0, 5, 0), "15%");
    let u = b.paste_tsv(0, 10, 0, "a\tb\r\n1\t2\r\n");
    assert_eq!(b.display(0, 11, 1), "2");
    b.restore(u);
    assert!(b.sheets[0].get(11, 1).is_none());
    assert_eq!(general(0.1 + 0.2), "0,3");
}

#[test]
fn lookup_and_date_functions() {
    let _lang = crate::test_lang("en");
    let mut b = Book::new_blank();
    for (i, (k, v)) in [("apple", "3"), ("pear", "5"), ("plum", "7")].iter().enumerate() {
        b.set_input(0, i as u32, 0, k);
        b.set_input(0, i as u32, 1, v);
    }
    let check = |b: &mut Book, f: &str, want: &str| {
        b.set_input(0, 10, 5, f);
        assert_eq!(b.display(0, 10, 5), want, "{f}");
    };
    check(&mut b, "=VLOOKUP(\"pear\",A1:B3,2,FALSE)", "5");
    check(&mut b, "=DÜŞEYARA(\"plum\";A1:B3;2;0)", "7");
    check(&mut b, "=VLOOKUP(\"kiwi\",A1:B3,2,FALSE)", "#N/A");
    check(&mut b, "=XLOOKUP(\"apple\",A1:A3,B1:B3)", "3");
    check(&mut b, "=XLOOKUP(\"kiwi\",A1:A3,B1:B3,\"none\")", "none");
    check(&mut b, "=INDEX(B1:B3,MATCH(\"plum\",A1:A3,0))", "7");
    check(&mut b, "=MATCH(6,B1:B3)", "2");
    check(&mut b, "=SUMIFS(B1:B3,A1:A3,\"p*\",B1:B3,\">5\")", "7");
    check(&mut b, "=COUNTIFS(A1:A3,\"p*\")", "2");
    check(&mut b, "=AVERAGEIF(A1:A3,\"p*\",B1:B3)", "6");
    check(&mut b, "=SUMPRODUCT(B1:B3,B1:B3)", "83");
    check(&mut b, "=YEAR(DATE(2024,13,1))", "2025");
    check(&mut b, "=DAY(DATE(2024,3,0))", "29");
    check(&mut b, "=TEXT(0.256,\"0.0%\")", "25.6%");
    check(&mut b, "=TRUNC(-2.7)", "-2");
    check(&mut b, "=CEILING(4.1,0.5)", "4.5");
    check(&mut b, "=IFS(B1>4,\"big\",TRUE,\"small\")", "small");
    // Sırasız listede tam eşleşme (0) ve Türkçe ondalık virgül.
    for (i, k) in ["zeta", "alpha", "mid"].iter().enumerate() {
        b.set_input(0, i as u32, 2, k);
    }
    check(&mut b, "=MATCH(\"alpha\",C1:C3,0)", "2");
    check(&mut b, "=YUVARLA(2,345;2)", "2.35");
    check(&mut b, "=YUKARIYUVARLA(2,301;1)", "2.4");
    check(&mut b, "=ROUND(2.345,2)", "2.35");
    b.set_input(0, 11, 0, "=DATE(2024,2,29)");
    assert!(b.display(0, 11, 0).contains("2024"));
}

#[test]
fn insert_and_delete_rows() {
    let _lang = crate::test_lang("en");
    let mut b = Book::new_blank();
    b.set_input(0, 0, 0, "1");
    b.set_input(0, 1, 0, "2");
    b.set_input(0, 2, 0, "=SUM(A1:A2)");
    // 1. satırın altına bir satır.
    let u = b.shift_lines(0, true, 1, 1);
    assert!(b.sheets[0].get(1, 0).is_none());
    assert_eq!(b.sheets[0].get(3, 0).unwrap().f.as_deref(), Some("SUM(A1:A3)"));
    b.set_input(0, 1, 0, "5");
    assert_eq!(b.sheets[0].get(3, 0).unwrap().v, Val::Num(8.0));
    // Geri al: eski hal.
    b.restore(u);
    assert_eq!(b.sheets[0].get(2, 0).unwrap().f.as_deref(), Some("SUM(A1:A2)"));
    assert_eq!(b.sheets[0].get(2, 0).unwrap().v, Val::Num(3.0));
    // İlk satırı sil.
    b.shift_lines(0, true, 0, -1);
    assert_eq!(b.sheets[0].get(1, 0).unwrap().f.as_deref(), Some("SUM(A1:A1)"));
    // Sütun ekle: A → B.
    b.shift_lines(0, false, 0, 1);
    assert_eq!(b.sheets[0].get(0, 1).unwrap().v, Val::Num(2.0));
    assert_eq!(set_row_attr("<row r=\"3\" ht=\"20\">", 7), "<row r=\"7\" ht=\"20\">");
}

/// Küçük harfli başvurular ve boş/metin hücreler formülü bozmamalı.
#[test]
fn typed_formula_forms() {
    let _lang = crate::test_lang("tr");
    let mut b = Book::new_blank();
    b.set_input(0, 0, 0, "3");
    b.set_input(0, 4, 1, "4");
    b.set_input(0, 0, 2, "=a1+b5");
    assert_eq!(b.sheets[0].get(0, 2).unwrap().v, Val::Num(7.0));
    b.set_input(0, 1, 2, "a1+b5=");
    assert_eq!(b.sheets[0].get(1, 2).unwrap().f.as_deref(), Some("A1+B5"));
    assert_eq!(b.sheets[0].get(1, 2).unwrap().v, Val::Num(7.0));
    b.set_input(0, 2, 2, "TOPLA(a1:a2)=");
    assert_eq!(b.sheets[0].get(2, 2).unwrap().f.as_deref(), Some("SUM(A1:A2)"));
    // Boş hücre 0 sayılır.
    b.set_input(0, 3, 2, "a1+z9=");
    assert_eq!(b.sheets[0].get(3, 2).unwrap().v, Val::Num(3.0));
    // Etiketler ve başvurusuz yazılar metin kalır.
    for t in ["Toplam=", "x1=", "2+2=", "a1+=", "="] {
        b.set_input(0, 5, 2, t);
        let c = b.sheets[0].get(5, 2).unwrap();
        assert!(c.f.is_none() && c.v == Val::Str(t.into()), "{t}");
    }
}

/// Kötü niyetli tablo: tersine uzun zincir, aşırı derin formül, dev aralık.
/// Hiçbiri süreci düşürmemeli.
#[test]
fn hostile_book() {
    let mut b = Book::new_blank();
    let n = 30_000u32;
    for r in 0..n {
        let f = if r + 1 < n { format!("A{}+1", r + 2) } else { "1".into() };
        b.sheets[0].cells.insert((r, 0), Cell { f: Some(f), ..Default::default() });
    }
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    b.sheets[0].cells.insert((0, 1), Cell { f: Some(deep), ..Default::default() });
    b.sheets[0].cells.insert((1_048_575, 16_383), Cell { v: Val::Num(1.0), ..Default::default() });
    b.sheets[0].cells.insert((1, 1), Cell { f: Some("COUNTBLANK(A1:XFD1048576)".into()), ..Default::default() });
    b.recalc();
    assert_eq!(b.sheets[0].get(0, 0).unwrap().v, Val::Num(n as f64));
    assert!(matches!(b.sheets[0].get(0, 1).unwrap().v, Val::Err(_)));
    // Dev aralık 17 milyar hücre açmadan biter (sonuç önemli değil).
    assert!(b.sheets[0].get(1, 1).is_some());
}
