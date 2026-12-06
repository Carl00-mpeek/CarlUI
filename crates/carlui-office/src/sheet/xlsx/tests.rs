//! Bu modül "xlsx okuyup yazınca veri ve koşullu biçim aynı kalıyor mu" sorununu çözüyor.

use super::*;

#[test]
fn new_book_roundtrip() {
    let _lang = crate::test_lang("en");
    let mut b = Book::new_blank();
    b.set_input(0, 0, 0, "Ürün");
    b.set_input(0, 0, 1, "5");
    b.set_input(0, 1, 1, "7");
    b.set_input(0, 2, 1, "=SUM(B1:B2)");
    b.set_input(0, 3, 1, "15%");
    b.add_sheet();
    b.set_input(1, 0, 0, "ikinci");
    let bytes = save(&mut b).unwrap();
    let r = load(&bytes).unwrap();
    assert_eq!(r.sheets.len(), 2);
    assert_eq!(r.sheets[0].get(0, 0).unwrap().v, Val::Str("Ürün".into()));
    assert_eq!(r.sheets[0].get(2, 1).unwrap().f.as_deref(), Some("SUM(B1:B2)"));
    assert_eq!(r.sheets[0].get(2, 1).unwrap().v, Val::Num(12.0));
    assert_eq!(r.display(0, 3, 1), "15%");
    assert_eq!(r.sheets[1].get(0, 0).unwrap().v, Val::Str("ikinci".into()));
    // Dokunmadan yeniden kaydetmek aynı sayfa XML'ini verir.
    let mut r2 = r.clone();
    let again = save(&mut r2).unwrap();
    let z1 = Zip::parse(&bytes).unwrap();
    let z2 = Zip::parse(&again).unwrap();
    assert_eq!(z1.read_str("xl/worksheets/sheet1.xml"), z2.read_str("xl/worksheets/sheet1.xml"));
}

#[test]
fn shared_formula_expand() {
    let mut sh = Sheet::new("S");
    let src = r#"<worksheet><sheetData><row r="1" spans="1:2"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B2" si="0">A1*2</f><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><f t="shared" si="0"/><v>6</v></c></row></sheetData></worksheet>"#;
    load_sheet(src, &[], &mut sh, &[]);
    assert_eq!(sh.get(1, 1).unwrap().f.as_deref(), Some("A2*2"));
    assert_eq!(sh.rows[&0], "<row r=\"1\">");
}

