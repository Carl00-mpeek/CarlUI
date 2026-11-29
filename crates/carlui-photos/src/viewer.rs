//! Bu modül "Windows Fotoğraflar gibi rahat bir görüntüleyici" isteğini
//! çözüyor: üstte dosya adı ve araç çubuğu, ortada resim, altta küçük resim
//! şeridi ve sağ altta yakınlaştırma denetimi. Klasördeki diğer resimlere
//! oklarla, şeritle ya da ← → tuşlarıyla geçilir.
//!
//! **Yerleşim (Fotoğraflar ile aynı):** resim açılınca alana sığdırılır ve
//! ortalanır; alandan küçük resimler büyütülmez, %100'de ortada durur.
//! Yakınlaştırınca resim bir eksende alandan küçük kaldıkça o eksende ortada
//! kalır; büyüyünce kenarlarından öteye kaydırılamaz. Pencere boyutu ya da
//! bilgi paneli değişirse "sığdır" kipindeki resim yeniden sığdırılır.
//!
//! **Yumuşak geçiş:** kamera (yakınlık, kaydırma, döndürme) bir hedefe üstel
//! olarak yaklaşır. Yakınlık ve kaydırma aynı oranla ilerlediği için imlecin
//! altındaki nokta animasyonun her karesinde yerinde kalır. Sürükleyip
//! bırakınca hız korunur ve resim süzülerek durur; kenardan taşan sürükleme
//! lastik gibi direnir ve bırakınca geri yaylanır.

use crate::{
    decode::{Done, Loader, Pixels},
    video::{self, Video},
};
use carlui_ui::{
    glassmenu::{self, Icon, Row},
    paint::{Align, Painter, R, TEXT},
    tween,
    view::{Ctx, View},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::*,
            Gdi::*,
        },
        Storage::FileSystem::FileTimeToLocalFileTime,
        UI::{
            Controls::Dialogs::*,
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

pub const EXTS: [&str; 20] = ["jpg", "jpeg", "jpe", "jfif", "png", "bmp", "dib", "gif", "tif", "tiff", "ico", "webp", "heic", "heif", "avif", "jxr", "wdp", "hdp", "dds", "jxl"];
pub const VIDEO_EXTS: [&str; 13] = ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp"];

const TOP: f32 = 48.0;
const BOTTOM: f32 = 48.0;
const STRIP: f32 = 76.0;
const CELL: f32 = 54.0;
const GAP: f32 = 6.0;
const INFO_W: f32 = 300.0;
/// Kamera yaklaşma hızı (1/sn; 14 ≈ 0,3 sn'de oturur).
const SPEED: f32 = 14.0;
/// Bırakılan sürüklemenin süzülme hızı (daha yavaş = uzun süzülme).
const GLIDE: f32 = 5.5;
const MAX_ZOOM: f32 = 16.0;
const FADE_MS: f32 = 200.0;

#[derive(Clone, Debug, PartialEq)]
pub enum A {
    Canvas,
    Prev,
    Next,
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    Slider,
    Rotate,
    Delete,
    Info,
    Full,
    More,
    Strip,
    Thumb(usize),
    Open,
    Play,
    Seek,
    Mute,
    Volume,
}

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn is_video(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Gezgin'deki gibi doğal sıralı klasör listesi ve açılan dosyanın sırası.
pub fn folder(start: &Path) -> (Vec<PathBuf>, usize) {
    let (dir, want) = if start.is_dir() { (start.to_path_buf(), None) } else { (start.parent().map(Path::to_path_buf).unwrap_or_default(), Some(start.to_path_buf())) };
    let mut v: Vec<(HSTRING, PathBuf)> = std::fs::read_dir(&dir)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_file() && (is_image(p) || is_video(p))).map(|p| (HSTRING::from(p.file_name().unwrap_or_default()), p)).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| unsafe { StrCmpLogicalW(PCWSTR(a.0.as_ptr()), PCWSTR(b.0.as_ptr())) }.cmp(&0));
    let mut list: Vec<PathBuf> = v.into_iter().map(|(_, p)| p).collect();
    let idx = match want {
        Some(w) => match list.iter().position(|p| p == &w) {
            Some(i) => i,
            None => {
                // Uzantısı tanınmayan ama elle açılan dosya: yine de göster.
                list.insert(0, w);
                0
            }
        },
        None => 0,
    };
    (list, idx)
}

struct Gpu {
    bmp: ID2D1Bitmap,
    w: u32,
    h: u32,
    ow: u32,
    oh: u32,
    /// Hareketli GIF: sonraki kareler ve tüm karelerin süreleri (ms).
    more: Vec<ID2D1Bitmap>,
    delays: Vec<u32>,
}

impl Gpu {
    /// `t` anında gösterilecek kare (durağan resimde hep ilki).
    fn at(&self, t: Instant) -> &ID2D1Bitmap {
        let total: u32 = self.delays.iter().sum();
        if self.more.is_empty() || total == 0 {
            return &self.bmp;
        }
        let mut ms = (t.elapsed().as_millis() % total as u128) as u32;
        for (i, d) in self.delays.iter().enumerate() {
            if ms < *d {
                return if i == 0 { &self.bmp } else { self.more.get(i - 1).unwrap_or(&self.bmp) };
            }
            ms -= d;
        }
        &self.bmp
    }
}

enum Slot {
    Pending(Pixels),
    Ready(Gpu),
    Failed,
}

