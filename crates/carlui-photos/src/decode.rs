//! Bu modül "büyük fotoğraf açılırken pencere donmasın" sorununu çözüyor:
//! resimler arka plan iş parçacıklarında WIC ile çözülür (telefonun EXIF yön
//! bilgisi uygulanır), Direct2D'nin doğrudan yükleyebileceği ön-çarpılmış BGRA
//! piksellere çevrilir ve pencereye `WM_APP_TICK` ile haber verilir.
//!
//! İki ayrı işçi var: biri tam boy resimleri (geçerli, sonraki, önceki), öbürü
//! alt şeritteki küçük resimleri çözer; böylece küçük resimler büyük bir
//! fotoğrafın arkasında beklemez. Kuyruklar her gezinmede baştan yazılır,
//! artık gerekmeyen iş hiç başlamaz.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicIsize, Ordering},
        Arc, Condvar, Mutex,
    },
};
use windows::{
    core::{HSTRING, PROPVARIANT},
    Win32::{
        Foundation::{GENERIC_READ, HWND, LPARAM, WPARAM},
        Graphics::Imaging::*,
        System::Com::*,
        UI::WindowsAndMessaging::PostMessageW,
    },
};

/// Tam boy resmin uzun kenarı en fazla bu kadar piksel çözülür (bellek ve
/// Direct2D doku sınırı; 8192² ≈ 256 MB).
pub const FULL_MAX: u32 = 8192;
/// Küçük resmin kısa kenarı (piksel).
pub const THUMB_SIDE: u32 = 144;

/// Ön-çarpılmış BGRA pikseller. `ow`×`oh`: resmin asıl (yönü uygulanmış) boyutu.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub ow: u32,
    pub oh: u32,
    pub data: Vec<u8>,
    /// Hareketli GIF: ilk kareden sonraki kareler (aynı boyutta) ve tüm
    /// karelerin süreleri (ms). Durağan resimde ikisi de boş.
    pub more: Vec<Vec<u8>>,
    pub delays: Vec<u32>,
}

pub enum Done {
    Full(PathBuf, Result<Pixels, String>),
    Thumb(PathBuf, Option<Pixels>),
}

/// EXIF yönü (1-8); yoksa 1.
unsafe fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    let Ok(q) = frame.GetMetadataQueryReader() else { return 1 };
    for name in ["System.Photo.Orientation", "/app1/ifd/{ushort=274}"] {
        let mut v = PROPVARIANT::default();
        if q.GetMetadataByName(&HSTRING::from(name), &mut v).is_ok() {
            if let Ok(o) = u16::try_from(&v) {
                if (1..=8).contains(&o) {
                    return o;
                }
            }
        }
    }
    1
}

fn flip_for(o: u16) -> WICBitmapTransformOptions {
    match o {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

/// Resmi çözer. `thumb`: kısa kenarı `THUMB_SIDE` olacak kadar küçült, yoksa
/// uzun kenar `FULL_MAX`'ı geçmesin. WIC açamazsa (JXL, BC7 DDS…) yedek
/// çözücü denenir.
pub fn decode(f: &IWICImagingFactory, path: &Path, thumb: bool) -> Result<Pixels, String> {
    // Şarkıda gömülü albüm kapağı; yoksa hata döner ve nota simgesi çizilir.
    if crate::viewer::is_media(path) {
        return shell_thumb(f, path, thumb);
    }
    if !thumb {
        if let Some(p) = gif(f, path) {
            return Ok(p);
        }
    }
    match wic_source(f, path) {
        Ok((src, o)) => finish(f, src, o, thumb),
        Err(e) if carlui_photos::fallback::handles(path) => {
            let img = carlui_photos::fallback::decode(path).map_err(|e2| format!("{e} / {e2}"))?;
            let src: IWICBitmapSource = unsafe { f.CreateBitmapFromMemory(img.w, img.h, &GUID_WICPixelFormat32bppRGBA, img.w * 4, &img.px) }.map_err(|e| format!("{e}"))?.into();
            finish(f, src, 1, thumb)
        }
        Err(e) => Err(e),
    }
}

/// WIC ile ilk kare ve EXIF yönü.
fn wic_source(f: &IWICImagingFactory, path: &Path) -> Result<(IWICBitmapSource, u16), String> {
    let bad = |e: windows::core::Error| format!("{e}");
    unsafe {
        let dec = f.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(bad)?;
        let frame = dec.GetFrame(0).map_err(bad)?;
        let o = orientation(&frame);
        Ok((frame.into(), o))
    }
}

/// Küçült, yönü uygula, ön-çarpılmış BGRA'ya çevir.
fn finish(f: &IWICImagingFactory, mut src: IWICBitmapSource, o: u16, thumb: bool) -> Result<Pixels, String> {
    let bad = |e: windows::core::Error| format!("{e}");
    unsafe {
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h).map_err(bad)?;
        if w == 0 || h == 0 {
            return Err("empty".into());
        }
        let (ow, oh) = if (5..=8).contains(&o) { (h, w) } else { (w, h) };
        let k = if thumb { THUMB_SIDE as f64 / w.min(h) as f64 } else { FULL_MAX as f64 / w.max(h) as f64 }.min(1.0);
        if k < 1.0 {
            let (tw, th) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
            let sc = f.CreateBitmapScaler().map_err(bad)?;
            sc.Initialize(&src, tw, th, WICBitmapInterpolationModeFant).map_err(bad)?;
            src = sc.into();
        }
        if o != 1 {
            let fr = f.CreateBitmapFlipRotator().map_err(bad)?;
            fr.Initialize(&src, flip_for(o)).map_err(bad)?;
            src = fr.into();
        }
        let conv = f.CreateFormatConverter().map_err(bad)?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).map_err(bad)?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h).map_err(bad)?;
        let mut data = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut data).map_err(bad)?;
        Ok(Pixels { w, h, ow, oh, data, more: Vec::new(), delays: Vec::new() })
    }
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<PathBuf>,
    quit: bool,
}

