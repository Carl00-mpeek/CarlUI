//! Office'in dosya okuyucuları için kararlı (stable) Rust'ta çalışan bozma
//! testi: xlsx, xls, csv, docx, pptx, PDF ve bunların altındaki zip, XML ve
//! formül ayrıştırıcıları.
//!
//! Zip içindeki bir girdiyi bayt bayt bozmak çoğunlukla sıkıştırmayı bozar ve
//! ayrıştırıcıya hiç ulaşmaz. Bu yüzden iki yol var: (1) dosyanın kendisini
//! bozmak (zip/CFB/PDF yapısı), (2) zip içindeki bir XML parçasını bozup zip'i
//! yeniden kurmak (asıl okuyucular). Beklenen tek şey: panik yok, sonsuz döngü
//! yok. Ayrıştırma, uygulamadaki gibi `guard::deep` içinde çalışır.
//!
//! Tohum sabit, sonuç her çalıştırmada aynı. Daha uzun bir tarama:
//! `$env:CARLUI_FUZZ_ROUNDS = "50000"` + `cargo test -p carlui-office --release fuzz_smoke`.

use crate::{doc, guard, pdf, sheet, slides, xml, zip::Zip};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

/// XML, formül ve CSV ayrıştırıcılarının özel anlam verdiği baytlar.
const INTERESTING: &[u8] = b"<>/=\"'&;#:!$()[]{},.%-+*^ \n\r\t\x00\xff0123456789ARCEx";

fn mutate(rng: &mut Rng, seed: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(seed);
    for _ in 0..1 + rng.below(6) {
        let len = out.len();
        match rng.below(7) {
            0 if len > 0 => {
                let i = rng.below(len);
                out[i] ^= 1 << rng.below(8);
            }
            1 if len > 0 => {
                let i = rng.below(len);
                out[i] = INTERESTING[rng.below(INTERESTING.len())];
            }
            2 => {
                let i = rng.below(len + 1);
                out.insert(i, INTERESTING[rng.below(INTERESTING.len())]);
            }
            3 if len > 0 => {
                let a = rng.below(len);
                let b = (a + 1 + rng.below(32)).min(len);
                out.drain(a..b);
            }
            4 => out.truncate(rng.below(len + 1)),
            5 if len > 0 => {
                // Parça çoğalt: iç içe etiketler, uzun satırlar, tekrar eden öğeler.
                let a = rng.below(len);
                let b = (a + 1 + rng.below(96)).min(len);
                let chunk = out[a..b].to_vec();
                let at = rng.below(out.len() + 1);
                for _ in 0..1 + rng.below(4) {
                    out.splice(at..at, chunk.iter().copied());
                }
            }
            _ => {
                // Sayıyı uç değerle değiştir (boyut, indeks, satır/sütun).
                if let Some(i) = out.iter().position(|b| b.is_ascii_digit()).map(|p| (p + rng.below(len - p)).min(len - 1)) {
                    let big: &[u8] = [b"4294967295".as_slice(), b"-1", b"99999999999999999999", b"0", b"1e308"][rng.below(5)];
                    out.splice(i..i + 1, big.iter().copied());
                }
            }
        }
    }
}

fn rounds(default: usize) -> usize {
    std::env::var("CARLUI_FUZZ_ROUNDS").ok().and_then(|s| s.parse().ok()).unwrap_or(default)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Tohumu ve `n` bozulmuş halini `f`'ye verir; panik olursa girdiyi yazar.
fn run(name: &str, seed: u64, seeds: &[Vec<u8>], n: usize, f: impl Fn(&[u8]) + Sync) {
    guard::deep(|| {
        for s in seeds {
            f(s);
        }
        let mut rng = Rng(seed);
        let mut buf = Vec::new();
        for i in 0..n {
            let k = rng.below(seeds.len());
            mutate(&mut rng, &seeds[k], &mut buf);
            let input = buf.clone();
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&input))).is_err() {
                panic!("{name}: {i}. girdide panik; girdi (hex): {}", hex(&input));
            }
        }
    });
}

/// Zip içindeki parçaları bozar: her turda bir girdi seçilir, bozulur, zip
/// yeniden kurulup `f`'ye verilir.
fn run_parts(name: &str, seed: u64, file: &[u8], n: usize, f: impl Fn(&[u8]) + Sync) {
    let z = Zip::parse(file).expect("örnek zip açılmalı");
    let names: Vec<String> = z.names().map(str::to_string).collect();
    guard::deep(|| {
        f(file);
        let mut rng = Rng(seed);
        let mut buf = Vec::new();
        for i in 0..n {
            let part = &names[rng.below(names.len())];
            let orig = z.read(part).unwrap_or_default();
            mutate(&mut rng, &orig, &mut buf);
            let mut z2 = Zip::parse(file).expect("örnek zip açılmalı");
            z2.set(part, buf.clone());
            let bytes = z2.to_bytes();
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&bytes))).is_err() {
                panic!("{name}: {i}. girdide panik ({part}); bozulan parça: {}", String::from_utf8_lossy(&buf));
            }
        }
    });
}

