//! Bu modülün testleri.

use super::*;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("carlui-files-arc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn zip_roundtrip() {
    let d = tmp("zip");
    std::fs::create_dir_all(d.join("src/klasör")).unwrap();
    std::fs::write(d.join("src/klasör/şiir.txt"), "ığüşöç").unwrap();
    std::fs::write(d.join("src/bir.txt"), "1").unwrap();
    let z = d.join("a.zip");
    let r = create_zip(&z, &[d.join("src/klasör"), d.join("src/bir.txt")], &Progress::default());
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let items = zip_list(&z).unwrap();
    let root = children(&items, "");
    assert_eq!(root.len(), 2);
    assert!(root.iter().any(|e| e.name == "klasör" && e.dir));
    let inner = children(&items, "klasör");
    assert_eq!(inner[0].name, "şiir.txt");
    assert!(inner[0].mtime != 0);
    // Ekle.
    std::fs::write(d.join("yeni.txt"), "yeni").unwrap();
    let r = zip_add(&z, &[d.join("yeni.txt")], "klasör", &Progress::default());
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let r = zip_add(&z, &[d.join("yeni.txt")], "klasör", &Progress::default());
    assert_eq!(r.failed.len(), 1);
    assert_eq!(children(&zip_list(&z).unwrap(), "klasör").len(), 2);
    assert!(!z.with_extension("carlui-yedek").exists());
    // Alt klasörden çıkar: yol kısaltılır.
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let r = zip_extract(&z, &["klasör/şiir.txt".into()], "klasör", &out, fsx::Clash::Skip, &Progress::default());
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!(std::fs::read_to_string(out.join("şiir.txt")).unwrap(), "ığüşöç");
    // Klasörü bütün olarak çıkar.
    let r = zip_extract(&z, &["klasör".into()], "", &out, fsx::Clash::Skip, &Progress::default());
    assert!(r.failed.is_empty());
    assert!(out.join("klasör/yeni.txt").exists());
    // Tek dosyayı açmak için.
    let one = zip_take(&z, "klasör/şiir.txt", &Progress::default()).unwrap();
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "ığüşöç");
    let _ = std::fs::remove_dir_all(temp_for(&z));
    let _ = std::fs::remove_dir_all(&d);
}

/// Paralel öbekler, akıtılan büyük dosya ve saklanan (Stored) biçimler:
/// sıra korunur, içerik bire bir geri çıkar.
#[test]
fn zip_parallel_and_stored() {
    let d = tmp("par");
    let src = d.join("src");
    for i in 0..40 {
        let sub = src.join(format!("d{:02}", i % 5));
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(format!("f{i:02}.txt")), format!("satır {i}\n").repeat(500 + i)).unwrap();
    }
    // İçerik belirler, ad değil: rastgele "foto" saklanır, metin dolu ".7z" küçültülür.
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let noise: Vec<u8> = (0..300_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    std::fs::write(src.join("foto.jpg"), &noise).unwrap();
    std::fs::write(src.join("sahte.7z"), "düz metin satırı\n".repeat(20_000)).unwrap();
    let big: Vec<u8> = (0..(BIG as usize + 4096)).map(|i| (i % 251) as u8).collect();
    std::fs::write(src.join("büyük.bin"), &big).unwrap();
    let z = d.join("a.zip");
    let r = create_zip(&z, std::slice::from_ref(&src), &Progress::default());
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!(r.ok, 43);
    let mut a = zip::ZipArchive::new(std::fs::File::open(&z).unwrap()).unwrap();
    let names: Vec<String> = (0..a.len()).map(|i| a.by_index_raw(i).unwrap().name().unwrap().to_string()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "sıra tek iş parçacıklı yazımla aynı olmalı");
    assert_eq!(a.by_name("src/foto.jpg").unwrap().compression(), zip::CompressionMethod::Stored);
    assert_eq!(a.by_name("src/sahte.7z").unwrap().compression(), zip::CompressionMethod::Deflated);
    assert_eq!(a.by_name("src/d00/f00.txt").unwrap().compression(), zip::CompressionMethod::Deflated);
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let r = zip_extract(&z, &[String::new()], "", &out, fsx::Clash::Skip, &Progress::default());
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!(std::fs::read(out.join("src/büyük.bin")).unwrap(), big);
    assert_eq!(std::fs::read(out.join("src/foto.jpg")).unwrap(), noise);
    assert_eq!(std::fs::read_to_string(out.join("src/d03/f13.txt")).unwrap(), "satır 13\n".repeat(513));
    let _ = std::fs::remove_dir_all(&d);
}

/// Elle ölçüm: `CARLUI_ZIP_BENCH=<klasör>` ve `CARLUI_ZIP_THREADS=1` ile karşılaştırın.
#[test]
#[ignore]
fn zip_bench() {
    let Ok(src) = std::env::var("CARLUI_ZIP_BENCH") else { return };
    let z = std::env::temp_dir().join(format!("carlui-bench-{}.zip", std::process::id()));
    let t = std::time::Instant::now();
    let r = create_zip(&z, &[PathBuf::from(src)], &Progress::default());
    let size = std::fs::metadata(&z).map(|m| m.len()).unwrap_or(0);
    println!("ZIPBENCH {} öğe, {:.2} sn, {:.1} MB", r.ok, t.elapsed().as_secs_f64(), size as f64 / 1e6);
    let _ = std::fs::remove_file(&z);
}

