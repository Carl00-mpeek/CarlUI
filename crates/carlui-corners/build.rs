// Simgeyi gömer; hook.cpp'yi corners.dll, menu.cpp'yi menu.dll olarak derler,
// exe ikisini içine alır. Kancalar C++: yapısal hata yakalama (__try) gerekiyor,
// sürüm derlemesi ise panikte süreci kapatıyor (o süreç dwm.exe ya da explorer.exe olurdu).
// MSVC yoksa boş dosya yazılır; program o zaman "desteklenmiyor" der.

include!("../../tools/winres.rs");

fn hook(out: &std::path::Path, src: &str, dll: &std::path::Path, libs: &[&str]) -> Result<(), String> {
    let tool = cc::Build::new().cpp(true).opt_level(2).static_crt(true).debug(false).try_get_compiler().map_err(|e| e.to_string())?;
    if !tool.is_like_msvc() {
        return Err("MSVC değil".into());
    }
    let ok = tool
        .to_command()
        .args(["/LD", "/std:c++17", "/EHsc", "/utf-8", "/DUNICODE"])
        .arg(format!("/Fo{}\\", out.display()))
        .arg(format!("/Fe{}", dll.display()))
        .arg(src)
        .args(libs)
        .status()
        .map_err(|e| e.to_string())?
        .success();
    if ok {
        Ok(())
    } else {
        Err(format!("cl.exe {src} dosyasını derleyemedi"))
    }
}

fn main() {
    embed_icon("carlui");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for (src, dll, libs) in [("src\\hook.cpp", "corners.dll", &["user32.lib"][..]), ("src\\menu.cpp", "menu.dll", &["user32.lib", "gdi32.lib"])] {
        println!("cargo:rerun-if-changed={}", src.replace('\\', "/"));
        let dll = out.join(dll);
        if let Err(e) = hook(&out, src, &dll, libs) {
            // MSVC hedefinde eksik kanca sessizce yayınlanmasın.
            if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
                panic!("köşe kancası derlenemedi: {e}");
            }
            println!("cargo:warning=köşe kancası derlenmedi: {e}");
            std::fs::write(&dll, b"").unwrap();
        }
    }
}
