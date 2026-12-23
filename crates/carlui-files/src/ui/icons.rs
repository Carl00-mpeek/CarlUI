//! Satır simgeleri. Çoğu dosyanın simgesi yalnızca uzantısına bağlıdır:
//! uzantı başına bir kez, diske gitmeden (`SHGFI_USEFILEATTRIBUTES`) okunur.
//! Kendine özgü simgesi olan türler (exe, ico, lnk) yalnızca yerel diskteyse
//! dosyanın kendisinden okunur. Her karede en çok birkaç simge okunur;
//! bitmap'ler çizim hedefine bağlı olduğundan hedef değişince önbellek boşalır.

use super::Loc;
use crate::fsx::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use windows::{
    core::*,
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES},
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::DestroyIcon},
    },
};

pub struct Icons {
    wic: IWICImagingFactory,
    cache: HashMap<String, Option<ID2D1Bitmap>>,
    drives: HashMap<char, u32>,
    budget: u32,
    pub missed: bool,
    rt: usize,
    thumbs: Thumbs,
}

fn own_icon(ext: &str) -> bool {
    matches!(ext, "exe" | "ico" | "lnk" | "url" | "cur" | "scr" | "msc")
}

impl Icons {
    pub fn new() -> Result<Self> {
        Ok(Self { wic: unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? }, cache: HashMap::new(), drives: HashMap::new(), budget: 0, missed: false, rt: 0, thumbs: Thumbs::new() })
    }

    pub fn frame(&mut self, rt: &ID2D1RenderTarget, n: u32) {
        let raw = rt.as_raw() as usize;
        if raw != self.rt {
            self.rt = raw;
            self.cache.clear();
            self.thumbs.reset();
        }
        self.budget = n;
        self.missed = false;
    }

    /// Resim dosyasının küçük resmi (en uzun kenar `px`) ve resmin asıl boyutu.
    pub fn thumb(&mut self, rt: &ID2D1RenderTarget, path: &Path, mtime: u64, px: u32) -> Option<(ID2D1Bitmap, (u32, u32))> {
        self.thumbs.get(rt, path, mtime, px, &mut self.missed)
    }

    fn drive_type(&mut self, path: &str) -> u32 {
        let Some(letter) = path.chars().next().filter(|c| c.is_ascii_alphabetic() && path[1..].starts_with(":\\")) else { return 0 };
        let l = letter.to_ascii_uppercase();
        *self.drives.entry(l).or_insert_with(|| unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) })
    }

    /// Diskte olmayan (arşiv içi) öğeler için `real` false verilir.
    pub fn get(&mut self, rt: &ID2D1RenderTarget, e: &Entry, real: bool) -> Option<ID2D1Bitmap> {
        let full = e.path.to_string_lossy();
        let ext = e.ext();
        // Sürücü kökü ya da kendine özgü simgeli dosya: tam yolla.
        let root = e.drive != 0;
        let by_path = real && (root || (own_icon(&ext) && self.drive_type(&full) == 3));
        let key = if by_path {
            full.to_lowercase()
        } else if e.dir {
            "<dir>".into()
        } else {
            format!(".{ext}")
        };
        if let Some(b) = self.cache.get(&key) {
            return b.clone();
        }
        if self.budget == 0 {
            self.missed = true;
            return None;
        }
        self.budget -= 1;
        let bmp = unsafe {
            let mut sfi = SHFILEINFOW::default();
            let (name, attr, flags) = if by_path {
                (HSTRING::from(full.as_ref()), FILE_FLAGS_AND_ATTRIBUTES(0), SHGFI_ICON | SHGFI_LARGEICON)
            } else if e.dir {
                (HSTRING::from("klasor"), FILE_ATTRIBUTE_DIRECTORY, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES)
            } else {
                (HSTRING::from(format!("dosya.{ext}")), FILE_ATTRIBUTE_NORMAL, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES)
            };
            let ok = SHGetFileInfoW(&name, attr, Some(&mut sfi), std::mem::size_of::<SHFILEINFOW>() as u32, flags) != 0 && !sfi.hIcon.is_invalid();
            if ok {
                let b = carlui_ui::icons::hicon_bitmap(&self.wic, sfi.hIcon).ok().and_then(|c| rt.CreateBitmapFromWicBitmap(&c, None).ok());
                let _ = DestroyIcon(sfi.hIcon);
                b
            } else {
                None
            }
        };
        self.cache.insert(key, bmp.clone());
        bmp
    }

    /// Sol menü satırının renkli simgesi (küçük boy). `plain`: ağaçtaki sıradan klasör.
    /// Yalnız yerel diskteki klasörün kendi simgesi okunur; ağ ve çıkarılabilir sürücüde
    /// hazır simge kullanılır, erişilemeyen yol çizimi bekletmesin.
    pub fn side(&mut self, rt: &ID2D1RenderTarget, loc: &Loc, plain: bool) -> Option<ID2D1Bitmap> {
        enum Src {
            Stock(SHSTOCKICONID),
            Own(String),
        }
        let src = match loc {
            Loc::Drives => Src::Stock(SIID_DESKTOPPC),
            Loc::Trash => Src::Stock(SIID_RECYCLER),
            Loc::Dir(_) if plain => Src::Stock(SIID_FOLDER),
            Loc::Dir(d) => {
                let full = d.to_string_lossy().into_owned();
                let root = d.parent().is_none();
                match self.drive_type(&full) {
                    3 => Src::Own(full),
                    2 if root => Src::Stock(SIID_DRIVEREMOVE),
                    4 if root => Src::Stock(SIID_DRIVENET),
                    5 if root => Src::Stock(SIID_DRIVECD),
                    _ if root => Src::Stock(SIID_DRIVEFIXED),
                    _ => Src::Stock(SIID_FOLDER),
                }
            }
            _ => return None,
        };
        let key = match &src {
            Src::Stock(id) => format!("<yan>{}", id.0),
            Src::Own(p) => format!("<yan>{}", p.to_lowercase()),
        };
        if let Some(b) = self.cache.get(&key) {
            return b.clone();
        }
        if self.budget == 0 {
            self.missed = true;
            return None;
        }
        self.budget -= 1;
        let icon = unsafe {
            match &src {
                Src::Stock(id) => {
                    let mut i = SHSTOCKICONINFO { cbSize: std::mem::size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
                    SHGetStockIconInfo(*id, SHGSI_ICON | SHGSI_SMALLICON, &mut i).ok().map(|_| i.hIcon)
                }
                Src::Own(p) => {
                    let mut i = SHFILEINFOW::default();
                    let n = SHGetFileInfoW(&HSTRING::from(p.as_str()), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut i), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_SMALLICON);
                    (n != 0).then_some(i.hIcon)
                }
            }
        };
        let bmp = icon.filter(|h| !h.is_invalid()).and_then(|h| {
            let b = carlui_ui::icons::hicon_bitmap(&self.wic, h).ok().and_then(|c| unsafe { rt.CreateBitmapFromWicBitmap(&c, None).ok() });
            let _ = unsafe { DestroyIcon(h) };
            b
        });
        self.cache.insert(key, bmp.clone());
        bmp
    }
}