impl Slot {
    fn dims(&self) -> Option<(u32, u32)> {
        match self {
            Slot::Pending(p) => Some((p.ow, p.oh)),
            Slot::Ready(g) => Some((g.ow, g.oh)),
            Slot::Failed => None,
        }
    }
    fn gpu(&self) -> Option<&Gpu> {
        match self {
            Slot::Ready(g) => Some(g),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
struct Cam {
    /// Ekran pikseli / asıl resim pikseli.
    z: f32,
    /// Resim merkezinin alan merkezine uzaklığı (DIP).
    ox: f32,
    oy: f32,
    /// Döndürme (derece, saat yönü).
    a: f32,
}

struct Drag {
    start: (f32, f32),
    o: (f32, f32),
    samples: Vec<(Instant, f32, f32)>,
}

struct Leaving {
    bmp: ID2D1Bitmap,
    m: Matrix3x2,
    w: u32,
    h: u32,
}

struct Info {
    size: u64,
    modified: String,
}

pub struct Viewer {
    items: Vec<PathBuf>,
    idx: usize,
    loader: Loader,
    full: HashMap<PathBuf, Slot>,
    thumbs: HashMap<PathBuf, Slot>,
    rt_id: usize,
    hwnd: HWND,

    cur: Cam,
    tgt: Cam,
    pan_speed: f32,
    fit: bool,
    quarter: i32,
    /// Yeni resmin boyutu henüz bilinmiyor: ilk bilindiği karede kamera sığdırılır.
    fresh: bool,
    appear: Option<Instant>,
    leaving: Option<Leaving>,
    last_m: Option<(Matrix3x2, u32, u32)>,

    vp: R,
    win: (f32, f32),
    s: f32,
    last_frame: Option<Instant>,
    drag: Option<Drag>,
    slider_drag: bool,
    slider_r: R,
    last_press: Option<(Instant, (f32, f32))>,
    strip_on: bool,
    strip_x: f32,
    strip_range: (usize, usize),
    info_on: bool,
    info: Option<Info>,
    fullscreen: Option<WINDOWPLACEMENT>,
    mouse: (f32, f32),

    /// Geçerli öğe videoysa oynatıcısı ve son karesi.
    video: Option<Video>,
    video_err: bool,
    vbmp: Option<ID2D1Bitmap>,
    vgpu: Option<Gpu>,
    vsize: Option<(u32, u32)>,
    volume: f64,
    muted: bool,
    seek_drag: bool,
    vol_drag: bool,
    seek_r: R,
    vol_r: R,
    /// Hareketli GIF saati (resim açılınca sıfırlanır).
    anim_t0: Instant,
}

fn mul(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

fn mat(m11: f32, m12: f32, m21: f32, m22: f32, x: f32, y: f32) -> Matrix3x2 {
    Matrix3x2 { M11: m11, M12: m12, M21: m21, M22: m22, M31: x, M32: y }
}

fn human(n: u64) -> String {
    let f = n as f64;
    let (v, u) = if f >= 1e9 { (f / 1e9, "GB") } else if f >= 1e6 { (f / 1e6, "MB") } else if f >= 1e3 { (f / 1e3, "KB") } else { (f, "B") };
    let s = if u == "B" { format!("{n} B") } else { format!("{v:.1} {u}") };
    if carlui_core::lang::is_tr() {
        s.replace('.', ",")
    } else {
        s
    }
}

/// Dosya zamanı → yerel "gg.aa.yyyy ss:dd".
fn local_time(t: std::time::SystemTime) -> String {
    let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) else { return String::new() };
    let ft = (d.as_secs() + 11_644_473_600) * 10_000_000 + d.subsec_nanos() as u64 / 100;
    let utc = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let mut loc = FILETIME::default();
    let ft = if unsafe { FileTimeToLocalFileTime(&utc, &mut loc) }.is_ok() { (loc.dwHighDateTime as u64) << 32 | loc.dwLowDateTime as u64 } else { ft };
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant'ın civil_from_days algoritması.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day:02}.{month:02}.{year} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

impl Viewer {
    pub fn new(items: Vec<PathBuf>, idx: usize) -> Self {
        let mut v = Self {
            items,
            idx,
            loader: Loader::new(),
            full: HashMap::new(),
            thumbs: HashMap::new(),
            rt_id: 0,
            hwnd: HWND::default(),
            cur: Cam { z: 1.0, ..Default::default() },
            tgt: Cam { z: 1.0, ..Default::default() },
            pan_speed: SPEED,
            fit: true,
            quarter: 0,
            fresh: true,
            appear: None,
            leaving: None,
            last_m: None,
            vp: R::new(0.0, 0.0, 1.0, 1.0),
            win: (0.0, 0.0),
            s: 1.0,
            last_frame: None,
            drag: None,
            slider_drag: false,
            slider_r: R::new(0.0, 0.0, 0.0, 0.0),
            last_press: None,
            strip_on: true,
            strip_x: f32::NAN,
            strip_range: (0, 0),
            info_on: false,
            info: None,
            fullscreen: None,
            mouse: (-1.0, -1.0),
            video: None,
            video_err: false,
            vbmp: None,
            vgpu: None,
            vsize: None,
            volume: 1.0,
            muted: false,
            seek_drag: false,
            vol_drag: false,
            seek_r: R::new(0.0, 0.0, 0.0, 0.0),
            vol_r: R::new(0.0, 0.0, 0.0, 0.0),
            anim_t0: Instant::now(),
        };
        v.request();
        v.load_info();
        v
    }

    fn path(&self) -> Option<&PathBuf> {
        self.items.get(self.idx)
    }

    pub fn title(&self) -> String {
        let app = t!("CarlUI Fotoğraflar", "CarlUI Photos");
        match self.path().and_then(|p| p.file_name()) {
            Some(n) => format!("{} - {app}", n.to_string_lossy()),
            None => app.to_string(),
        }
    }

    fn set_title(&self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = SetWindowTextW(self.hwnd, &HSTRING::from(self.title()));
            }
        }
    }

    fn load_info(&mut self) {
        self.info = self.path().and_then(|p| std::fs::metadata(p).ok()).map(|m| Info { size: m.len(), modified: m.modified().map(local_time).unwrap_or_default() });
    }

    /// Arka plan işçilerine neyin gerektiğini söyler; gereksizleri bellekten atar.
    fn request(&mut self) {
        let n = self.items.len();
        if n == 0 {
            self.loader.want_full(Vec::new());
            self.loader.want_thumbs(Vec::new());
            return;
        }
        let near: Vec<usize> = [self.idx, (self.idx + 1) % n, (self.idx + n - 1) % n].into_iter().collect();
        let keep: Vec<&PathBuf> = near.iter().map(|&i| &self.items[i]).collect();
        self.full.retain(|p, _| keep.contains(&p));
        let jobs: Vec<PathBuf> = near.iter().map(|&i| self.items[i].clone()).filter(|p| !self.full.contains_key(p)).fold(Vec::new(), |mut v, p| {
            if !v.contains(&p) {
                v.push(p);
            }
            v
        });
        self.loader.want_full(jobs);
        let (a, b) = self.strip_range;
        // Şerit aralığı eski olabilir (silme sonrası, ya da şerit kayarken ilk
        // hücre listenin ötesinde): dilim sınırları listeye sığsın.
        let hi = (b + 40).min(n);
        let lo = a.saturating_sub(40).min(hi);
        let window: Vec<&PathBuf> = self.items[lo..hi].iter().collect();
        self.thumbs.retain(|p, _| window.contains(&p));
        // Önce geçerli resim (tam boy gelene kadar onu gösteririz), sonra şerit.
        let mut t: Vec<PathBuf> = Vec::new();
        for i in std::iter::once(self.idx).chain(a..b.min(n)) {
            let p = &self.items[i];
            if !self.thumbs.contains_key(p) && !t.contains(p) {
                t.push(p.clone());
            }
        }
        self.loader.want_thumbs(t);
    }

    fn go(&mut self, i: usize, animate: bool) {
        if self.items.is_empty() {
            return;
        }
        let i = i.min(self.items.len() - 1);
        if i == self.idx && !self.fresh {
            return;
        }
        // Eski resim yeni resim belirene kadar yerinde kalır, sonra solar.
        self.leaving = if animate {
            self.last_m.as_ref().and_then(|(m, w, h)| self.shown_gpu().map(|g| Leaving { bmp: g.at(self.anim_t0).clone(), m: *m, w: *w, h: *h }))
        } else {
            None
        };
        self.drop_video();
        self.idx = i;
        self.fresh = true;
        self.fit = true;
        self.quarter = 0;
        self.appear = None;
        self.drag = None;
        self.request();
        self.load_info();
        self.set_title();
    }

    fn step(&mut self, d: i32) {
        let n = self.items.len() as i32;
        if n > 1 {
            self.go(((self.idx as i32 + d).rem_euclid(n)) as usize, true);
        }
    }

    fn is_vid(&self) -> bool {
        self.path().is_some_and(|p| is_video(p))
    }

    /// Oynatıcıyı kapatır (gezinirken, silmeden önce).
    fn drop_video(&mut self) {
        self.video = None;
        self.video_err = false;
        self.vbmp = None;
        self.vgpu = None;
        self.vsize = None;
        self.seek_drag = false;
        self.vol_drag = false;
        self.anim_t0 = Instant::now();
    }

    /// Geçerli öğe videoysa oynatıcıyı açar ve yeni kareyi alır.
    fn pump_video(&mut self, rt: &ID2D1RenderTarget) {
        if !self.is_vid() || self.video_err || self.hwnd.is_invalid() {
            return;
        }
        if self.video.is_none() {
            let Some(p) = self.path().cloned() else { return };
            match Video::open(&p, self.loader.hwnd.clone(), self.volume, self.muted) {
                Ok(v) => self.video = Some(v),
                Err(e) => {
                    carlui_core::warn!("photos: video açılamadı {}: {e}", p.display());
                    self.video_err = true;
                    return;
                }
            }
        }
        let Some(v) = self.video.as_mut() else { return };
        if v.failed() {
            self.video_err = true;
            return;
        }
        let size = v.size();
        if v.frame(rt, &mut self.vbmp) {
            if let (Some(b), Some((w, h))) = (&self.vbmp, size) {
                self.vgpu = Some(Gpu { bmp: b.clone(), w, h, ow: w, oh: h, more: Vec::new(), delays: Vec::new() });
            }
        }
        if size.is_some() && self.vsize.is_none() && self.vgpu.is_some() {
            // Poster yerine asıl boyut geldi: aynı oranda olduğu için yeniden
            // sığdırmak görünürde bir şey değiştirmez.
            if self.fit {
                self.fresh = true;
            }
            self.vsize = size;
        }
    }

    /// Geçerli resmin çizilebilen hali (video karesi, tam boy, yoksa küçük resim).
    fn shown_gpu(&self) -> Option<&Gpu> {
        if self.vsize.is_some() {
            if let Some(g) = &self.vgpu {
                return Some(g);
            }
        }
        let p = self.path()?;
        self.full.get(p).and_then(Slot::gpu).or_else(|| self.thumbs.get(p).and_then(Slot::gpu))
    }

    /// Asıl (döndürülmemiş) boyut.
    fn raw_dims(&self) -> Option<(u32, u32)> {
        if let Some(s) = self.vsize {
            return Some(s);
        }
        let p = self.path()?;
        self.full.get(p).and_then(Slot::dims).or_else(|| self.thumbs.get(p).and_then(Slot::dims))
    }

    fn dims(&self) -> Option<(f32, f32)> {
        let (w, h) = self.raw_dims()?;
        Some(if self.quarter % 2 != 0 { (h as f32, w as f32) } else { (w as f32, h as f32) })
    }

    fn failed(&self) -> bool {
        if self.is_vid() {
            return self.video_err;
        }
        self.path().is_some_and(|p| matches!(self.full.get(p), Some(Slot::Failed)))
    }

    fn fit_zoom(&self) -> f32 {
        let Some((w, h)) = self.dims() else { return 1.0 };
        // Resimler büyütülmez; videolar (Filmler ve TV gibi) alanı doldurur.
        let cap = if self.is_vid() { f32::MAX } else { 1.0 };
        ((self.vp.w * self.s) / w).min((self.vp.h * self.s) / h).min(cap).max(1e-4)
    }

    fn limits(&self, z: f32) -> (f32, f32) {
        let Some((w, h)) = self.dims() else { return (0.0, 0.0) };
        (((w * z / self.s - self.vp.w) / 2.0).max(0.0), ((h * z / self.s - self.vp.h) / 2.0).max(0.0))
    }

    fn clamp(&self, mut c: Cam) -> Cam {
        let (lx, ly) = self.limits(c.z);
        c.ox = c.ox.clamp(-lx, lx);
        c.oy = c.oy.clamp(-ly, ly);
        c
    }

    fn min_zoom(&self) -> f32 {
        self.fit_zoom().min(1.0)
    }

    fn max_zoom(&self) -> f32 {
        MAX_ZOOM.max(self.fit_zoom() * 2.0)
    }

    /// Hedef yakınlığı `z1` yapar; `at` (DIP, pencere) noktası yerinde kalır.
    fn zoom_to(&mut self, z1: f32, at: Option<(f32, f32)>) {
        if self.dims().is_none() {
            return;
        }
        let z1 = z1.clamp(self.min_zoom(), self.max_zoom());
        let z0 = self.tgt.z.max(1e-4);
        let (cx, cy) = (self.vp.x + self.vp.w / 2.0, self.vp.y + self.vp.h / 2.0);
        let (px, py) = at.map(|(x, y)| (x - cx, y - cy)).unwrap_or((0.0, 0.0));
        // Hedef kaydırma da şu anki kameradan değil hedeften hesaplanır: art arda
        // tekerlek çevirmek animasyon ortasında da aynı noktaya yaklaşır.
        let c = Cam { z: z1, ox: px - (px - self.tgt.ox) * z1 / z0, oy: py - (py - self.tgt.oy) * z1 / z0, a: self.tgt.a };
        self.tgt = self.clamp(c);
        self.fit = z1 <= self.fit_zoom() * 1.0001;
        self.pan_speed = SPEED;
    }

    fn zoom_by(&mut self, f: f32, at: Option<(f32, f32)>) {
        let z = self.tgt.z * f;
        self.zoom_to(z, at);
    }

    fn fit_now(&mut self) {
        self.fit = true;
        self.tgt = Cam { z: self.fit_zoom(), ox: 0.0, oy: 0.0, a: self.tgt.a };
        self.pan_speed = SPEED;
    }

    fn rotate(&mut self) {
        if self.dims().is_none() {
            return;
        }
        self.quarter += 1;
        self.tgt.a = self.quarter as f32 * 90.0;
        // Döndürünce Fotoğraflar gibi yeniden sığdır.
        self.fit_now();
    }

    fn delete(&mut self) {
        let Some(p) = self.path().cloned() else { return };
        // Oynatıcı dosyayı açık tutar: silmeden önce kapat.
        self.drop_video();
        let from: Vec<u16> = p.as_os_str().encode_wide_z();
        let mut op = SHFILEOPSTRUCTW { hwnd: self.hwnd, wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING).0 as u16, ..Default::default() };
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted.as_bool() || p.exists() {
            return;
        }
        carlui_core::info!("photos: geri dönüşüme {}", p.display());
        self.full.remove(&p);
        self.thumbs.remove(&p);
        self.items.remove(self.idx);
        self.leaving = None;
        let i = self.idx.min(self.items.len().saturating_sub(1));
        self.idx = usize::MAX;
        if self.items.is_empty() {
            self.idx = 0;
            self.request();
            self.info = None;
            self.set_title();
        } else {
            self.idx = i;
            self.fresh = true;
            self.go(i, false);
        }
    }

    fn open_dialog(&mut self) {
        let mut buf = vec![0u16; 4096];
        let pats = EXTS.iter().chain(VIDEO_EXTS.iter()).map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
        let filter: Vec<u16> = format!("{}\0{pats}\0{}\0*.*\0\0", t!("Fotoğraflar ve videolar", "Photos and videos"), t!("Tüm dosyalar", "All files")).encode_utf16().collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
            let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
            let (items, idx) = folder(&p);
            self.items = items;
            self.full.clear();
            self.thumbs.clear();
            self.strip_x = f32::NAN;
            self.idx = usize::MAX;
            self.idx = idx;
            self.fresh = true;
            self.go(idx, false);
        }
    }

