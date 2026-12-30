// Exe simgesini gömer: assets\icons\<ad>.ico → .rc → .res (Windows SDK'daki
// rc.exe) → bağlayıcı. Simge kaynak kimliği 1'dir (LoadIconW(inst, 1)).
// GNU hedefinde rc.exe yerine MinGW'nin windres'i kullanılır.
// rc.exe/windres bulunamazsa derleme durmaz, yalnızca uyarı verir. Her exe'nin
// build.rs'i bu dosyayı `include!` ile alır. Simgeler tools\make-icons.ps1
// ile üretilir.

fn find_rc() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("RC") {
        return Some(p.into());
    }
    let kits = std::path::Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(kits).ok()?.flatten().map(|e| e.path().join(r"x64\rc.exe")).filter(|p| p.exists()).collect();
    found.sort();
    found.pop()
}

/// Exe'nin Görev Yöneticisi'nde ve "Ayrıntılar" sekmesinde görünen adı
/// (FileDescription): (Türkçe, İngilizce). Modüller carlui.exe'nin alt süreci
/// olduğundan Görev Yöneticisi hepsini "CarlUI Bileşenleri" grubunda toplar.
fn describe(pkg: &str) -> (&'static str, &'static str) {
    match pkg {
        "carlui" => ("CarlUI Bileşenleri", "CarlUI Components"),
        "carlui-dock" => ("CarlUI Dock", "CarlUI Dock"),
        "carlui-tray" => ("CarlUI Tepsi", "CarlUI Tray"),
        "carlui-island" => ("CarlUI Ada", "CarlUI Island"),
        "carlui-start" => ("CarlUI Başlat", "CarlUI Start"),
        "carlui-settings" => ("CarlUI Ayarları", "CarlUI Settings"),
        "carlui-taskmgr" => ("CarlUI Görev Yöneticisi", "CarlUI Task Manager"),
        "carlui-convert" => ("CarlUI Dönüştürücü", "CarlUI Converter"),
        "carlui-sensors" => ("CarlUI Sensörler", "CarlUI Sensors"),
        "carlui-corners" => ("CarlUI Pencere Köşeleri", "CarlUI Window Corners"),
        "carlui-vault" => ("Carl Vault", "Carl Vault"),
        "carlui-remover" => ("CarlUI Tam Kaldırıcı", "CarlUI Uninstaller"),
        "carlui-tools" => ("CarlUI Araçlar", "CarlUI Tools"),
        "carlui-expand" => ("CarlUI Metin Genişletici", "CarlUI Text Expander"),
        "carlui-replay" => ("CarlUI Alan Kaydı", "CarlUI Area Recording"),
        "carlui-photos" => ("CarlUI Fotoğraflar", "CarlUI Photos"),
        "carlui-files" => ("Carl Dosyalar", "Carl Files"),
        "carlui-office" => ("Carl Office", "Carl Office"),
        "carlui-downloads" => ("CarlUI İndirmeler", "CarlUI Downloads"),
        "carlui-calendar" => ("Carl Takvim", "Carl Calendar"),
        "carlui-clock" => ("Carl Saat", "Carl Clock"),
        "carlui-playlist" => ("Playlist Aktarıcı", "Playlist Converter"),
        "carlui-setup" => ("CarlUI Kurulum", "CarlUI Setup"),
        _ => ("CarlUI", "CarlUI"),
    }
}

/// Exe'nin "Ayrıntılar" sekmesindeki sürüm/yayımcı bilgisi (VERSIONINFO).
/// İmzasız exe'lerde bu bilginin olmaması antivirüslerin şüphesini artırır.
/// Türkçe ve İngilizce iki blok yazılır. Görev Yöneticisi, dock ve tepsi ilk
/// çeviriyi (Türkçe) okur.
fn version_rc() -> String {
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut n: Vec<u16> = ver.split(['.', '-']).filter_map(|p| p.parse().ok()).take(3).collect();
    n.resize(4, 0);
    let nums = n.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    let pkg = std::env::var("CARGO_PKG_NAME").unwrap_or_default();
    let (tr, en) = describe(&pkg);
    let file = match pkg.as_str() {
        "carlui-setup" => "CarlUI-Setup.exe".to_string(),
        p => format!("{p}.exe"),
    };
    let block = |lang: &str, desc: &str| {
        format!(
            "  BLOCK \"{lang}\"\n  {{\n   VALUE \"CompanyName\", \"Demhat Dayan\"\n   VALUE \"FileDescription\", \"{desc}\"\n   VALUE \"FileVersion\", \"{ver}\"\n   VALUE \"InternalName\", \"{file}\"\n   VALUE \"LegalCopyright\", \"Copyright (c) 2026 Demhat Dayan, MIT License\"\n   VALUE \"OriginalFilename\", \"{file}\"\n   VALUE \"ProductName\", \"CarlUI\"\n   VALUE \"ProductVersion\", \"{ver}\"\n  }}\n"
        )
    };
    // code_page: Türkçe karakterler UTF-8 olarak okunsun (rc.exe ve windres).
    format!(
        "#pragma code_page(65001)\n1 VERSIONINFO\nFILEVERSION {nums}\nPRODUCTVERSION {nums}\nFILEOS 0x40004\nFILETYPE 0x1\n{{\n BLOCK \"StringFileInfo\"\n {{\n{}{} }}\n BLOCK \"VarFileInfo\"\n {{\n  VALUE \"Translation\", 0x41F, 1200, 0x409, 1200\n }}\n}}\n",
        block("041F04B0", tr),
        block("040904B0", en)
    )
}

/// GNU (MinGW) hedefi: aynı .rc betiği MinGW'nin windres'iyle COFF nesnesine
/// derlenip bağlayıcıya verilir. `WINDRES` ortam değişkeni yolu değiştirir.
#[allow(dead_code)]
fn embed_gnu(name: &str, script: &std::path::Path, obj: &std::path::Path) {
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let ok = std::process::Command::new(&windres)
        .args(["-O", "coff", "-i"])
        .arg(script)
        .arg("-o")
        .arg(obj)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg-bins={}", obj.display());
    } else {
        println!("cargo:warning=windres bulunamadı ya da simgeyi derleyemedi; {name} simgesiz derleniyor");
    }
}

#[allow(dead_code)]
fn embed_icon(name: &str) {
    let gnu = match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => false,
        Ok("gnu") => true,
        _ => return,
    };
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = manifest.join(r"..\..\assets\icons").join(format!("{name}.ico"));
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed=../../tools/winres.rs");
    let Ok(ico) = ico.canonicalize() else {
        println!("cargo:warning=simge yok: {}", ico.display());
        return;
    };
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let script = out.join("icon.rc");
    let path = ico.display().to_string().trim_start_matches(r"\\?\").replace('\\', "\\\\");
    std::fs::write(&script, format!("1 ICON \"{path}\"\n{}", version_rc())).unwrap();
    if gnu {
        embed_gnu(name, &script, &out.join("icon.o"));
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe bulunamadı; {name} simgesiz derleniyor");
        return;
    };
    let res = out.join("icon.res");
    let ok = std::process::Command::new(rc).arg("/nologo").arg("/fo").arg(&res).arg(&script).status().map(|s| s.success()).unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=rc.exe simgeyi derleyemedi: {name}");
    }
}