// ---------------------------------------------------------------- küçük resimler

/// WIC'in (kurulu kodeklerle) çözebildiği resim türleri. Önizleme, dosyayı
/// hangi uygulama açarsa açsın doğrudan dosyadan çıkarılır.
pub fn is_image(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "bmp" | "dib" | "gif" | "tif" | "tiff" | "ico" | "webp" | "heic" | "heif" | "avif" | "jxr" | "wdp" | "hdp" | "dds" | "jxl")
}

/// Çözülmüş küçük resim: önceden çarpılmış BGRA ve resmin asıl boyutu.
struct Pixels {
    w: u32,
    h: u32,
    data: Vec<u8>,
    full: (u32, u32),
}

type Job = (String, PathBuf, u32);

/// Arka planda çözen iş parçacığı. En son istenen önce çözülür (kaydırınca
/// eski istekler beklemesin); kuyruk sınırlıdır.
pub struct Thumbs {
    queue: Arc<(Mutex<Vec<Job>>, Condvar)>,
    done: Arc<Mutex<Vec<(String, Option<Pixels>)>>>,
    raw: HashMap<String, Option<Pixels>>,
    wanted: HashSet<String>,
    bitmaps: HashMap<String, Option<(ID2D1Bitmap, (u32, u32))>>,
}

