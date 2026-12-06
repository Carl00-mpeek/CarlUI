use super::super::{formula, names, view::{SheetView, MAX_C}, xlsx, Book, Cell, Val};
use super::{
    cut::{fit_percent, split},
    draw::marks,
    menu::PAGE_NO,
    Setup, NARROW,
};

fn filled(rows: u32, cols: u32) -> SheetView {
    let mut b = Book::new_blank();
    for r in 0..rows {
        for c in 0..cols {
            b.put(0, r, c, Cell { v: Val::Num((r * cols + c) as f64), ..Default::default() });
        }
    }
    SheetView::new(b)
}

#[test]
fn rows_split_and_titles_repeat() {
    let items: Vec<(u32, f32)> = (0..10).map(|i| (i, 20.0)).collect();
    assert_eq!(split(&items, None, 0.0, 100.0), vec![(false, 0..5), (false, 5..10)]);
    assert_eq!(split(&items, Some((0, 0)), 20.0, 100.0), vec![(false, 0..5), (true, 5..9), (true, 9..10)]);
    // Sayfadan büyük öğe kendi sayfasında kalır, sonsuz döngü olmaz.
    assert_eq!(split(&[(0, 300.0), (1, 20.0)], None, 0.0, 100.0).len(), 2);
    assert_eq!(fit_percent(&items, None, 0.0, 100.0, 1), 50);
    assert_eq!(fit_percent(&items, None, 0.0, 100.0, 0), 100);
}

#[test]
fn pages_follow_the_setup() {
    let mut v = filled(100, 12);
    // A4 dikeye 10 sütun (64 px) ve 48 satır (20 px) sığar.
    let c = v.cuts();
    assert_eq!((c.len(), c[0].cols.len(), c[0].rows.len()), (6, 10, 48));
    assert_eq!(c[1].rows[0].0, 48);
    v.book.sheets[0].page.fit = Some((1, 0));
    assert!(v.cuts().iter().all(|x| x.cols.len() == 12));
    v.book.sheets[0].page.fit = Some((1, 1));
    assert_eq!(v.cuts().len(), 1);
    v.book.sheets[0].page.fit = None;
    v.set_titles(true, Some((0, 1)));
    let c = v.cuts();
    assert_eq!((c[1].rows[0].0, c[1].rows[1].0, c[1].rows[2].0, c[1].head), (0, 1, 48, (0, 2)));
    v.set_print_name(names::AREA, Some("S!$B$2:$C$4,S!$F:$F".into()));
    let c = v.cuts();
    assert_eq!((c.len(), c[0].cols[0].0, c[0].rows.len(), c[1].cols.len()), (4, 1, 3, 1));
    assert_eq!((v.undo.len(), v.zoom), (2, 1.0));
    assert!(SheetView::new(Book::new_blank()).cuts().is_empty());
}

#[test]
fn long_text_widens_the_area() {
    let mut b = Book::new_blank();
    b.put(0, 0, 0, Cell { v: Val::Str("yandaki boş sütunlara taşan uzun bir başlık".into()), ..Default::default() });
    let c = SheetView::new(b).cuts();
    assert!(c[0].cols.len() > 2, "{}", c[0].cols.len());
}

#[test]
fn setup_and_names_round_trip() {
    let mut v = filled(3, 2);
    let want = Setup { landscape: true, paper: 8, scale: 100, fit: Some((1, 0)), margins: NARROW, lines: true, header: "&LRapor&R&D".into(), footer: PAGE_NO.into() };
    v.book.sheets[0].page = want.clone();
    v.book.sheets[0].page_dirty = true;
    v.set_titles(true, Some((0, 0)));
    v.set_titles(false, Some((0, 1)));
    let name = formula::quote_sheet(&v.book.sheets[0].name);
    v.set_print_name(names::AREA, Some(format!("{name}!$A$1:$B$3")));
    let bytes = xlsx::save(&mut v.book).unwrap();
    let mut b = xlsx::load(&bytes).unwrap();
    assert_eq!(b.sheets[0].page, want);
    assert_eq!(b.sheet_name(0, names::TITLES).unwrap().refers, format!("{name}!$A:$B,{name}!$1:$1"));
    // Şemadaki sıra.
    let z = crate::zip::Zip::parse(&bytes).unwrap();
    let in_order = |x: &str, keys: &[&str]| {
        let at: Vec<usize> = keys.iter().map(|k| x.find(k).unwrap_or_else(|| panic!("{k}: {x}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{x}");
    };
    in_order(&z.read_str(&b.sheets[0].part).unwrap(), &["<sheetPr>", "<sheetData", "<printOptions", "<pageMargins", "<pageSetup", "<headerFooter"]);
    in_order(&z.read_str("xl/workbook.xml").unwrap(), &["</sheets>", "<definedNames>"]);

    // Satır eklenince alan da başlık da kayar; sayfa adı değişince ardından gider.
    b.shift_lines(0, true, 0, 2);
    assert_eq!(b.sheet_name(0, names::AREA).unwrap().refers, format!("{name}!$A$3:$B$5"));
    assert_eq!(b.name_areas(0, names::TITLES)[1], ((2, 0), (2, MAX_C)));
    b.rename_sheet(0, "Yıl sonu").unwrap();
    b.sheets[0].page = Setup::default();
    b.sheets[0].page_dirty = true;
    let mut b = xlsx::load(&xlsx::save(&mut b).unwrap()).unwrap();
    assert_eq!(b.sheets[0].page, Setup::default());
    assert_eq!(b.sheet_name(0, names::AREA).unwrap().refers, "'Yıl sonu'!$A$3:$B$5");

    // Sayfa silinince adları gider, sonrakinin dizini kayar; geri alınca hepsi döner.
    b.add_sheet();
    let second = formula::quote_sheet(&b.sheets[1].name);
    b.set_sheet_name(1, names::AREA, Some(format!("{second}!$A$1:$A$2")));
    let u = b.delete_sheet(0).unwrap();
    assert_eq!((b.names.len(), b.names[0].local), (1, Some(0)));
    b.restore(u);
    assert_eq!(b.names.len(), 3);
    // Başlık satırı silinince yazdırma adı da kalkar.
    b.shift_lines(0, true, 0, -10);
    assert!(b.sheet_name(0, names::AREA).is_none());
}

#[test]
fn header_codes() {
    assert_eq!(marks("&L&\"Arial,Bold\"&14Rapor&C&P / &N&R&K00FF00&A && co", 2, 5, "Satış"), ["Rapor".to_string(), "2 / 5".into(), "Satış & co".into()]);
    assert_eq!(marks("düz", 1, 1, "")[1], "düz");
}

#[test]
fn sheet_becomes_pdf() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    if !crate::print::has_printer("Microsoft Print to PDF") {
        return;
    }
    let mut v = filled(60, 5);
    let s = &mut v.book.sheets[0].page;
    (s.landscape, s.lines, s.footer) = (true, true, PAGE_NO.into());
    let b = crate::print::to_pdf(&mut v, "sınama").unwrap();
    let s = crate::pdf::sizes(&b).unwrap();
    assert_eq!(s.len(), 2);
}
