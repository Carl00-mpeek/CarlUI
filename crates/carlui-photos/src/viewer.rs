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

mod actions;
mod draw;
mod edit;
mod playback;
mod view_impl;

pub const EXTS: [&str; 20] = ["jpg", "jpeg", "jpe", "jfif", "png", "bmp", "dib", "gif", "tif", "tiff", "ico", "webp", "heic", "heif", "avif", "jxr", "wdp", "hdp", "dds", "jxl"];
pub const VIDEO_EXTS: [&str; 13] = ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp"];
/// Windows 10 ve 11'in kendi codec'leriyle çalınan ses türleri.
pub const AUDIO_EXTS: [&str; 6] = ["mp3", "wav", "flac", "m4a", "aac", "wma"];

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
    Edit,
    Ed(edit::EdA),
}

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn is_video(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Şarkı: video oynatıcısıyla çalar, görüntü yerine albüm kapağı gösterilir.
pub fn is_audio(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Oynatıcıyla açılan öğe (video ya da ses).
pub fn is_media(p: &Path) -> bool {
    is_video(p) || is_audio(p)
}

/// Gezgin'deki gibi doğal sıralı klasör listesi ve açılan dosyanın sırası.
pub fn folder(start: &Path) -> (Vec<PathBuf>, usize) {
    let (dir, want) = if start.is_dir() { (start.to_path_buf(), None) } else { (start.parent().map(Path::to_path_buf).unwrap_or_default(), Some(start.to_path_buf())) };
    let mut v: Vec<(HSTRING, PathBuf)> = std::fs::read_dir(&dir)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_file() && (is_image(p) || is_media(p))).map(|p| (HSTRING::from(p.file_name().unwrap_or_default()), p)).collect())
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
    /// Düzenleme kipi açıksa düzenleyici.
    ed: Option<Box<edit::Ed>>,
    /// Resim yüklenir yüklenmez düzenleyiciye geç (`--edit`).
    pub want_edit: bool,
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
            ed: None,
            want_edit: false,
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

    /// Oynatıcıyla açılan öğe (video ya da şarkı).
    fn is_vid(&self) -> bool {
        self.path().is_some_and(|p| is_media(p))
    }

    fn is_song(&self) -> bool {
        self.path().is_some_and(|p| is_audio(p))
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
        if let Some(ed) = &self.ed {
            return Some(ed.canvas());
        }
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
        // Resimler ve albüm kapakları büyütülmez; videolar (Filmler ve TV gibi) alanı doldurur.
        let cap = if self.is_vid() && !self.is_song() { f32::MAX } else { 1.0 };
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
}

#[cfg(test)]
mod tests;