    fn toggle_full(&mut self) {
        let h = self.hwnd;
        unsafe {
            match self.fullscreen.take() {
                Some(wp) => {
                    SetWindowLongPtrW(h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize);
                    let _ = SetWindowPlacement(h, &wp);
                    let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
                }
                None => {
                    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                    let _ = GetWindowPlacement(h, &mut wp);
                    let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                    let _ = GetMonitorInfoW(mon, &mut mi);
                    let r = mi.rcMonitor;
                    SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                    let _ = SetWindowPos(h, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
                    self.fullscreen = Some(wp);
                }
            }
        }
    }

    fn more_menu(&mut self) {
        let Some(p) = self.path().cloned() else { return };
        let item = |id, tr: &str, en: &str, g| Row::Item { id, text: t!(tr, en).to_string(), icon: Icon::Glyph(g, None) };
        let rows = vec![
            item(0, "Dosya konumunu aç", "Open file location", '\u{E838}'),
            item(1, "Birlikte aç…", "Open with…", '\u{E7AC}'),
            item(2, "Yazdır", "Print", '\u{E749}'),
            Row::Sep,
            item(3, "Özellikler", "Properties", '\u{E946}'),
        ];
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let Some(id) = glassmenu::run(self.hwnd, rows, None, (pt.x, pt.y)) else { return };
        let ps = HSTRING::from(p.as_os_str());
        unsafe {
            match id {
                0 => {
                    ShellExecuteW(HWND::default(), w!("open"), w!("explorer.exe"), &HSTRING::from(format!("/select,\"{}\"", p.display())), PCWSTR::null(), SW_SHOWNORMAL);
                }
                1 => {
                    let mut info = OPENASINFO { pcszFile: PCWSTR(ps.as_ptr()), oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION, ..Default::default() };
                    let _ = SHOpenWithDialog(self.hwnd, &mut info);
                }
                2 => {
                    ShellExecuteW(self.hwnd, w!("print"), &ps, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
                }
                _ => {
                    let mut sei = SHELLEXECUTEINFOW {
                        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                        fMask: SEE_MASK_INVOKEIDLIST,
                        hwnd: self.hwnd,
                        lpVerb: w!("properties"),
                        lpFile: PCWSTR(ps.as_ptr()),
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    };
                    let _ = ShellExecuteExW(&mut sei);
                }
            }
        }
    }

    // ---- çizim ----

    /// Bitmap pikselinden DIP'e dönüşüm (alan merkezi + kamera).
    fn matrix(&self, c: &Cam, g: &Gpu) -> Matrix3x2 {
        let k = c.z * (g.ow as f32 / g.w as f32) / self.s;
        let (cx, cy) = (self.vp.x + self.vp.w / 2.0 + c.ox, self.vp.y + self.vp.h / 2.0 + c.oy);
        let r = c.a.to_radians();
        let (sn, cs) = r.sin_cos();
        let t1 = mat(1.0, 0.0, 0.0, 1.0, -(g.w as f32) / 2.0, -(g.h as f32) / 2.0);
        let sc = mat(k, 0.0, 0.0, k, 0.0, 0.0);
        let rot = mat(cs, sn, -sn, cs, 0.0, 0.0);
        let t2 = mat(1.0, 0.0, 0.0, 1.0, cx, cy);
        mul(&mul(&mul(&t1, &sc), &rot), &t2)
    }

    fn upload(rt: &ID2D1RenderTarget, p: &Pixels) -> Option<Gpu> {
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let bmp = unsafe { rt.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.data.as_ptr() as _), p.w * 4, &props) }.ok()?;
        let more = p.more.iter().filter_map(|d| unsafe { rt.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(d.as_ptr() as _), p.w * 4, &props) }.ok()).collect();
        Some(Gpu { bmp, w: p.w, h: p.h, ow: p.ow, oh: p.oh, more, delays: p.delays.clone() })
    }

    /// Bekleyen pikselleri GPU'ya taşır (kare başına bütçeli).
    fn uploads(&mut self, rt: &ID2D1RenderTarget) {
        let id = rt.as_raw() as usize;
        if id != self.rt_id {
            // Çizim yüzeyi yeniden kuruldu: eski bitmap'ler geçersiz.
            if self.rt_id != 0 {
                self.full.clear();
                self.thumbs.clear();
                self.leaving = None;
                self.vbmp = None;
                self.vgpu = None;
                self.request();
            }
            self.rt_id = id;
        }
        let cur = self.path().cloned();
        let mut full_budget = 1;
        for (p, slot) in self.full.iter_mut() {
            if full_budget == 0 && Some(p) != cur.as_ref() {
                continue;
            }
            if let Slot::Pending(px) = slot {
                *slot = Self::upload(rt, px).map(Slot::Ready).unwrap_or(Slot::Failed);
                full_budget -= 1;
            }
        }
        let mut budget = 8;
        for slot in self.thumbs.values_mut() {
            if budget == 0 {
                break;
            }
            if let Slot::Pending(px) = slot {
                *slot = Self::upload(rt, px).map(Slot::Ready).unwrap_or(Slot::Failed);
                budget -= 1;
            }
        }
    }

    fn advance(&mut self) {
        let now = Instant::now();
        let dt = self.last_frame.map(|t| (now - t).as_secs_f32()).unwrap_or(0.016).clamp(0.0, 0.05);
        self.last_frame = Some(now);
        let scale = carlui_core::theme::motion_scale();
        if scale <= 0.0 {
            self.cur = self.tgt;
            return;
        }
        let k = 1.0 - (-SPEED / scale * dt).exp();
        let kp = 1.0 - (-self.pan_speed / scale * dt).exp();
        let (c, t) = (&mut self.cur, self.tgt);
        c.z += (t.z - c.z) * k;
        c.ox += (t.ox - c.ox) * kp;
        c.oy += (t.oy - c.oy) * kp;
        c.a += (t.a - c.a) * k;
        if (t.z - c.z).abs() < t.z * 0.0004 {
            c.z = t.z;
        }
        if (t.ox - c.ox).abs() < 0.05 {
            c.ox = t.ox;
        }
        if (t.oy - c.oy).abs() < 0.05 {
            c.oy = t.oy;
        }
        if (t.a - c.a).abs() < 0.05 {
            c.a = t.a;
        }
    }

    fn fade(&self) -> f32 {
        let Some(t) = self.appear else { return 0.0 };
        let scale = carlui_core::theme::motion_scale();
        if scale <= 0.0 {
            return 1.0;
        }
        let x = (t.elapsed().as_secs_f32() * 1000.0 / (FADE_MS * scale)).min(1.0);
        1.0 - (1.0 - x) * (1.0 - x)
    }

    fn draw_image(&mut self, p: &mut Painter<A>, base: &Matrix3x2) {
        let dc: Option<ID2D1DeviceContext> = p.rt.cast().ok();
        let draw = |bmp: &ID2D1Bitmap, m: &Matrix3x2, w: u32, h: u32, alpha: f32| unsafe {
            p.rt.SetTransform(&mul(m, base));
            let dest = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
            match &dc {
                Some(dc) => dc.DrawBitmap(bmp, Some(&dest), alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
                None => p.rt.DrawBitmap(bmp, Some(&dest), alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
            }
            p.rt.SetTransform(base);
        };
        let shown = self.shown_gpu().map(|g| (g.at(self.anim_t0).clone(), self.matrix(&self.cur, g), g.w, g.h));
        if shown.is_some() && self.appear.is_none() {
            self.appear = Some(Instant::now());
        }
        let f = self.fade();
        unsafe {
            p.rt.PushAxisAlignedClip(&self.vp.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        if let Some(l) = &self.leaving {
            let a = if shown.is_some() { 1.0 - f } else { 1.0 };
            if a > 0.0 {
                draw(&l.bmp, &l.m, l.w, l.h, a);
            }
        }
        if let Some((bmp, m, w, h)) = &shown {
            draw(bmp, m, *w, *h, if self.leaving.is_some() { f } else { f.max(0.0001).sqrt() });
            self.last_m = Some((*m, *w, *h));
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
        if f >= 1.0 {
            self.leaving = None;
        }
    }

    fn gbtn(p: &mut Painter<A>, r: R, g: char, act: A, on: bool, alpha: f32) {
        let hv = tween::to(tween::at("g", r.x, r.y), if p.hover(r) { 1.0 } else { 0.0 }, 18.0);
        let bg = 0.09 * hv + if on { 0.12 } else { 0.0 };
        if bg > 0.0 {
            p.round(r, 6.0, 0xFFFFFF, bg * alpha);
        }
        p.glyph(g, r, 15.0, TEXT, 0.92 * alpha);
        if alpha > 0.2 {
            p.hit(r, act);
        }
    }

    fn paint_strip(&mut self, p: &mut Painter<A>, area: R, alpha: f32) {
        let n = self.items.len();
        let step = CELL + GAP;
        let target = area.x + area.w / 2.0 - (self.idx as f32 * step + CELL / 2.0);
        if self.strip_x.is_nan() {
            self.strip_x = target;
        }
        // Şerit kendi yumuşak kaydırmasıyla geçerli resmi ortalar.
        self.strip_x = tween::to(tween::key("strip"), target, 12.0);
        let x0 = self.strip_x;
        let first = (((area.x - x0) / step).floor().max(0.0)) as usize;
        let last = ((((area.right() - x0) / step).ceil()) as usize + 1).min(n);
        if (first, last) != self.strip_range {
            self.strip_range = (first, last);
            self.request();
        }
        unsafe {
            p.rt.PushAxisAlignedClip(&area.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        let cy = area.y + (area.h - CELL) / 2.0;
        for i in first..last {
            let r = R::new(x0 + i as f32 * step, cy, CELL, CELL);
            let sel = i == self.idx;
            let hv = p.hover(r);
            p.round(r, 6.0, 0xFFFFFF, 0.06 * alpha);
            if let Some(g) = self.thumbs.get(&self.items[i]).and_then(Slot::gpu) {
                // Kareye kırparak doldur (kapla).
                let (bw, bh) = (g.w as f32, g.h as f32);
                let side = bw.min(bh);
                let src = D2D_RECT_F { left: (bw - side) / 2.0, top: (bh - side) / 2.0, right: (bw + side) / 2.0, bottom: (bh + side) / 2.0 };
                let dst = r.inset(if sel { 3.0 } else { 0.0 }).d2d();
                let a = alpha * if sel || hv { 1.0 } else { 0.78 };
                unsafe { p.rt.DrawBitmap(&g.bmp, Some(&dst), a, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&src)) };
            }
            if is_video(&self.items[i]) {
                // Video işareti: köşede küçük oynat simgesi.
                let b = R::new(r.x + 4.0, r.bottom() - 20.0, 16.0, 16.0);
                p.round(b, 8.0, 0x000000, 0.6 * alpha);
                p.glyph('\u{E768}', b, 8.0, TEXT, 0.95 * alpha);
            }
            if sel {
                p.outline(r, 6.0, p.accent, alpha);
                p.outline(r.inset(1.0), 5.0, p.accent, alpha);
            } else if hv {
                p.outline(r, 6.0, 0xFFFFFF, 0.35 * alpha);
            }
            if alpha > 0.2 {
                p.hit(r, A::Thumb(i));
            }
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
    }

    fn paint_info(&self, p: &mut Painter<A>, r: R) {
        p.fill(r, 0x000000, 0.18);
        p.fill(R::new(r.x, r.y, 1.0, r.h), 0xFFFFFF, 0.08);
        let x = r.x + 20.0;
        let w = INFO_W - 40.0;
        p.text(t!("Bilgi", "Info"), R::new(x, r.y + 16.0, w, 26.0), 16.0, true, TEXT, 0.95, Align::Left);
        let Some(path) = self.path() else { return };
        let mut y = r.y + 58.0;
        let mut row = |label: &str, val: &str| {
            p.text(label, R::new(x, y, w, 18.0), 11.5, false, TEXT, 0.55, Align::Left);
            p.text(val, R::new(x, y + 18.0, w, 22.0), 13.0, false, TEXT, 0.92, Align::Left);
            y += 52.0;
        };
        row(t!("Ad", "Name"), &path.file_name().unwrap_or_default().to_string_lossy());
        if let Some((w0, h0)) = self.raw_dims() {
            let mp = (w0 as f64 * h0 as f64) / 1e6;
            let mp = if carlui_core::lang::is_tr() { format!("{mp:.1}").replace('.', ",") } else { format!("{mp:.1}") };
            row(t!("Boyutlar", "Dimensions"), &format!("{w0} × {h0}  ·  {mp} MP"));
        }
        if let Some(v) = self.video.as_ref().filter(|v| v.duration() > 0.0) {
            row(t!("Süre", "Length"), &video::clock(v.duration()));
        }
        if let Some(i) = &self.info {
            row(t!("Dosya boyutu", "File size"), &human(i.size));
            row(t!("Değiştirilme", "Modified"), &i.modified);
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
        row(t!("Tür", "Type"), &ext);
        row(t!("Konum", "Location"), &path.parent().map(|d| d.display().to_string()).unwrap_or_default());
    }

    fn slider_pos(&self, z: f32) -> f32 {
        let (lo, hi) = (self.min_zoom(), self.max_zoom());
        if hi <= lo {
            return 0.0;
        }
        ((z / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0)
    }

    fn slider_set(&mut self, x: f32) {
        let r = self.slider_r;
        let t = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let (lo, hi) = (self.min_zoom(), self.max_zoom());
        self.zoom_to(lo * (hi / lo).powf(t), None);
    }

    // ---- video ----

    fn play_pause(&mut self) {
        if let Some(v) = &self.video {
            v.toggle();
        }
    }

    fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if let Some(v) = &self.video {
            v.set_muted(self.muted);
        }
    }

    fn skip(&mut self, d: f64) {
        if let Some(v) = &self.video {
            v.seek(v.time() + d);
        }
    }

    fn seek_set(&mut self, x: f32) {
        let r = self.seek_r;
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
        if let Some(v) = &self.video {
            v.seek(t * v.duration());
        }
    }

    fn vol_set(&mut self, x: f32) {
        let r = self.vol_r;
        self.volume = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
        self.muted = self.volume <= 0.0;
        if let Some(v) = &self.video {
            v.set_volume(self.volume);
            v.set_muted(self.muted);
        }
    }

    /// Alt çubuğun ortasındaki video denetimi: oynat, süre, ilerleme, ses.
    fn paint_video_bar(&mut self, p: &mut Painter<A>, x0: f32, x1: f32, y: f32, ca: f32) {
        let Some(v) = &self.video else { return };
        let (playing, t, d) = (v.playing(), v.time(), v.duration());
        if x1 - x0 < 200.0 {
            return;
        }
        Self::gbtn(p, R::new(x0, y + 6.0, 36.0, 36.0), if playing { '\u{E769}' } else { '\u{E768}' }, A::Play, false, ca);
        let label = format!("{} / {}", video::clock(t), video::clock(d));
        let lw = p.fonts.width(&label, 12.0, false) + 8.0;
        p.text(&label, R::new(x0 + 42.0, y, lw, BOTTOM), 12.0, false, TEXT, 0.8 * ca, Align::Left);
        let vol_w = 76.0;
        let mute_x = x1 - vol_w - 8.0 - 36.0;
        let sr = R::new(x0 + 46.0 + lw, y + 6.0, (mute_x - 10.0 - (x0 + 46.0 + lw)).max(20.0), 36.0);
        self.seek_r = R::new(sr.x + 6.0, sr.y, sr.w - 12.0, sr.h);
        let tr = R::new(self.seek_r.x, sr.y + sr.h / 2.0 - 2.0, self.seek_r.w, 4.0);
        let f = if d > 0.0 { (t / d).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let hv = self.seek_drag || p.hover(sr);
        p.round(tr, 2.0, 0xFFFFFF, 0.18 * ca);
        p.round(R::new(tr.x, tr.y, tr.w * f, tr.h), 2.0, p.accent, 0.95 * ca);
        let k = if hv { 6.0 } else { 4.5 };
        p.round(R::new(tr.x + tr.w * f - k, tr.y + 2.0 - k, k * 2.0, k * 2.0), k, p.accent, ca);
        p.hit(sr, A::Seek);
        let silent = self.muted || self.volume <= 0.0;
        Self::gbtn(p, R::new(mute_x, y + 6.0, 36.0, 36.0), if silent { '\u{E74F}' } else { '\u{E767}' }, A::Mute, false, ca);
        let vr = R::new(mute_x + 40.0, y + 6.0, vol_w, 36.0);
        self.vol_r = R::new(vr.x + 4.0, vr.y, vr.w - 8.0, vr.h);
        let tr = R::new(self.vol_r.x, vr.y + vr.h / 2.0 - 2.0, self.vol_r.w, 4.0);
        let f = if silent { 0.0 } else { self.volume as f32 };
        p.round(tr, 2.0, 0xFFFFFF, 0.18 * ca);
        p.round(R::new(tr.x, tr.y, tr.w * f, tr.h), 2.0, p.accent, 0.95 * ca);
        let k = if self.vol_drag || p.hover(vr) { 6.0 } else { 4.5 };
        p.round(R::new(tr.x + tr.w * f - k, tr.y + 2.0 - k, k * 2.0, k * 2.0), k, p.accent, ca);
        p.hit(vr, A::Volume);
    }
}

trait WideZ {
    fn encode_wide_z(&self) -> Vec<u16>;
}

impl WideZ for std::ffi::OsStr {
    /// Çift sıfırla biten UTF-16 (SHFileOperation listesi).
    fn encode_wide_z(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain([0, 0]).collect()
    }
}

impl View for Viewer {
    type A = A;

    fn opened(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        self.loader.hwnd.store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
        self.set_title();
        // Pencere açılmadan önce biten işler haber verememiş olabilir.
        unsafe {
            let _ = PostMessageW(hwnd, carlui_ui::view::WM_APP_TICK, WPARAM(0), LPARAM(0));
        }
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        for d in self.loader.take() {
            match d {
                Done::Full(p, r) if self.items.contains(&p) => {
                    self.full.insert(p, r.map(Slot::Pending).unwrap_or(Slot::Failed));
                }
                Done::Thumb(p, r) if self.items.contains(&p) => {
                    self.thumbs.insert(p, r.map(Slot::Pending).unwrap_or(Slot::Failed));
                }
                _ => {}
            }
        }
    }

    fn animating(&self) -> bool {
        self.cur != self.tgt
            || (self.appear.is_some() && self.fade() < 1.0)
            || self.full.values().chain(self.thumbs.values()).any(|s| matches!(s, Slot::Pending(_)))
            || self.shown_gpu().is_some_and(|g| !g.more.is_empty())
            || self.video.as_ref().is_some_and(|v| v.playing() || self.vgpu.is_none() && !v.failed())
            || self.seek_drag
    }

    fn paint(&mut self, p: &mut Painter<A>, w: f32, h: f32) {
        let mut base = Matrix3x2::default();
        unsafe { p.rt.GetTransform(&mut base) };
        self.s = base.M11.max(0.1);
        self.mouse = p.mouse;
        self.uploads(p.rt);
        self.pump_video(p.rt);
        self.advance();

        let full = self.fullscreen.is_some();
        let many = self.items.len() > 1;
        let strip_h = if self.strip_on && many { STRIP } else { 0.0 };
        // Tam ekranda çubuklar resmin üstünde durur ve fare yaklaşınca belirir.
        let near = p.mouse.1 >= 0.0 && (p.mouse.1 < TOP + 12.0 || p.mouse.1 > h - BOTTOM - strip_h - 12.0);
        let chrome = if full { tween::to(tween::key("chrome-full"), if near && self.drag.is_none() { 1.0 } else { 0.0 }, 10.0) } else { 1.0 };
        let info_w = tween::to(tween::key("info"), if self.info_on { INFO_W } else { 0.0 }, 14.0);
        let (top, bottom) = if full { (0.0, 0.0) } else { (TOP, BOTTOM + strip_h) };
        let vp = R::new(0.0, top, (w - info_w).max(1.0), (h - top - bottom).max(1.0));
        let resized = (w, h) != self.win;
        self.win = (w, h);
        self.vp = vp;

        // Kamera: yeni resim → doğrudan sığdır; sığdır kipinde alan değişince izle.
        if self.dims().is_some() {
            if self.fresh {
                self.fresh = false;
                self.fit_now();
                self.tgt.a = 0.0;
                self.cur = self.tgt;
            } else if self.fit && self.drag.is_none() {
                let fz = self.fit_zoom();
                self.tgt.z = fz;
                self.tgt.ox = 0.0;
                self.tgt.oy = 0.0;
                if resized && (self.cur.a - self.tgt.a).abs() < 0.01 {
                    self.cur = self.tgt;
                }
            } else if self.drag.is_none() {
                let t = self.clamp(self.tgt);
                self.tgt = t;
                if resized {
                    self.cur = self.clamp(self.cur);
                }
            }
        }

        p.fill(R::new(0.0, 0.0, w, h), 0x000000, if full { 0.92 } else { 0.10 });
        p.hit(vp, A::Canvas);
        self.draw_image(p, &base);

        // Durum metinleri.
        if self.items.is_empty() {
            let cy = vp.y + vp.h / 2.0;
            p.glyph('\u{E91B}', R::new(vp.x, cy - 90.0, vp.w, 60.0), 44.0, TEXT, 0.5);
            p.text(t!("Görüntülenecek fotoğraf yok", "No photo to show"), R::new(vp.x, cy - 20.0, vp.w, 28.0), 16.0, true, TEXT, 0.85, Align::Center);
            p.button(R::new(vp.x + vp.w / 2.0 - 80.0, cy + 22.0, 160.0, 34.0), Some('\u{E8E5}'), t!("Dosya aç", "Open file"), A::Open, true, false);
        } else if self.failed() && self.shown_gpu().is_none() {
            let cy = vp.y + vp.h / 2.0;
            p.glyph('\u{E7BA}', R::new(vp.x, cy - 60.0, vp.w, 40.0), 32.0, TEXT, 0.6);
            p.text(t!("Bu dosya açılamadı", "Couldn't open this file"), R::new(vp.x, cy - 10.0, vp.w, 26.0), 15.0, true, TEXT, 0.85, Align::Center);
            p.text(t!("Biçim desteklenmiyor ya da dosya bozuk olabilir.", "The format may be unsupported or the file damaged."), R::new(vp.x, cy + 16.0, vp.w, 22.0), 12.5, false, TEXT, 0.55, Align::Center);
        } else if self.shown_gpu().is_none() && self.leaving.is_none() {
            p.text(t!("Yükleniyor…", "Loading…"), R::new(vp.x, vp.y + vp.h / 2.0 - 12.0, vp.w, 24.0), 13.0, false, TEXT, 0.5, Align::Center);
        }
        if self.is_vid() && self.video_err && self.shown_gpu().is_some() {
            let r = R::new(vp.x + vp.w / 2.0 - 170.0, vp.bottom() - 64.0, 340.0, 40.0);
            p.round(r, 8.0, 0x202024, 0.85);
            p.text(t!("Bu video oynatılamadı (codec eksik olabilir)", "Couldn't play this video (codec may be missing)"), r, 12.5, false, TEXT, 0.9, Align::Center);
        }
        // Duraklatılmış videoda ortada büyük oynat düğmesi.
        if let Some(v) = &self.video {
            let show = !v.playing() && self.vgpu.is_some() && self.drag.is_none();
            let a = tween::to(tween::key("play-overlay"), if show { 1.0 } else { 0.0 }, 12.0);
            if a > 0.01 {
                let d = 64.0 + 8.0 * a;
                let r = R::new(vp.x + vp.w / 2.0 - d / 2.0, vp.y + vp.h / 2.0 - d / 2.0, d, d);
                let hv = p.hover(r);
                p.round(r, d / 2.0, 0x101012, (0.62 + if hv { 0.2 } else { 0.0 }) * a);
                p.outline(r, d / 2.0, 0xFFFFFF, 0.18 * a);
                p.glyph(if v.ended() { '\u{E72C}' } else { '\u{E768}' }, r, 26.0, TEXT, 0.95 * a);
                if a > 0.5 {
                    p.hit(r, A::Play);
                }
            }
        }

        // Yan oklar: fare o kenara yaklaşınca belirir.
        if many {
            for (left, act, g) in [(true, A::Prev, '\u{E76B}'), (false, A::Next, '\u{E76C}')] {
                let zone = if left { R::new(vp.x, vp.y, 140.0, vp.h) } else { R::new(vp.right() - 140.0, vp.y, 140.0, vp.h) };
                let a = tween::to(tween::key(("arrow", left)), if zone.contains(p.mouse) && self.drag.is_none() { 1.0 } else { 0.0 }, 14.0);
                if a > 0.01 {
                    let r = R::new(if left { vp.x + 14.0 } else { vp.right() - 14.0 - 40.0 }, vp.y + vp.h / 2.0 - 30.0, 40.0, 60.0);
                    let hv = p.hover(r);
                    p.round(r, 8.0, 0x202024, (0.72 + if hv { 0.2 } else { 0.0 }) * a);
                    p.outline(r, 8.0, 0xFFFFFF, 0.10 * a);
                    p.glyph(g, r, 16.0, TEXT, 0.95 * a);
                    if a > 0.3 {
                        p.hit(r, act);
                    }
                }
            }
        }

        // Bilgi paneli.
        if info_w > 0.5 {
            let r = R::new(w - info_w, top, INFO_W, (h - top - bottom).max(1.0));
            unsafe { p.rt.PushAxisAlignedClip(&R::new(w - info_w, top, info_w, r.h).d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
            self.paint_info(p, r);
            unsafe { p.rt.PopAxisAlignedClip() };
        }

        if chrome < 0.01 {
            return;
        }
        let ca = chrome;
        // Üst çubuk.
        let tb = R::new(0.0, 0.0, w, TOP);
        if full {
            p.fill(tb, 0x101012, 0.82 * ca);
        }
        if let Some(path) = self.path() {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            let nw = p.fonts.width(&name, 14.0, true).min(w * 0.45);
            p.text(&name, R::new(16.0, 0.0, nw + 4.0, TOP), 14.0, true, TEXT, 0.95 * ca, Align::Left);
            if let Some((dw, dh)) = self.dims() {
                let (dw, dh) = if self.quarter % 2 != 0 { (dh, dw) } else { (dw, dh) };
                p.text(&format!("{} × {}", dw as u32, dh as u32), R::new(28.0 + nw, 0.0, 160.0, TOP), 12.0, false, TEXT, 0.5 * ca, Align::Left);
            }
        }
        let bw = 40.0;
        let mut x = w - 12.0 - bw;
        let by = (TOP - 36.0) / 2.0;
        let fs_glyph = if full { '\u{E73F}' } else { '\u{E740}' };
        for (g, act, on) in [('\u{E712}', A::More, false), (fs_glyph, A::Full, false), ('\u{E946}', A::Info, self.info_on), ('\u{E74D}', A::Delete, false), ('\u{E7AD}', A::Rotate, false)] {
            if self.items.is_empty() && act != A::Full {
                continue;
            }
            Self::gbtn(p, R::new(x, by, bw, 36.0), g, act, on, ca);
            x -= bw + 4.0;
        }
        if self.items.is_empty() {
            return;
        }

        // Alt şerit ve alt çubuk.
        let bar_y = h - BOTTOM;
        if full {
            p.fill(R::new(0.0, h - BOTTOM - strip_h, w, BOTTOM + strip_h), 0x101012, 0.82 * ca);
        }
        if strip_h > 0.0 {
            self.paint_strip(p, R::new(0.0, h - BOTTOM - strip_h, w, strip_h), ca);
        }
        let n = self.items.len();
        p.text(&format!("{} / {}", self.idx + 1, n), R::new(16.0, bar_y, 120.0, BOTTOM), 12.5, false, TEXT, 0.65 * ca, Align::Left);
        if many {
            Self::gbtn(p, R::new(110.0, bar_y + 6.0, 36.0, 36.0), '\u{E8B9}', A::Strip, self.strip_on, ca);
        }

        // Sağ alt: yakınlaştırma denetimi.
        let zr = w - 12.0;
        let fit_r = R::new(zr - 36.0, bar_y + 6.0, 36.0, 36.0);
        Self::gbtn(p, fit_r, '\u{E9A6}', A::Fit, self.fit, ca);
        let pct = format!("{}%", (self.tgt.z * 100.0).round() as i32);
        let pr = R::new(fit_r.x - 62.0, bar_y + 8.0, 58.0, 32.0);
        let hv = p.hover(pr);
        if hv {
            p.round(pr, 6.0, 0xFFFFFF, 0.08 * ca);
        }
        p.text(&pct, pr, 12.5, false, TEXT, 0.9 * ca, Align::Center);
        p.hit(pr, A::Actual);
        if self.video.is_some() {
            // Videoda ortada oynatma denetimi; yakınlaştırma yalnızca sığdır ve yüzde.
            let x0 = if many { 156.0 } else { 110.0 };
            self.paint_video_bar(p, x0, pr.x - 12.0, bar_y, ca);
            return;
        }
        let plus = R::new(pr.x - 38.0, bar_y + 6.0, 36.0, 36.0);
        Self::gbtn(p, plus, '\u{E710}', A::ZoomIn, false, ca);
        let sr = R::new(plus.x - 150.0, bar_y + 6.0, 146.0, 36.0);
        self.slider_r = R::new(sr.x + 8.0, sr.y, sr.w - 16.0, sr.h);
        let track = R::new(self.slider_r.x, sr.y + sr.h / 2.0 - 2.0, self.slider_r.w, 4.0);
        p.round(track, 2.0, 0xFFFFFF, 0.18 * ca);
        let t = self.slider_pos(self.cur.z);
        p.round(R::new(track.x, track.y, track.w * t, track.h), 2.0, p.accent, 0.95 * ca);
        let kx = track.x + track.w * t;
        let kh = self.slider_drag || p.hover(sr);
        p.round(R::new(kx - 8.0, track.y - 6.0, 16.0, 16.0), 8.0, 0x2A2A2E, ca);
        p.round(R::new(kx - (if kh { 5.0 } else { 4.0 }), track.y + 2.0 - (if kh { 5.0 } else { 4.0 }), if kh { 10.0 } else { 8.0 }, if kh { 10.0 } else { 8.0 }), 5.0, p.accent, ca);
        p.hit(sr, A::Slider);
        Self::gbtn(p, R::new(sr.x - 38.0, bar_y + 6.0, 36.0, 36.0), '\u{E738}', A::ZoomOut, false, ca);
    }

    fn click(&mut self, a: A, _ctx: &mut Ctx) {
        match a {
            A::Prev => self.step(-1),
            A::Next => self.step(1),
            A::ZoomIn => self.zoom_by(1.5, None),
            A::ZoomOut => self.zoom_by(1.0 / 1.5, None),
            A::Fit => self.fit_now(),
            A::Actual => self.zoom_to(1.0, None),
            A::Rotate => self.rotate(),
            A::Delete => self.delete(),
            A::Info => self.info_on = !self.info_on,
            A::Full => self.toggle_full(),
            A::More => self.more_menu(),
            A::Strip => self.strip_on = !self.strip_on,
            A::Thumb(i) => self.go(i, true),
            A::Open => self.open_dialog(),
            A::Play => self.play_pause(),
            A::Mute => self.toggle_mute(),
            A::Canvas | A::Slider | A::Seek | A::Volume => {}
        }
    }

    fn press(&mut self, a: &A, at: (f32, f32), _ctx: &mut Ctx) -> bool {
        match a {
            A::Canvas => {
                // Çift tık: sığdır ↔ %100 (küçük resimde 2 kat), imlecin olduğu yere.
                let dbl = self.last_press.is_some_and(|(t, p)| t.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128 && (p.0 - at.0).abs() < 6.0 && (p.1 - at.1).abs() < 6.0);
                if dbl {
                    self.last_press = None;
                    if self.video.is_some() {
                        // Filmler gibi: videoda çift tık tam ekran.
                        self.toggle_full();
                        return false;
                    }
                    if self.fit {
                        let fz = self.fit_zoom();
                        self.zoom_to(if fz >= 0.999 { 2.0 } else { 1.0 }, Some(at));
                    } else {
                        self.fit_now();
                    }
                    return false;
                }
                self.last_press = Some((Instant::now(), at));
                self.drag = Some(Drag { start: at, o: (self.cur.ox, self.cur.oy), samples: vec![(Instant::now(), at.0, at.1)] });
                self.tgt.ox = self.cur.ox;
                self.tgt.oy = self.cur.oy;
                self.tgt.z = self.cur.z.max(self.tgt.z.min(self.cur.z));
                true
            }
            A::Slider => {
                self.slider_drag = true;
                self.slider_set(at.0);
                true
            }
            A::Seek => {
                self.seek_drag = true;
                self.seek_set(at.0);
                true
            }
            A::Volume => {
                self.vol_drag = true;
                self.vol_set(at.0);
                true
            }
            _ => false,
        }
    }

    fn drag(&mut self, at: (f32, f32), _ctx: &mut Ctx) {
        if self.seek_drag {
            self.seek_set(at.0);
            return;
        }
        if self.vol_drag {
            self.vol_set(at.0);
            return;
        }
        if self.slider_drag {
            self.slider_set(at.0);
            return;
        }
        let Some(d) = self.drag.as_mut() else { return };
        d.samples.push((Instant::now(), at.0, at.1));
        if d.samples.len() > 8 {
            d.samples.remove(0);
        }
        let (rx, ry) = (d.o.0 + at.0 - d.start.0, d.o.1 + at.1 - d.start.1);
        let (lx, ly) = self.limits(self.cur.z);
        // Kenardan taşınca lastik gibi direnç.
        let rubber = |v: f32, lim: f32| if v.abs() <= lim { v } else { v.signum() * (lim + (v.abs() - lim) * 0.3) };
        self.cur.ox = rubber(rx, lx);
        self.cur.oy = rubber(ry, ly);
        self.tgt.ox = self.cur.ox;
        self.tgt.oy = self.cur.oy;
        self.tgt.z = self.cur.z;
        self.fit = false;
    }

    fn release(&mut self, at: (f32, f32), _ctx: &mut Ctx) {
        if std::mem::take(&mut self.seek_drag) | std::mem::take(&mut self.vol_drag) {
            return;
        }
        if std::mem::take(&mut self.slider_drag) {
            return;
        }
        let Some(d) = self.drag.take() else { return };
        // Son ~90 ms'deki hız: bırakınca resim süzülsün.
        let now = Instant::now();
        let (mut vx, mut vy) = (0.0, 0.0);
        if let Some(&(t0, x0, y0)) = d.samples.iter().find(|s| now.duration_since(s.0).as_millis() < 90) {
            let dt = now.duration_since(t0).as_secs_f32();
            if dt > 0.008 {
                vx = (at.0 - x0) / dt;
                vy = (at.1 - y0) / dt;
            }
        }
        let c = Cam { ox: self.cur.ox + vx / GLIDE, oy: self.cur.oy + vy / GLIDE, ..self.cur };
        self.tgt = self.clamp(c);
        self.pan_speed = GLIDE;
        let (lx, ly) = self.limits(self.cur.z);
        if self.cur.ox.abs() > lx + 0.5 || self.cur.oy.abs() > ly + 0.5 {
            // Taşmış: hızla geri yaylan.
            self.pan_speed = SPEED;
        }
        // Sığdır boyundaki resim sürüklense de bırakınca yine "sığdır" kipindedir.
        self.fit = self.tgt.z <= self.fit_zoom() * 1.0001;
    }

    fn wheel(&mut self, d: f32, at: (f32, f32), _ctx: &mut Ctx) {
        if self.items.is_empty() {
            return;
        }
        let strip_top = self.win.1 - BOTTOM - if self.strip_on && self.items.len() > 1 { STRIP } else { 0.0 };
        if self.fullscreen.is_none() && at.1 >= strip_top {
            // Şerit üstünde tekerlek: resimler arasında gez.
            self.step(if d > 0.0 { -1 } else { 1 });
            return;
        }
        // Fotoğraflar gibi tekerlek yakınlaştırır (imlecin altındaki nokta sabit).
        self.zoom_by(1.2f32.powf(d), Some(at));
    }

    fn key(&mut self, vk: u16, ctx: &mut Ctx) -> bool {
        let ctrl = carlui_ui::view::ctrl();
        match VIRTUAL_KEY(vk) {
            VK_LEFT | VK_PRIOR => self.step(-1),
            VK_SPACE | VK_K if self.video.is_some() => self.play_pause(),
            VK_M if self.video.is_some() => self.toggle_mute(),
            VK_J if self.video.is_some() => self.skip(-10.0),
            VK_L if self.video.is_some() => self.skip(10.0),
            VK_RIGHT | VK_NEXT | VK_SPACE => self.step(1),
            VK_HOME => self.go(0, true),
            VK_END => self.go(self.items.len().saturating_sub(1), true),
            VK_ADD | VK_OEM_PLUS => self.zoom_by(1.5, None),
            VK_SUBTRACT | VK_OEM_MINUS => self.zoom_by(1.0 / 1.5, None),
            VK_UP if !self.fit => {
                let t = Cam { oy: self.tgt.oy + 120.0, ..self.tgt };
                self.tgt = self.clamp(t);
            }
            VK_DOWN if !self.fit => {
                let t = Cam { oy: self.tgt.oy - 120.0, ..self.tgt };
                self.tgt = self.clamp(t);
            }
            VK_0 | VK_NUMPAD0 if ctrl => self.fit_now(),
            VK_1 | VK_NUMPAD1 if ctrl => self.zoom_to(1.0, None),
            VK_R if ctrl => self.rotate(),
            VK_O if ctrl => self.open_dialog(),
            VK_I => self.info_on = !self.info_on,
            VK_DELETE => self.delete(),
            VK_F11 => self.toggle_full(),
            VK_RETURN if carlui_ui::view::ctrl() || unsafe { GetKeyState(VK_MENU.0 as i32) } < 0 => self.toggle_full(),
            VK_ESCAPE => {
                if self.fullscreen.is_some() {
                    self.toggle_full();
                } else if !self.fit {
                    self.fit_now();
                } else {
                    ctx.close = true;
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert!(is_image(Path::new("C:/a/B.JPG")));
        assert!(is_image(Path::new("x.jxl")));
        assert!(!is_image(Path::new("x.mp4")));
        assert!(is_video(Path::new("x.MKV")));
        assert!(!is_video(Path::new("x")));
    }

    #[test]
    fn folder_sorts_naturally_and_finds_start() {
        let dir = std::env::temp_dir().join(format!("carlui-photos-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["img10.png", "img2.png", "img1.jpg", "notes.txt", "clip.mp4"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let (list, i) = folder(&dir.join("img2.png"));
        let names: Vec<String> = list.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["clip.mp4", "img1.jpg", "img2.png", "img10.png"]);
        assert_eq!(i, 2);
        // Tanınmayan ama elle açılan dosya başa eklenir.
        let (list, i) = folder(&dir.join("notes.txt"));
        assert_eq!((list.len(), i), (5, 0));
        assert!(list[0].ends_with("notes.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matrix_compose() {
        let id = mat(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        let s = mat(2.0, 0.0, 0.0, 3.0, 0.0, 0.0);
        let t = mat(1.0, 0.0, 0.0, 1.0, 10.0, 20.0);
        let m = mul(&s, &t); // önce ölçek, sonra öteleme
        assert_eq!((m.M11, m.M22, m.M31, m.M32), (2.0, 3.0, 10.0, 20.0));
        let m = mul(&t, &s); // önce öteleme, sonra ölçek
        assert_eq!((m.M31, m.M32), (20.0, 60.0));
        let m = mul(&id, &s);
        assert_eq!((m.M11, m.M12, m.M21, m.M22), (2.0, 0.0, 0.0, 3.0));
    }

    #[test]
    fn sizes_and_times() {
        let h = human(1536).replace(',', ".");
        assert_eq!(h, "1.5 KB");
        assert_eq!(human(12), "12 B");
        assert!(human(3_200_000_000).ends_with("GB"));
        assert_eq!(local_time(std::time::UNIX_EPOCH - std::time::Duration::from_secs(1)), "");
        let s = local_time(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000));
        // 14.11.2023 civarı (saat dilimine göre gün değişebilir).
        assert!(s.contains(".11.2023 "), "{s}");
    }
}
