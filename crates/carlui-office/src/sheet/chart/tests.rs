//! Bu modül "grafik aralıkları, eksen adımları ve dosyaya gidip gelme doğru mu" sorununu çözüyor.

use super::*;

#[test]
fn rng_parse_and_ref() {
    let r = Rng::parse("'Sat''is'!$B$2:$B$13").unwrap();
    assert_eq!((r.sheet.as_deref(), r.r0, r.c0, r.r1, r.c1), (Some("Sat'is"), 1, 1, 12, 1));
    assert_eq!(r.to_ref("x"), "'Sat''is'!$B$2:$B$13");
    let r = Rng::parse("Sheet1!A1").unwrap();
    assert_eq!(r.to_ref("x"), "'Sheet1'!$A$1");
    assert!(Rng::parse("(Sheet1!A1,Sheet1!A3)").is_none());
}

#[test]
fn rel_targets() {
    assert_eq!(rel_target("xl/drawings/drawing1.xml", "xl/charts/chart1.xml"), "../charts/chart1.xml");
    assert_eq!(rel_target("xl/worksheets/sheet1.xml", "xl/drawings/drawing1.xml"), "../drawings/drawing1.xml");
}

#[test]
fn xlsx_roundtrip() {
    let _lang = crate::test_lang("en");
    let mut b = Book::new_blank();
    for (r, row) in [["Ay", "Gelir", "Gider"], ["Oca", "10", "4"], ["Şub", "12", "6"], ["Mar", "9", "7"]].iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            b.set_input(0, r as u32, c as u32, v);
        }
    }
    let ch = from_selection(&b, 0, (0, 0), (3, 2), Kind::Column).unwrap();
    assert_eq!(ch.series.len(), 2);
    assert_eq!(ch.series[0].cat, Some(Rng::new("Sheet1", 1, 0, 3, 0)));
    b.sheets[0].charts.push(ch);
    b.sheets[0].charts_dirty = true;
    let bytes = xlsx::save(&mut b).unwrap();
    let z = Zip::parse(&bytes).unwrap();
    assert!(z.has("xl/charts/chart1.xml") && z.has("xl/drawings/drawing1.xml"));
    assert_eq!(b.sheets[0].charts.len(), 1);
    let d = data(&b, 0, &b.sheets[0].charts[0]);
    assert_eq!(d.cats, vec!["Oca", "Şub", "Mar"]);
    assert_eq!(d.series[1].0, "Gider");
    assert_eq!(d.series[0].1, vec![Some(10.0), Some(12.0), Some(9.0)]);
    // Tür ve konum değişir; parça sayısı aynı kalır.
    b.sheets[0].charts[0].kind = Kind::Line;
    b.sheets[0].charts[0].from.c += 1;
    b.sheets[0].charts[0].title = Some("Özet".into());
    b.sheets[0].charts_dirty = true;
    let bytes = xlsx::save(&mut b).unwrap();
    let z = Zip::parse(&bytes).unwrap();
    assert!(!z.has("xl/charts/chart2.xml"));
    let c = &b.sheets[0].charts[0];
    assert_eq!((c.kind, c.title.as_deref(), c.from.c), (Kind::Line, Some("Özet"), 5));
    // Satır ekleyince aralıklar kayar.
    b.shift_lines(0, true, 0, 1);
    assert_eq!(b.sheets[0].charts[0].series[0].val.r0, 2);
    // Silinince parçalar da gider.
    b.sheets[0].charts.clear();
    b.sheets[0].charts_dirty = true;
    let bytes = xlsx::save(&mut b).unwrap();
    let z = Zip::parse(&bytes).unwrap();
    assert!(!z.has("xl/charts/chart1.xml"));
    assert!(!z.read_str("[Content_Types].xml").unwrap().contains("chart"));
}

#[test]
fn nice_ticks() {
    assert_eq!(ticks(3.0, 97.0), (0.0, 100.0, 20.0));
    assert_eq!(ticks(-12.0, 40.0), (-20.0, 40.0, 20.0));
}