#[test]
fn conditional_format_roundtrip() {
    let _lang = crate::test_lang("en");
    let mut b = Book::new_blank();
    for (i, v) in ["5", "12", "12", "30", "abc"].iter().enumerate() {
        b.set_input(0, i as u32, 0, v);
    }
    let area = ((0, 0), (4, 0));
    b.sheets[0].cf = vec![
        cf::Rule { areas: vec![area], kind: cf::Kind::Gt(10.0), fx: cf::RED },
        cf::Rule { areas: vec![area], kind: cf::Kind::Dup(false), fx: cf::YELLOW },
        cf::Rule { areas: vec![((0, 0), (3, 0))], kind: cf::Kind::Bar(0x638EC6), fx: cf::Fx::default() },
        cf::Rule { areas: vec![area], kind: cf::Kind::Text("ab".into()), fx: cf::GREEN },
    ];
    b.sheets[0].cf_dirty = true;
    let bytes = save(&mut b).unwrap();
    let r = load(&bytes).unwrap();
    assert_eq!(r.sheets[0].cf.len(), 4);
    assert_eq!(r.sheets[0].cf[0].kind, cf::Kind::Gt(10.0));
    assert_eq!(r.sheets[0].cf[0].fx, cf::RED);
    assert_eq!(r.sheets[0].cf[1].fx, cf::YELLOW);
    assert_eq!(r.sheets[0].cf[2].kind, cf::Kind::Bar(0x638EC6));
    assert_eq!(r.sheets[0].cf[3].kind, cf::Kind::Text("ab".into()));
    let st = cf::prepare(&r, 0);
    // 12 hem >10 (kırmızı) hem yinelenen; önce gelen kural baskın.
    assert_eq!(cf::effect(&r, 0, &st, 1, 0).fill, cf::RED.fill);
    assert_eq!(cf::effect(&r, 0, &st, 0, 0).fill, None);
    assert_eq!(cf::effect(&r, 0, &st, 4, 0).fill, cf::GREEN.fill);
    assert!(cf::effect(&r, 0, &st, 3, 0).bar.is_some_and(|(t, _)| (t - 1.0).abs() < 1e-6));

    // Tanınmayan kural (formül) olduğu gibi korunur; sayfa düzeni sırası doğru.
    let z = Zip::parse(&bytes).unwrap();
    let sheet = z.read_str("xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.find("<conditionalFormatting").unwrap() < sheet.find("<pageMargins").unwrap());
    let raw = r#"<cfRule type="expression" dxfId="0" priority="9"><formula>MOD(ROW(),2)=0</formula></cfRule>"#;
    let src = sheet.replacen("<cfRule type=\"cellIs\"", &format!("{raw}<cfRule type=\"cellIs\""), 1);
    let mut z2 = z.clone();
    z2.set("xl/worksheets/sheet1.xml", src.into_bytes());
    let mut r2 = load(&z2.to_bytes()).unwrap();
    assert_eq!(r2.sheets[0].cf.len(), 5);
    assert!(matches!(r2.sheets[0].cf[4].kind, cf::Kind::Raw(_)));
    r2.sheets[0].cf.remove(0);
    r2.sheets[0].cf_dirty = true;
    let again = save(&mut r2).unwrap();
    let s3 = Zip::parse(&again).unwrap().read_str("xl/worksheets/sheet1.xml").unwrap();
    assert!(s3.contains("MOD(ROW(),2)=0"));
    assert!(!s3.contains("greaterThan"));
    assert_eq!(r2.sheets[0].cf.len(), 4);
}

#[test]
fn conditional_format_shift() {
    let mut b = Book::new_blank();
    b.sheets[0].cf = vec![cf::Rule { areas: vec![((1, 0), (5, 0))], kind: cf::Kind::Gt(1.0), fx: cf::RED }];
    b.shift_lines(0, true, 0, 2);
    assert_eq!(b.sheets[0].cf[0].areas, vec![((3, 0), (7, 0))]);
    b.shift_lines(0, false, 0, -1);
    assert!(b.sheets[0].cf.is_empty());
}

/// styles.xml isteğe bağlıdır: olmayan dosyada da biçim ve koşullu biçim kaydedilir.
#[test]
fn missing_styles_part_is_created() {
    let _lang = crate::test_lang("en");
    let mut b = Book::new_blank();
    b.set_input(0, 0, 0, "1");
    let mut z = Zip::parse(&save(&mut b).unwrap()).unwrap();
    z.remove("xl/styles.xml");
    for p in ["[Content_Types].xml", "xl/_rels/workbook.xml.rels"] {
        let s = z.read_str(p).unwrap();
        let root = xml::parse(&s).unwrap();
        let cut = root.children.iter().filter(|c| s[c.start..c.end].contains("styles.xml")).map(|c| (c.start, c.end, String::new())).collect();
        z.set(p, xml::splice(&s, cut).into_bytes());
    }
    let mut b = load(&z.to_bytes()).unwrap();
    b.set_input(0, 1, 0, "15%");
    b.sheets[0].cf = vec![cf::Rule { areas: vec![((0, 0), (5, 0))], kind: cf::Kind::Gt(0.0), fx: cf::RED }];
    b.sheets[0].cf_dirty = true;
    let bytes = save(&mut b).unwrap();
    let r = load(&bytes).unwrap();
    assert_eq!(r.display(0, 1, 0), "15%");
    assert_eq!(r.sheets[0].cf.len(), 1);
    let z = Zip::parse(&bytes).unwrap();
    assert_eq!(z.read_str("[Content_Types].xml").unwrap().matches("/xl/styles.xml").count(), 1);
    assert_eq!(z.read_str("xl/_rels/workbook.xml.rels").unwrap().matches("styles.xml").count(), 1);
}
