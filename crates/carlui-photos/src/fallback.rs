//! Bu modül "WIC bu dosyayı açamıyor" sorununu çözüyor. Windows 10'da JPEG XL
//! çözücüsü yok, Windows'un DDS çözücüsü de yalnızca BC1-3 dokuları açıyor
//! (oyun dokularında yaygın BC4/BC5/BC6H/BC7 ve sıkıştırmasız biçimler
//! açılmıyor). WIC başarısız olunca bu saf Rust çözücüler devreye girer ve
//! düz RGBA8 verir; küçültme ve PBGRA'ya çevirme yine WIC'te yapılır.
//!
//! Dosyalar güvenilmez: başlıktaki boyut, piksel belleği ayrılmadan önce
//! `MAX_SIDE` / `MAX_PIXELS` ile sınırlanır (bozuk bir başlık gigabaytlarca
//! bellek istemesin).

use std::path::Path;

/// Kenar başına üst sınır.
pub const MAX_SIDE: u32 = 32_768;
/// Toplam piksel üst sınırı (8K x 8K; RGBA8'de 256 MB).
pub const MAX_PIXELS: u64 = 8192 * 8192;

/// Düz (ön-çarpılmamış) RGBA8.
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

fn ext(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
}

/// Bu uzantı için yedek çözücümüz var mı?
pub fn handles(path: &Path) -> bool {
    matches!(ext(path).as_deref(), Some("dds" | "jxl"))
}