/// Kötü niyetli adlar taşıyan zip: hiçbiri hedefin dışına ya da
/// tehlikeli bir ada yazılmamalı, güvenli öğe yine çıkmalı.
#[test]
fn hostile_zip() {
    let d = tmp("evil");
    let z = d.join("kotu.zip");
    {
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for name in ["../kacti.txt", "..\\kacti2.txt", "/mutlak.txt", "C:/Windows/x.txt", "a/../../b.txt", "akis.txt:gizli", "CON.txt", "nul", "bosluk.pdf ", "nokta.", "fdp\u{202E}txt.exe", "iyi/dosya.txt"] {
            w.start_file(name, o).unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap();
    }
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let r = extract_all(&z, &out, &Progress::default());
    assert_eq!(r.ok, 1, "{:?}", r);
    assert_eq!(r.failed.len(), 11, "{:?}", r.failed);
    assert!(out.join("iyi/dosya.txt").exists());
    assert!(!d.join("kacti.txt").exists() && !d.join("kacti2.txt").exists() && !d.join("b.txt").exists());
    let left: Vec<_> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 1, "{left:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn web_mark_follows() {
    let d = tmp("motw");
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src/a.txt"), "a").unwrap();
    let z = d.join("indirilen.zip");
    create_zip(&z, &[d.join("src/a.txt")], &Progress::default());
    let tag = b"[ZoneTransfer]\r\nZoneId=3\r\n";
    std::fs::write(ads(&z), tag).unwrap();
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    extract_all(&z, &out, &Progress::default());
    assert_eq!(std::fs::read(ads(&out.join("a.txt"))).unwrap(), tag);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn seven_zip_via_tar() {
    if !tar().exists() {
        return;
    }
    let d = tmp("7z");
    std::fs::create_dir_all(d.join("src/iç")).unwrap();
    std::fs::write(d.join("src/iç/çay.txt"), "demli").unwrap();
    let out = d.join("a.7z");
    let r = create_with_tar(&out, &[d.join("src/iç")], &Progress::default());
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let x = d.join("x");
    let r = extract_all(&out, &x, &Progress::default());
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!(std::fs::read_to_string(x.join("iç/çay.txt")).unwrap(), "demli");
    // Ara klasör temizlendi.
    assert_eq!(std::fs::read_dir(&x).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&d);
}

/// 7-Zip kuruluysa onun varsayılanıyla (LZMA2) yapılmış 7z ve LZMA/BZip2
/// zip'ler açılır. CARLUI_TEST_RAR verilirse o rar da denenir.
#[test]
fn foreign_archives() {
    let d = tmp("yabanci");
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src/çay.txt"), "demli çay\n".repeat(5000)).unwrap();
    let sz = Path::new(r"C:\Program Files\7-Zip\7z.exe");
    if sz.exists() {
        for (name, args) in [("a.7z", vec![]), ("p.7z", vec!["-m0=PPMd"]), ("l.zip", vec!["-tzip", "-mm=LZMA"]), ("b.zip", vec!["-tzip", "-mm=BZip2"])] {
            let out = d.join(name);
            let ok = Command::new(sz).arg("a").args(&args).arg(&out).arg(d.join("src").join("*")).creation_flags(NO_WINDOW).output().unwrap().status.success();
            assert!(ok, "{name}");
            let x = d.join(format!("x-{name}"));
            let r = extract_all(&out, &x, &Progress::default());
            assert!(r.failed.is_empty(), "{name}: {:?}", r.failed);
            assert_eq!(std::fs::read_to_string(x.join("çay.txt")).unwrap(), "demli çay\n".repeat(5000), "{name}");
        }
    }
    if let Some(rar) = std::env::var_os("CARLUI_TEST_RAR") {
        let x = d.join("x-rar");
        let r = extract_all(Path::new(&rar), &x, &Progress::default());
        assert!(r.failed.is_empty() && r.ok > 0, "{:?}", r.failed);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn names() {
    assert_eq!(kind(Path::new("a.ZIP")), Some(Kind::Zip));
    assert_eq!(kind(Path::new("a.tar.gz")), Some(Kind::Other));
    assert_eq!(kind(Path::new("a.rar")), Some(Kind::Other));
    assert_eq!(kind(Path::new("a.txt")), None);
    assert!(safe("a/b.txt") && safe("Türkçe klasör/çay (2).txt") && safe("COMPANY/conx.d/x"));
    for bad in ["../x", "/etc/x", "C:/x", "a/./b", "a:b", "con", "con.d/x", "Com1.txt", "LPT9", "x.txt ", "x.", "a//b", "x\u{202E}y"] {
        assert!(!safe(bad), "{bad}");
    }
    assert!(risky("kur.EXE") && risky("a.ps1") && !risky("a.pdf"));
    assert!(deceptive("fatura.pdf.exe") && deceptive("fdp\u{202E}txt.exe") && !deceptive("setup.1.2.exe"));
}
