//! Bozma (fuzz) için ortak parçalar: örnek dosyalar ve her okuyucuyu
//! uygulamadaki gibi çalıştıran işlevler. Hem kararlı Rust'taki
//! `fuzz_smoke` testi hem de `fuzz/` altındaki libFuzzer hedefleri bunları
//! kullanır; böylece ikisi aynı yolları dener ve örnekler tek yerde durur.
//!
//! Zip içindeki XML'i bayt bayt bozmak çoğunlukla sıkıştırmayı bozar ve
//! okuyucuya hiç ulaşmaz. `with_part` bu yüzden örnek zip'in bir parçasını
//! verilen baytlarla değiştirip zip'i yeniden kurar.

use crate::{doc, pdf, sheet, slides, xml, zip::Zip};

/// Formül, tarih ve hücre biçimi dallarını açan küçük bir çalışma kitabı.
pub fn xlsx_sample() -> Vec<u8> {
    let mut b = sheet::Book::new_blank();
    b.set_input(0, 0, 0, "Ad");
    b.set_input(0, 0, 1, "12,5");
    b.set_input(0, 1, 0, "=SUM(B1:B3)*2");
    b.set_input(0, 1, 1, "01.02.2024");
    b.set_input(0, 2, 1, "=IF(B1>3;\"çok\";VLOOKUP(A1;A1:B2;2;FALSE))");
    b.set_input(0, 3, 3, "%45");
    let s = b.add_sheet();
    b.set_input(s, 0, 0, "=Sayfa1!B1+1");
    b.recalc();
    sheet::xlsx::save(&mut b).expect("xlsx kaydedilmeli")
}

/// Biçem, liste, tablo, sekme ve sayfa kırılması olan bir belge.
pub fn docx_sample() -> Vec<u8> {
    let mut d = doc::save::blank();
    let bytes = doc::save::save(&mut d).expect("docx kaydedilmeli");
    let mut z = Zip::parse(&bytes).expect("boş docx açılmalı");
    z.set(
        "word/document.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/><w:jc w:val="center"/></w:pPr><w:r><w:rPr><w:b/><w:i/><w:sz w:val="32"/><w:color w:val="FF0000"/></w:rPr><w:t xml:space="preserve">Başlık &amp; metin</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:spacing w:before="120" w:after="240" w:line="360"/><w:ind w:left="720" w:hanging="360"/></w:pPr><w:r><w:t>madde</w:t></w:r><w:r><w:tab/><w:t>sekme</w:t><w:br/><w:t>satır</w:t></w:r></w:p><w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>hücre</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>"#
            .as_bytes()
            .to_vec(),
    );
    z.to_bytes()
}

/// İki slaytlı en küçük geçerli sunu.
pub fn pptx_sample() -> Vec<u8> {
    slides::roundtrip::sample()
}

/// Zip biçimli örnekler: (ad, dosya).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Xlsx,
    Docx,
    Pptx,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Xlsx, Kind::Docx, Kind::Pptx];

    pub fn sample(self) -> Vec<u8> {
        match self {
            Kind::Xlsx => xlsx_sample(),
            Kind::Docx => docx_sample(),
            Kind::Pptx => pptx_sample(),
        }
    }

    /// Dosyayı açar ve açılınca uygulamanın ilk yaptığını yapar (hesapla,
    /// sayfala, hücre göster).
    pub fn exercise(self, d: &[u8]) {
        match self {
            Kind::Xlsx => xlsx(d),
            Kind::Docx => docx(d),
            Kind::Pptx => {
                let _ = slides::pptx::load(d);
            }
        }
    }
}

pub fn xlsx(d: &[u8]) {
    if let Ok(mut b) = sheet::xlsx::load(d) {
        b.recalc();
        for sh in 0..b.sheets.len() {
            let (r, c) = b.sheets[sh].extent();
            for (r, c) in [(0, 0), (r.min(3), c.min(3))] {
                let _ = b.display(sh, r, c);
            }
        }
    }
}

pub fn docx(d: &[u8]) {
    if let Ok(doc) = doc::docx::load(d) {
        let _ = doc::layout::Geo::new(&doc, 1.0);
    }
}

/// Örnek zip'in `pick`'inci parçasını (parça sayısına göre mod) `data` ile
/// değiştirip zip'i yeniden kurar; parça adını da döndürür.
pub fn with_part(sample: &[u8], pick: usize, data: &[u8]) -> (String, Vec<u8>) {
    let mut z = Zip::parse(sample).expect("örnek zip açılmalı");
    let mut names: Vec<String> = z.names().map(str::to_string).collect();
    names.sort();
    let part = names[pick % names.len()].clone();
    z.set(&part, data.to_vec());
    (part, z.to_bytes())
}

/// Dosyanın kendisi: zip merkez dizini, CFB (xls) başlığı, PDF xref'i. Her
/// okuyucu aynı baytları dener.
pub fn whole_file(d: &[u8]) {
    let _ = Zip::parse(d).map(|z| z.names().count());
    let _ = sheet::xlsx::load(d);
    let _ = sheet::xls::load(d);
    let _ = doc::docx::load(d);
    let _ = slides::pptx::load(d);
    if let Ok(mut p) = pdf::edit::load(d) {
        let _ = pdf::edit::save(&mut p);
    }
}

/// Metin ayrıştırıcıları: formül, XML, CSV, hücre girdisi, tarih, sayı biçimi.
pub fn text(d: &[u8]) {
    let s = String::from_utf8_lossy(d);
    let _ = sheet::formula::parse(&s);
    let _ = sheet::formula::normalize(&s);
    let _ = sheet::formula::shift(&s, -3, 1_000_000);
    let _ = sheet::formula::parse_ref(&s);
    let _ = xml::parse(&s);
    let _ = sheet::csv::load(d);
    let _ = sheet::parse_input(&s);
    let _ = sheet::parse_date(&s);
    for v in [0.0, -1.5, 1e15, f64::NAN, 45000.25] {
        let _ = sheet::numfmt::format(v, &s, false);
    }
    let _ = sheet::numfmt::is_date(&s);
}
