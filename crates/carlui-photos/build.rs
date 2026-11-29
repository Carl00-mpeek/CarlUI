// Exe simgesi: assets\icons\photos.ico (yoksa carlui.ico; bkz. tools\winres.rs).

include!("../../tools/winres.rs");

fn main() {
    let photos = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\assets\icons\photos.ico");
    embed_icon(if photos.exists() { "photos" } else { "carlui" });
}