pub fn decode(path: &Path) -> Result<Rgba, String> {
    if !handles(path) {
        return Err("unsupported".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    decode_bytes(&ext(path).unwrap_or_default(), &bytes)
}

/// Bellekteki dosyayı uzantısına göre çözer (`"dds"` ya da `"jxl"`).
pub fn decode_bytes(ext: &str, bytes: &[u8]) -> Result<Rgba, String> {
    match ext {
        "dds" => dds(bytes),
        "jxl" => jxl(bytes),
        _ => Err("unsupported".into()),
    }
}

/// Başlıktaki boyut makul mü?
fn fits(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 {
        return Err("empty".into());
    }
    if w > MAX_SIDE || h > MAX_SIDE || w as u64 * h as u64 > MAX_PIXELS {
        return Err(format!("too large ({w}x{h})"));
    }
    Ok(())
}

/// DDS: ilk katmanın en büyük mip seviyesi (küp haritada ilk yüz).
fn dds(bytes: &[u8]) -> Result<Rgba, String> {
    let dds = image_dds::ddsfile::Dds::read(bytes).map_err(|e| format!("DDS: {e}"))?;
    fits(dds.get_width(), dds.get_height()).map_err(|e| format!("DDS: {e}"))?;
    let surf = image_dds::Surface::from_dds(&dds).map_err(|e| format!("DDS: {e}"))?;
    let img = surf.decode_layers_mipmaps_rgba8(0..1, 0..1).map_err(|e| format!("DDS: {e}"))?;
    let n = img.width as usize * img.height as usize * 4;
    if img.width == 0 || img.height == 0 || img.data.len() < n {
        return Err("DDS: empty".into());
    }
    let mut px = img.data;
    px.truncate(n);
    Ok(Rgba { w: img.width, h: img.height, px })
}

/// JPEG XL: ilk kare, sRGB'ye (ya da gömülü renk uzayına) çevrilmiş.
fn jxl(bytes: &[u8]) -> Result<Rgba, String> {
    use jxl_oxide::{JxlImage, PixelFormat};
    let img = JxlImage::builder().read(bytes).map_err(|e| format!("JXL: {e}"))?;
    fits(img.width(), img.height()).map_err(|e| format!("JXL: {e}"))?;
    let fmt = img.pixel_format();
    let render = img.render_frame(0).map_err(|e| format!("JXL: {e}"))?;
    let fb = render.image_all_channels();
    let (w, h, ch) = (fb.width(), fb.height(), fb.channels());
    if w == 0 || h == 0 || ch == 0 {
        return Err("JXL: empty".into());
    }
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut px = Vec::with_capacity(w * h * 4);
    for p in fb.buf().chunks_exact(ch) {
        let (r, g, b, a) = match fmt {
            PixelFormat::Gray => (p[0], p[0], p[0], 1.0),
            PixelFormat::Graya => (p[0], p[0], p[0], p[1]),
            PixelFormat::Rgb => (p[0], p[1], p[2], 1.0),
            PixelFormat::Rgba => (p[0], p[1], p[2], p[3]),
            // CMYK: kabaca RGB'ye (nadir; renk yönetimi yok).
            PixelFormat::Cmyk | PixelFormat::Cmyka => {
                let k = 1.0 - p[3];
                ((1.0 - p[0]) * k, (1.0 - p[1]) * k, (1.0 - p[2]) * k, if ch > 4 { p[4] } else { 1.0 })
            }
        };
        px.extend_from_slice(&[to8(r), to8(g), to8(b), to8(a)]);
    }
    Ok(Rgba { w: w as u32, h: h as u32, px })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2x1 sıkıştırmasız RGBA8 DDS (DX10 başlığı olmadan, A8R8G8B8 maskeleri).
    fn tiny_dds(w: u32, h: u32) -> Vec<u8> {
        let mut v = b"DDS ".to_vec();
        let mut d = [0u32; 31];
        d[0] = 124; // dwSize
        d[1] = 0x1 | 0x2 | 0x4 | 0x1000 | 0x8; // CAPS|HEIGHT|WIDTH|PIXELFORMAT|PITCH
        d[2] = h;
        d[3] = w;
        d[4] = w * 4;
        d[18] = 32; // pixel format dwSize
        d[19] = 0x41; // RGB | ALPHAPIXELS
        d[21] = 32;
        d[22] = 0x00FF_0000;
        d[23] = 0x0000_FF00;
        d[24] = 0x0000_00FF;
        d[25] = 0xFF00_0000;
        d[26] = 0x1000; // DDSCAPS_TEXTURE
        for x in d {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    #[test]
    fn decodes_uncompressed_dds() {
        let mut v = tiny_dds(2, 1);
        v.extend_from_slice(&[0, 0, 255, 255, 0, 255, 0, 128]); // BGRA: kırmızı, yarı saydam yeşil
        let img = decode_bytes("dds", &v).unwrap();
        assert_eq!((img.w, img.h), (2, 1));
        assert_eq!(img.px, [255, 0, 0, 255, 0, 255, 0, 128]);
    }

    #[test]
    fn rejects_huge_header_before_allocating() {
        let e = decode_bytes("dds", &tiny_dds(30_000, 30_000)).err().unwrap();
        assert!(e.contains("too large"), "{e}");
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        for ext in ["dds", "jxl", "png"] {
            assert!(decode_bytes(ext, &[]).is_err());
            assert!(decode_bytes(ext, b"DDS \x00\x00").is_err());
            assert!(decode_bytes(ext, &[0xFF, 0x0A, 1, 2, 3]).is_err());
        }
    }

    /// Bozulmuş DDS ve JXL girdileri: panik yok, çıkan resim sınırın içinde.
    /// Daha uzun tarama: `CARLUI_FUZZ_ROUNDS`; kapsam güdümlüsü `fuzz/` (photos).
    #[test]
    fn mutated_inputs_never_panic() {
        let n: usize = std::env::var("CARLUI_FUZZ_ROUNDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3_000);
        let mut seed = tiny_dds(4, 4);
        seed.extend_from_slice(&[0x80; 64]);
        let jxl = [0xFF, 0x0A, 0xFA, 0x7F, 0x01, 0x90, 0x08, 0x06, 0x01, 0x00, 0x48, 0x01, 0x00];
        let mut s = 0x0DD5_F00Du64;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..n {
            let (ext, mut v) = if next() % 2 == 0 { ("dds", seed.clone()) } else { ("jxl", jxl.to_vec()) };
            for _ in 0..1 + next() % 4 {
                let i = (next() % v.len() as u64) as usize;
                match next() % 4 {
                    0 => v[i] ^= 1 << (next() % 8),
                    1 => v[i] = [0, 0xFF, 0x7F, 0x80][(next() % 4) as usize],
                    2 => v.truncate(i),
                    _ => v.insert(i, next() as u8),
                }
                if v.is_empty() {
                    break;
                }
            }
            if let Ok(img) = decode_bytes(ext, &v) {
                assert!(img.w as u64 * img.h as u64 <= MAX_PIXELS);
                assert_eq!(img.px.len(), img.w as usize * img.h as usize * 4);
            }
        }
    }

    #[test]
    fn handles_by_extension() {
        assert!(handles(Path::new("a.DDS")));
        assert!(handles(Path::new("b.jxl")));
        assert!(!handles(Path::new("c.png")));
        assert!(!handles(Path::new("noext")));
    }
}
