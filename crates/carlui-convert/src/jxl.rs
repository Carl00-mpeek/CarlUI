//! JPEG XL, FFmpeg'siz:
//! - Okuma: jxl-oxide (MIT/Apache-2.0, saf Rust), program içinde.
//! - Yazma: libjxl'in resmi `cjxl.exe`'si (BSD-3-Clause). Kurucuda yoktur; ilk
//!   JXL yazımında resmi sürüm arşivinden yalnızca bu dosyanın kaydı (≈2 MB)
//!   indirilir, parça ve açılan dosya SHA-256 ile doğrulanır.
//!
//! JPG → JXL kayıpsız yeniden paketlemedir (yaklaşık %20 küçük, geri JPG'ye
//! bit bit dönülebilir); diğerleri görsel olarak kayıpsız (`-d 1`).

use crate::image::Pixels;
use carlui_ai::net::ZipEntry;
use std::{os::windows::process::CommandExt, path::PathBuf, process::Command, sync::atomic::AtomicBool};

pub const VERSION: &str = "0.13.0";
const CJXL: ZipEntry = ZipEntry {
    url: "https://github.com/libjxl/libjxl/releases/download/v0.13.0/jxl-x64-windows-static.zip",
    name: "x64-windows-static/bin/cjxl.exe",
    at: 4_457_087,
    len: 2_134_280,
    part_sha256: "f66e62a67c012da196bafff903376d013089c81d03a55c5cb86c8c179c1ec4a6",
    size: 5_347_840,
    sha256: "20b49ec4a017e0ad02f44606aed488dc5f98a996ff3cbbd23ab8032fae748d97",
};

fn cjxl() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("CarlUI").join("jxl").join("cjxl.exe")
}

/// Kodlayıcı indirilmiş mi?
pub fn installed() -> bool {
    cjxl().is_file()
}

/// Kodlayıcıyı indirir (≈2 MB).
pub fn download(cancel: &AtomicBool) -> Result<(), String> {
    let p = cjxl();
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    carlui_ai::net::fetch_entry(&CJXL, &p, cancel, &|_| {})
}

/// `src`'yi (PNG ya da JPG) `dst`'ye JXL olarak yazar.
pub fn encode(src: &str, dst: &str) -> Result<(), String> {
    // Dönüştürücü kodlayıcıyı kartta önceden indirir; yapay zekâ çıktısı gibi
    // başka yollardan gelinirse burada sessizce indirilir.
    if !installed() {
        download(&AtomicBool::new(false))?;
    }
    let jpg = matches!(crate::kinds::ext(src).as_str(), "jpg" | "jpeg" | "jfif");
    let mut c = Command::new(cjxl());
    c.arg(src).arg(dst).arg("--quiet");
    if !jpg {
        c.args(["-d", "1"]);
    }
    let out = c.creation_flags(0x0800_0000).output().map_err(|e| format!("cjxl: {e}"))?;
    if out.status.success() && std::fs::metadata(dst).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(());
    }
    let _ = std::fs::remove_file(dst);
    let msg = String::from_utf8_lossy(&out.stderr).lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
    Err(if msg.is_empty() { t!("JPEG XL yazılamadı", "Couldn't write JPEG XL").into() } else { msg })
}

/// JXL dosyasını okur (ilk kare, yön bilgisi uygulanmış).
pub fn decode(path: &str) -> Result<Pixels, String> {
    use jxl_oxide::{JxlImage, PixelFormat};
    fn e(e: impl std::fmt::Display) -> String {
        format!("JPEG XL: {e}")
    }
    let img = JxlImage::builder().open(path).map_err(e)?;
    let fmt = img.pixel_format();
    if matches!(fmt, PixelFormat::Cmyk | PixelFormat::Cmyka) {
        return Err(t!("CMYK JPEG XL desteklenmiyor", "CMYK JPEG XL isn't supported").into());
    }
    let render = img.render_frame(0).map_err(e)?;
    let mut s = render.stream();
    let (w, h, ch) = (s.width(), s.height(), s.channels() as usize);
    let mut buf = vec![0u8; w as usize * h as usize * ch];
    s.write_to_buffer(&mut buf);
    Ok(Pixels { w, h, data: to_bgra(&buf, ch) })
}

/// Gri / gri+alfa / RGB / RGBA örneklerini düz BGRA'ya çevirir.
fn to_bgra(src: &[u8], ch: usize) -> Vec<u8> {
    let mut d = Vec::with_capacity(src.len() / ch * 4);
    for p in src.chunks_exact(ch) {
        let (r, g, b, a) = match ch {
            1 => (p[0], p[0], p[0], 255),
            2 => (p[0], p[0], p[0], p[1]),
            3 => (p[0], p[1], p[2], 255),
            _ => (p[0], p[1], p[2], p[3]),
        };
        d.extend([b, g, r, a]);
    }
    d
}

#[cfg(test)]
mod tests {
    #[test]
    fn bgra() {
        assert_eq!(super::to_bgra(&[1, 2, 3], 3), [3, 2, 1, 255]);
        assert_eq!(super::to_bgra(&[9, 7], 2), [9, 9, 9, 7]);
        assert_eq!(super::to_bgra(&[1, 2, 3, 4], 4), [3, 2, 1, 4]);
    }
}
