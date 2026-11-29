//! Bu modül "WIC bu dosyayı açamıyor" sorununu çözüyor. Windows 10'da JPEG XL
//! çözücüsü yok, Windows'un DDS çözücüsü de yalnızca BC1-3 dokuları açıyor
//! (oyun dokularında yaygın BC4/BC5/BC6H/BC7 ve sıkıştırmasız biçimler
//! açılmıyor). WIC başarısız olunca bu saf Rust çözücüler devreye girer ve
//! düz RGBA8 verir; küçültme ve PBGRA'ya çevirme yine WIC'te yapılır.

use std::path::Path;

/// Düz (ön-çarpılmamış) RGBA8.
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// Bu uzantı için yedek çözücümüz var mı?
pub fn handles(path: &Path) -> bool {
    matches!(path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("dds" | "jxl"))
}

pub fn decode(path: &Path) -> Result<Rgba, String> {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("dds") => dds(path),
        Some("jxl") => jxl(path),
        _ => Err("unsupported".into()),
    }
}

/// DDS: ilk katmanın en büyük mip seviyesi (küp haritada ilk yüz).
fn dds(path: &Path) -> Result<Rgba, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let dds = image_dds::ddsfile::Dds::read(std::io::BufReader::new(f)).map_err(|e| format!("DDS: {e}"))?;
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
fn jxl(path: &Path) -> Result<Rgba, String> {
    use jxl_oxide::{JxlImage, PixelFormat};
    let img = JxlImage::builder().open(path).map_err(|e| format!("JXL: {e}"))?;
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