struct Worker {
    q: Arc<(Mutex<Queue>, Condvar)>,
}

impl Worker {
    fn spawn(name: &str, thumb: bool, done: Arc<Mutex<Vec<Done>>>, hwnd: Arc<AtomicIsize>) -> Self {
        let q: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let qq = q.clone();
        let _ = std::thread::Builder::new().name(name.into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(f) = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) else { return };
            loop {
                let path = {
                    let (m, cv) = &*qq;
                    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if g.quit {
                            return;
                        }
                        if let Some(p) = g.jobs.pop_front() {
                            break p;
                        }
                        g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
                    }
                };
                let t = std::time::Instant::now();
                let r = decode(&f, &path, thumb);
                if !thumb {
                    match &r {
                        Ok(p) => carlui_core::info!("photos: {} {}x{} ({} ms)", path.display(), p.ow, p.oh, t.elapsed().as_millis()),
                        Err(e) => carlui_core::warn!("photos: {} açılamadı: {e}", path.display()),
                    }
                }
                let d = if thumb { Done::Thumb(path, r.ok()) } else { Done::Full(path, r) };
                done.lock().unwrap_or_else(|e| e.into_inner()).push(d);
                let h = hwnd.load(Ordering::Relaxed);
                if h != 0 {
                    let _ = PostMessageW(HWND(h as _), carlui_ui::view::WM_APP_TICK, WPARAM(0), LPARAM(0));
                }
            }
        });
        Self { q }
    }

    /// Kuyruğu verilen sırayla değiştirir.
    fn want(&self, jobs: Vec<PathBuf>) {
        let (m, cv) = &*self.q;
        let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
        g.jobs = jobs.into();
        cv.notify_one();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let (m, cv) = &*self.q;
        m.lock().unwrap_or_else(|e| e.into_inner()).quit = true;
        cv.notify_all();
    }
}

pub struct Loader {
    full: Worker,
    thumbs: Worker,
    done: Arc<Mutex<Vec<Done>>>,
    pub hwnd: Arc<AtomicIsize>,
}

impl Loader {
    pub fn new() -> Self {
        let done: Arc<Mutex<Vec<Done>>> = Arc::default();
        let hwnd = Arc::new(AtomicIsize::new(0));
        Self { full: Worker::spawn("photos-full", false, done.clone(), hwnd.clone()), thumbs: Worker::spawn("photos-thumbs", true, done.clone(), hwnd.clone()), done, hwnd }
    }

    pub fn want_full(&self, jobs: Vec<PathBuf>) {
        self.full.want(jobs);
    }

    pub fn want_thumbs(&self, jobs: Vec<PathBuf>) {
        self.thumbs.want(jobs);
    }