impl Thumbs {
    pub fn new() -> Self {
        let queue: Arc<(Mutex<Vec<Job>>, Condvar)> = Arc::default();
        let done: Arc<Mutex<Vec<(String, Option<Pixels>)>>> = Arc::default();
        let (q, d) = (queue.clone(), done.clone());
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(wic) = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) else { return };
            loop {
                let job = {
                    let mut v = q.0.lock().unwrap_or_else(|e| e.into_inner());
                    while v.is_empty() {
                        v = q.1.wait(v).unwrap_or_else(|e| e.into_inner());
                    }
                    v.pop()
                };
                let Some((key, path, px)) = job else { continue };
                let px = decode(&wic, &path, px);
                d.lock().unwrap_or_else(|e| e.into_inner()).push((key, px));
            }
        });
        Self { queue, done, raw: HashMap::new(), wanted: HashSet::new(), bitmaps: HashMap::new() }
    }

    /// Çizim hedefi değişti: bitmap'ler yeniden yapılır (pikseller kalır).
    pub fn reset(&mut self) {
        self.bitmaps.clear();
    }

    /// Hazırsa küçük resim ve resmin asıl boyutu. Hazır değilse istenir;
    /// `pending` true olur (çizim sürsün diye).
    pub fn get(&mut self, rt: &ID2D1RenderTarget, path: &Path, mtime: u64, px: u32, pending: &mut bool) -> Option<(ID2D1Bitmap, (u32, u32))> {
        let key = format!("{px}|{mtime}|{}", path.to_string_lossy().to_lowercase());
        if let Some(b) = self.bitmaps.get(&key) {
            return b.clone();
        }
        let fresh: Vec<_> = std::mem::take(&mut *self.done.lock().unwrap_or_else(|e| e.into_inner()));
        for (k, v) in fresh {
            self.wanted.remove(&k);
            self.raw.insert(k, v);
        }
        if self.raw.len() > 3000 {
            self.raw.clear();
            self.bitmaps.clear();
        }
        match self.raw.get(&key) {
            Some(Some(px)) => {
                let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                let b = unsafe { rt.CreateBitmap(D2D_SIZE_U { width: px.w, height: px.h }, Some(px.data.as_ptr() as _), px.w * 4, &props) }.ok().map(|b| (b, px.full));
                self.bitmaps.insert(key, b.clone());
                b
            }
            Some(None) => {
                self.bitmaps.insert(key, None);
                None
            }
            None => {
                if self.wanted.insert(key.clone()) {
                    let mut v = self.queue.0.lock().unwrap_or_else(|e| e.into_inner());
                    if v.len() >= 200 {
                        if let Some((k, ..)) = v.first().cloned() {
                            self.wanted.remove(&k);
                        }
                        v.remove(0);
                    }
                    v.push((key, path.to_path_buf(), px));
                    self.queue.1.notify_one();
                }
                *pending = true;
                None
            }
        }
    }
}

/// Resmi en uzun kenarı `max` piksel olacak biçimde çözer.
fn decode(wic: &IWICImagingFactory, path: &Path, max: u32) -> Option<Pixels> {
    unsafe {
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let s = (max as f32 / w.max(h) as f32).min(1.0);
        let (tw, th) = (((w as f32 * s).round() as u32).max(1), ((h as f32 * s).round() as u32).max(1));
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let mut data = vec![0u8; (tw * th * 4) as usize];
        conv.CopyPixels(std::ptr::null(), tw * 4, &mut data).ok()?;
        Some(Pixels { w: tw, h: th, data, full: (w, h) })
    }
}
