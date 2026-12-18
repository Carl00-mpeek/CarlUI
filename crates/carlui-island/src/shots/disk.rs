//! Görüntü dosyaları: ad verme, açma, geri dönüşüm, PNG okuma ve yazma.

use super::*;

pub(super) fn desktop() -> PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), None) {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Desktop")
}

/// (tarih, saat): "2026-11-05", "14.03.22".
pub(super) fn stamp() -> (String, String) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (format!("{}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay), format!("{:02}.{:02}.{:02}", t.wHour, t.wMinute, t.wSecond))
}

/// Aynı ada dosya varsa sonuna (2), (3) … ekler.
pub(super) fn unique(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut i = 2;
    while p.exists() {
        p = dir.join(format!("{base} ({i}).{ext}"));
        i += 1;
    }
    p
}

pub fn open(path: &str) {
    let p = HSTRING::from(path);
    unsafe {
        ShellExecuteW(None, w!("open"), &p, None, None, SW_SHOWNORMAL);
    }
}

/// Dosyayı Geri Dönüşüm Kutusu'na gönderir.
pub fn recycle(path: &str) {
    if !Path::new(path).exists() {
        return;
    }
    let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16, ..Default::default() };
    let r = unsafe { SHFileOperationW(&mut op) };
    info!("ekran görüntüsü Geri Dönüşüm Kutusu'na: {path} ({})", if r == 0 { "tamam" } else { "başarısız" });
}

pub(super) fn load_png(path: &str) -> Option<capture::Frame> {
    let bytes = std::fs::read(path).ok()?;
    let wic = carlui_clip::image::wic()?;
    let (conv, w, h) = carlui_clip::image::decode(&wic, &bytes)?;
    let mut px = vec![0u8; (w * h * 4) as usize];
    unsafe {
        use windows::Win32::Graphics::Imaging::IWICBitmapSource;
        let src: IWICBitmapSource = conv.cast().ok()?;
        src.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
    }
    Some(capture::Frame { w, h, px, rect: RECT::default(), monitors: Vec::new() })
}

/// Ham kareyi (BGRA) PNG'ye çevirir.
pub(super) fn encode(f: &capture::Frame) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppBGRA, IWICBitmapSource};
    let wic = carlui_clip::image::wic()?;
    unsafe {
        let bmp = wic.CreateBitmapFromMemory(f.w, f.h, &GUID_WICPixelFormat32bppBGRA, f.w * 4, &f.px).ok()?;
        let src: IWICBitmapSource = bmp.cast().ok()?;
        carlui_clip::image::encode_png(&wic, &src)
    }
}
