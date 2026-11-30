//! Düzenlenen resmi diske yazar (WIC). PNG saydamlığı korur; JPG'de saydam
//! alanlar beyazın üstüne birleştirilir.

use std::path::Path;
use windows::{
    core::HSTRING,
    Win32::{Graphics::Imaging::*, System::Com::*},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpg,
}

impl Format {
    pub fn of(path: &Path) -> Self {
        match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("jpg" | "jpeg" | "jpe" | "jfif") => Format::Jpg,
            _ => Format::Png,
        }
    }
}

/// Düz BGRA'yı beyaz zemine oturtur (JPG için), 3 baytlık BGR döner.
fn on_white(px: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len() / 4 * 3);
    for p in px.chunks_exact(4) {
        let a = p[3] as u32;
        for c in &p[..3] {
            out.push(((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
        }
    }
    out
}

/// Düz BGRA pikselleri yazar. Önce geçici dosyaya yazar, sonra yerine taşır;
/// yarıda kalan kayıt asıl dosyayı bozmasın.
pub fn save(path: &Path, w: u32, h: u32, px: &[u8]) -> Result<(), String> {
    let fmt = Format::of(path);
    let tmp = path.with_extension("carlui-tmp");
    let r = write(&tmp, fmt, w, h, px);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

fn write(path: &Path, fmt: Format, w: u32, h: u32, px: &[u8]) -> Result<(), String> {
    let e = |e: windows::core::Error| format!("{}: {e}", t!("Kaydedilemedi", "Couldn't save"));
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        let stream = f.CreateStream().map_err(e)?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), 0x4000_0000).map_err(e)?;
        let container = if fmt == Format::Jpg { GUID_ContainerFormatJpeg } else { GUID_ContainerFormatPng };
        let enc = f.CreateEncoder(&container, std::ptr::null()).map_err(e)?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).map_err(e)?;
        let (mut frame, mut bag) = (None, None);
        enc.CreateNewFrame(&mut frame, &mut bag).map_err(e)?;
        let frame = frame.ok_or_else(|| t!("Kaydedilemedi", "Couldn't save").to_string())?;
        frame.Initialize(bag.as_ref()).map_err(e)?;
        frame.SetSize(w, h).map_err(e)?;
        if fmt == Format::Jpg {
            let bgr = on_white(px);
            let mut pf = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut pf).map_err(e)?;
            let src = f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat24bppBGR, w * 3, &bgr).map_err(e)?;
            frame.WriteSource(&src, std::ptr::null()).map_err(e)?;
        } else {
            let mut pf = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut pf).map_err(e)?;
            let src = f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, px).map_err(e)?;
            frame.WriteSource(&src, std::ptr::null()).map_err(e)?;
        }
        frame.Commit().map_err(e)?;
        enc.Commit().map_err(e)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn white_matte() {
        assert_eq!(super::on_white(&[0, 0, 0, 0, 10, 20, 30, 255]), vec![255, 255, 255, 10, 20, 30]);
    }
}
