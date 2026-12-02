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

use crate::{
    fuzzing::{self, Kind},
    guard, pdf,
    zip::Zip,
};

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

#[test]
fn xlsx_parts() {
    run_parts("xlsx", 0x0FF1_0001, &Kind::Xlsx.sample(), rounds(1_500), |d| Kind::Xlsx.exercise(d));
}

#[test]
fn docx_parts() {
    run_parts("docx", 0x0FF1_0002, &Kind::Docx.sample(), rounds(1_500), |d| Kind::Docx.exercise(d));
}

#[test]
fn pptx_parts() {
    run_parts("pptx", 0x0FF1_0003, &Kind::Pptx.sample(), rounds(1_500), |d| Kind::Pptx.exercise(d));
}

#[test]
fn whole_files() {
    let mut cfb = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    cfb.resize(1024, 0);
    let mut seeds: Vec<Vec<u8>> = Kind::ALL.iter().map(|k| k.sample()).collect();
    seeds.extend([cfb, pdf::edit::tests::sample(2)]);
    run("dosya", 0x0FF1_0004, &seeds, rounds(3_000), fuzzing::whole_file);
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
    run("metin", 0x0FF1_0005, &seeds, rounds(20_000), fuzzing::text);
}

/// `with_part` her parçayı seçebilmeli ve sonuç yine açılabilen bir zip olmalı.
#[test]
fn with_part_rebuilds_zip() {
    for k in Kind::ALL {
        let s = k.sample();
        let n = Zip::parse(&s).unwrap().names().count();
        let mut seen = std::collections::HashSet::new();
        for i in 0..n {
            let (part, z) = fuzzing::with_part(&s, i, b"<x/>");
            assert_eq!(Zip::parse(&z).unwrap().read(&part).unwrap(), b"<x/>");
            seen.insert(part);
        }
        assert_eq!(seen.len(), n);
    }
}