fn xlsx_sample() -> Vec<u8> {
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

fn docx_sample() -> Vec<u8> {
    let mut d = doc::save::blank();
    let bytes = doc::save::save(&mut d).expect("docx kaydedilmeli");
    // Daha çok dal açsın diye zengin bir gövde: biçem, liste, tablo, sekme, kırılma.
    let mut z = Zip::parse(&bytes).unwrap();
    z.set(
        "word/document.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/><w:jc w:val="center"/></w:pPr><w:r><w:rPr><w:b/><w:i/><w:sz w:val="32"/><w:color w:val="FF0000"/></w:rPr><w:t xml:space="preserve">Başlık &amp; metin</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:spacing w:before="120" w:after="240" w:line="360"/><w:ind w:left="720" w:hanging="360"/></w:pPr><w:r><w:t>madde</w:t></w:r><w:r><w:tab/><w:t>sekme</w:t><w:br/><w:t>satır</w:t></w:r></w:p><w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>hücre</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>"#
            .as_bytes()
            .to_vec(),
    );
    z.to_bytes()
}

#[test]
fn xlsx_parts() {
    run_parts("xlsx", 0x0FF1_0001, &xlsx_sample(), rounds(1_500), |d| {
        if let Ok(mut b) = sheet::xlsx::load(d) {
            b.recalc();
            for sh in 0..b.sheets.len() {
                let (r, c) = b.sheets[sh].extent();
                for (r, c) in [(0, 0), (r.min(3), c.min(3))] {
                    let _ = b.display(sh, r, c);
                }
            }
        }
    });
}

#[test]
fn docx_parts() {
    run_parts("docx", 0x0FF1_0002, &docx_sample(), rounds(1_500), |d| {
        if let Ok(doc) = doc::docx::load(d) {
            let _ = doc::layout::Geo::new(&doc, 1.0);
        }
    });
}

#[test]
fn pptx_parts() {
    run_parts("pptx", 0x0FF1_0003, &slides::roundtrip::sample(), rounds(1_500), |d| {
        let _ = slides::pptx::load(d);
    });
}

#[test]
fn whole_files() {
    // Dosyanın kendisi: zip merkez dizini, CFB (xls) başlığı, PDF xref'i.
    let mut cfb = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    cfb.resize(1024, 0);
    let seeds = vec![xlsx_sample(), docx_sample(), slides::roundtrip::sample(), cfb, pdf::edit::tests::sample(2)];
    run("dosya", 0x0FF1_0004, &seeds, rounds(3_000), |d| {
        let _ = Zip::parse(d).map(|z| z.names().count());
        let _ = sheet::xlsx::load(d);
        let _ = sheet::xls::load(d);
        let _ = doc::docx::load(d);
        let _ = slides::pptx::load(d);
        let _ = pdf::edit::load(d);
    });
}

#[test]
fn text_parsers() {
    let seeds: Vec<Vec<u8>> = [
        "=SUM(A1:B$2)*-3^2&\"x\"&IF(AND(A1>=1;B2<>\"\");MAX(Sayfa1!C:C);'Diğer sayfa'!$A$1%)",
        "=VLOOKUP(A1,{1,2;3,4},2,FALSE)+INDEX(A:A,MATCH(1,B:B,0))",
        "<a x=\"1\" y='2'><b>&lt;&#x41;&#66;</b><![CDATA[<c>]]><!-- yorum --><?pi?><d/></a>",
        "ad;soyad;\"tırnak \"\"içi\"\";\"\n1,5;2;=1+1\r\n\"çok\nsatır\";x;\n",
        "#,##0.00 [$TL];[Red]-0.0%;\"sıfır\";@ dd.mm.yyyy hh:mm:ss AM/PM [h]:mm 0.0E+00 ?/?",
        "31.12.1999 2024-02-29 1e400 -0 12,5% (1.234,56)",
    ]
    .iter()
    .map(|s| s.as_bytes().to_vec())
    .collect();
    run("metin", 0x0FF1_0005, &seeds, rounds(20_000), |d| {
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
    });
}
