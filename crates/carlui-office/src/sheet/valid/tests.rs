//! Bu modül "doğrulama kuralları, kaydırma ve dosyaya gidip gelme doğru mu" sorununu çözüyor.

use super::*;

fn rule(area: Area, kind: &str, op: &str, f1: &str, f2: &str) -> Rule {
    let mut attrs = vec![("type".to_string(), kind.to_string()), ("showErrorMessage".into(), "1".into())];
    if !op.is_empty() {
        attrs.push(("operator".into(), op.into()));
    }
    Rule { areas: vec![area], attrs, f1: f1.into(), f2: f2.into() }
}

fn reload(b: &mut Book) -> Book {
    crate::sheet::xlsx::load(&super::super::xlsx::save(b).unwrap()).unwrap()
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