    pub fn take(&self) -> Vec<Done> {
        std::mem::take(&mut *self.done.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Videonun Gezgin'deki küçük resmi (kabuk önbelleğinden; yoksa Windows bir
/// kare çıkarır). Tam boy istenirse oynatıcı hazır olana kadar poster olur.
fn shell_thumb(f: &IWICImagingFactory, path: &Path, thumb: bool) -> Result<Pixels, String> {
    use windows::Win32::{
        Foundation::SIZE,
        Graphics::Gdi::DeleteObject,
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY},
    };
    let bad = |e: windows::core::Error| format!("{e}");
    let side = if thumb { 256 } else { 1280 };
    unsafe {
        let fac: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).map_err(bad)?;
        let hb = fac.GetImage(SIZE { cx: side, cy: side }, SIIGBF_THUMBNAILONLY).map_err(bad)?;
        let bmp = f.CreateBitmapFromHBITMAP(hb, None, WICBitmapIgnoreAlpha);
        let _ = DeleteObject(hb);
        finish(f, bmp.map_err(bad)?.into(), 1, thumb)
    }
}

/// Hareketli GIF'in bütün karelerini tuval boyunda birleştirir. Tek kareliyse,
/// açılamazsa ya da bellek sınırını aşarsa None (ilk kare normal yoldan açılır).
fn gif(f: &IWICImagingFactory, path: &Path) -> Option<Pixels> {
    const BUDGET: usize = 768 << 20;
    let is_gif = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    if !is_gif {
        return None;
    }
    unsafe {
        let dec = f.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnLoad).ok()?;
        let n = dec.GetFrameCount().ok()? as usize;
        if n < 2 {
            return None;
        }
        let num = |q: &IWICMetadataQueryReader, name: &str| -> Option<u32> {
            let mut v = PROPVARIANT::default();
            q.GetMetadataByName(&HSTRING::from(name), &mut v).ok()?;
            u32::try_from(&v).ok()
        };
        let gq = dec.GetMetadataQueryReader().ok();
        let first = dec.GetFrame(0).ok()?;
        let (mut fw, mut fh) = (0, 0);
        first.GetSize(&mut fw, &mut fh).ok()?;
        let cw = gq.as_ref().and_then(|q| num(q, "/logscrdesc/Width")).filter(|&v| v > 0).unwrap_or(fw);
        let ch = gq.as_ref().and_then(|q| num(q, "/logscrdesc/Height")).filter(|&v| v > 0).unwrap_or(fh);
        let (cwu, chu) = (cw as usize, ch as usize);
        if cw == 0 || ch == 0 || cw > FULL_MAX || ch > FULL_MAX || cwu * chu * 4 * n > BUDGET {
            return None;
        }
        let mut canvas = vec![0u8; cwu * chu * 4];
        let mut frames: Vec<Vec<u8>> = Vec::with_capacity(n);
        let mut delays = Vec::with_capacity(n);
        let mut px = Vec::new();
        for i in 0..n {
            let Ok(fr) = dec.GetFrame(i as u32) else { break };
            let q = fr.GetMetadataQueryReader().ok();
            let get = |name: &str| q.as_ref().and_then(|q| num(q, name));
            let (x0, y0) = (get("/imgdesc/Left").unwrap_or(0) as usize, get("/imgdesc/Top").unwrap_or(0) as usize);
            // Tarayıcılar gibi: 20 ms'den kısa süre 100 ms sayılır.
            let d = get("/grctlext/Delay").unwrap_or(10) * 10;
            delays.push(if d < 20 { 100 } else { d });
            let disposal = get("/grctlext/Disposal").unwrap_or(0);
            let (mut w, mut h) = (0, 0);
            if fr.GetSize(&mut w, &mut h).is_err() {
                break;
            }
            let Ok(conv) = f.CreateFormatConverter() else { break };
            if conv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).is_err() {
                break;
            }
            px.resize(w as usize * h as usize * 4, 0);
            if conv.CopyPixels(std::ptr::null(), w * 4, &mut px).is_err() {
                break;
            }
            let saved = (disposal == 3).then(|| canvas.clone());
            let (rw, rh) = ((w as usize).min(cwu.saturating_sub(x0)), (h as usize).min(chu.saturating_sub(y0)));
            for y in 0..rh {
                let src = &px[y * w as usize * 4..][..rw * 4];
                let dst = &mut canvas[((y0 + y) * cwu + x0) * 4..][..rw * 4];
                // GIF saydamlığı ikili: saydam olmayan pikseli yaz.
                for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.chunks_exact(4)) {
                    if s[3] != 0 {
                        d.copy_from_slice(s);
                    }
                }
            }
            frames.push(canvas.clone());
            match disposal {
                2 => {
                    for y in 0..rh {
                        canvas[((y0 + y) * cwu + x0) * 4..][..rw * 4].fill(0);
                    }
                }
                3 => canvas = saved.unwrap_or(canvas),
                _ => {}
            }
        }
        if frames.len() < 2 {
            return None;
        }
        delays.truncate(frames.len());
        let data = frames.remove(0);
        Some(Pixels { w: cw, h: ch, ow: cw, oh: ch, data, more: frames, delays })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exif_orientation_maps_to_wic() {
        assert_eq!(flip_for(1), WICBitmapTransformRotate0);
        assert_eq!(flip_for(0), WICBitmapTransformRotate0);
        assert_eq!(flip_for(99), WICBitmapTransformRotate0);
        assert_eq!(flip_for(3), WICBitmapTransformRotate180);
        assert_eq!(flip_for(6), WICBitmapTransformRotate90);
        assert_eq!(flip_for(8), WICBitmapTransformRotate270);
        assert_eq!(flip_for(5).0, WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0);
    }
}
