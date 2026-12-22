// Simgeyi gömer ve hook.cpp'yi corners.dll olarak derler; exe onu içine alır.
// Kanca C++: yapısal hata yakalama (__try) gerekiyor, sürüm derlemesi ise
// panikte süreci kapatıyor (o süreç dwm.exe olurdu).
// MSVC yoksa boş dosya yazılır; program o zaman "desteklenmiyor" der.

include!("../../tools/winres.rs");

fn hook(out: &std::path::Path, dll: &std::path::Path) -> Result<(), String> {
    let tool = cc::Build::new().cpp(true).opt_level(2).static_crt(true).debug(false).try_get_compiler().map_err(|e| e.to_string())?;
    if !tool.is_like_msvc() {
        return Err("MSVC değil".into());
    }
    let ok = tool
        .to_command()
        .args(["/LD", "/std:c++17", "/EHsc", "/utf-8", "/DUNICODE"])
        .arg(format!("/Fo{}\\", out.display()))
        .arg(format!("/Fe{}", dll.display()))
        .args(["src\\hook.cpp", "user32.lib"])
        .status()
        .map_err(|e| e.to_string())?
        .success();
    if ok {
        Ok(())
    } else {
        Err("cl.exe hook.cpp'yi derleyemedi".into())
    }
}

fn main() {
    embed_icon("carlui");
    println!("cargo:rerun-if-changed=src/hook.cpp");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let dll = out.join("corners.dll");
    if let Err(e) = hook(&out, &dll) {
        // MSVC hedefinde eksik kanca sessizce yayınlanmasın.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            panic!("köşe kancası derlenemedi: {e}");
        }
        println!("cargo:warning=köşe kancası derlenmedi: {e}");
        std::fs::write(&dll, b"").unwrap();
    }
}
