//! Bu modül, CarlUI'ye özel imleç setini (Windows'un 17 imleç rolünün hepsi:
//! ok, metin, meşgul, boyutlandırma, el…) şu yöntemle sağlıyor: seçilen
//! stil/renk/kenar/ışıma ve gereken piksel boyutuna göre .cur (meşgul ve arka
//! plan çalışması için animasyonlu .ani) dosyaları üretilip
//! `%LOCALAPPDATA%\CarlUI\cursors` altında önbelleğe alınır, sonra
//! `SetSystemCursor` ile yalnızca bu oturum için sistem imleçlerinin yerine
//! konur. Kayıt defterine dokunulmaz: `restore` (SPI_SETCURSORS) kullanıcının
//! kendi şemasını geri yükler, CarlUI çökse bile oturum kapanınca her şey
//! eski hâline döner.

mod curfile;
pub mod draw;
pub mod shapes;
pub mod swap;

use crate::config::{CursorConfig, CursorStyle};
use shapes::Role;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Önbellek sürümü: çizim değişirse eski dosyalar yeniden üretilir.
const VERSION: u32 = 4;

pub fn parse_color(s: &str) -> Option<(f32, f32, f32)> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some((((v >> 16) & 0xFF) as f32 / 255.0, ((v >> 8) & 0xFF) as f32 / 255.0, (v & 0xFF) as f32 / 255.0))
}

pub fn look(cfg: &CursorConfig) -> draw::Look {
    let style = cfg.style;
    let fallback = match style {
        CursorStyle::Neon => (1.0, 0.31, 0.85),
        CursorStyle::Ink => (0.11, 0.11, 0.13),
        CursorStyle::Soft => (0.97, 0.97, 0.97),
        CursorStyle::Zen => (0.74, 0.84, 1.0),
    };
    let color = parse_color(cfg.style_color()).unwrap_or(fallback);
    let edge = if cfg.edge == "auto" { None } else { parse_color(&cfg.edge) };
    let glow = cfg.glow && matches!(style, CursorStyle::Neon | CursorStyle::Zen);
    draw::Look { style, color, glow, edge }
}

/// Basma canlandırmasının keskin kareleri: CarlUI imlecinin `id` rolü her
/// `sizes` boyutunda yeniden çizilir (küçültülen görsel bulanık olurdu).
/// Rol CarlUI setinde yoksa ya da animasyonluysa boş döner.
pub fn press_frames(cfg: &CursorConfig, id: u32, sizes: &[u32]) -> Vec<(u32, swap::Pixels)> {
    let Some(role) = Role::ALL.into_iter().find(|r| r.ocr() == id && !r.animated()) else { return Vec::new() };
    let l = look(cfg);
    let (hx, hy) = role.hot();
    sizes
        .iter()
        .filter_map(|&s| {
            let px = draw::Renderer::new(s).ok()?.render(role, 0, &l).ok()?;
            let k = s as f32 / 32.0;
            Some((s, swap::Pixels { w: s as usize, h: s as usize, hot: ((hx * k).round() as u32, (hy * k).round() as u32), px }))
        })
        .collect()
}

fn key(l: &draw::Look, size: u32) -> String {
    let c = |v: f32| (v * 255.0).round() as u8;
    format!(
        "{}-{:02x}{:02x}{:02x}{}{}-{size}px-v{VERSION}",
        format!("{:?}", l.style).to_lowercase(),
        c(l.color.0),
        c(l.color.1),
        c(l.color.2),
        if l.glow { "-glow" } else { "" },
        l.edge.map(|e| format!("-e{:02x}{:02x}{:02x}", c(e.0), c(e.1), c(e.2))).unwrap_or_default()
    )
}

/// Tek bir rolün dosya içeriği (.cur ya da .ani).
pub fn encode(r: &draw::Renderer, role: Role, look: &draw::Look, size: u32) -> Option<Vec<u8>> {
    let k = size as f32 / 32.0;
    let (hx, hy) = role.hot();
    let hot = ((hx * k).round() as u16, (hy * k).round() as u16);
    let frames = if role.animated() { shapes::FRAMES } else { 1 };
    let mut images = Vec::new();
    for f in 0..frames {
        images.push(curfile::Image { size, px: r.render(role, f, look).ok()?, hot });
    }
    Some(if role.animated() { curfile::encode_ani(&images, shapes::JIFFIES) } else { curfile::encode(&images) })
}

/// Bu ayarın `size` piksellik imleç klasörü; eksik dosyaları üretir. Eski
/// ayarların klasörleri silinir (önbellek büyümesin).
pub fn files(cfg: &CursorConfig, size: u32) -> Option<PathBuf> {
    let l = look(cfg);
    let root = crate::paths::data_dir().join("cursors");
    let name = key(&l, size);
    let dir = root.join(&name);
    if Role::ALL.iter().all(|r| dir.join(r.file()).exists()) {
        return Some(dir);
    }
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            if e.file_name() != name.as_str() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    std::fs::create_dir_all(&dir).ok()?;
    let r = draw::Renderer::new(size).ok()?;
    for role in Role::ALL {
        let data = encode(&r, role, &l, size)?;
        std::fs::write(dir.join(role.file()), data).ok()?;
    }
    Some(dir)
}

fn reg_dword(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    let mut len = 4u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len)) };
    r.is_ok().then_some(v)
}

/// Windows'un imleç için kullandığı piksel boyutu (erişilebilirlik boyutu × ölçek).
pub fn system_size() -> i32 {
    let base = reg_dword(w!("Control Panel\\Cursors"), w!("CursorBaseSize")).unwrap_or(32).clamp(32, 256);
    let dpi = reg_dword(w!("Control Panel\\Desktop\\WindowMetrics"), w!("AppliedDPI")).unwrap_or(96).clamp(96, 480);
    (base * dpi / 96) as i32
}

/// Bu ayarla kullanılacak piksel boyutu.
pub fn size(cfg: &CursorConfig) -> u32 {
    ((system_size() as f32 * cfg.scale.clamp(0.5, 2.0)).round() as u32).max(16)
}

fn set(file: &std::path::Path, id: u32, size: i32) -> bool {
    unsafe {
        let name = HSTRING::from(file.as_os_str());
        let Ok(h) = LoadImageW(None, &name, IMAGE_CURSOR, size, size, LR_LOADFROMFILE) else { return false };
        SetSystemCursor(HCURSOR(h.0), SYSTEM_CURSOR_ID(id)).is_ok()
    }
}

/// CarlUI imleç setini uygular; uygulanan rol sayısını döner.
pub fn apply(cfg: &CursorConfig) -> usize {
    let size = size(cfg);
    let Some(dir) = files(cfg, size) else { return 0 };
    Role::ALL.iter().filter(|r| set(&dir.join(r.file()), r.ocr(), size as i32)).count()
}

/// Kullanıcının kendi imleç şemasını geri yükler.
pub fn restore() {
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
}

/// Sallayınca büyümenin kademeleri: imleç boyutunun katları. Büyüme
/// canlandırması her an bunların en yakınını gösterir. 1-3 arası 1/16 adımla
/// sık (32 piksellik imleçte 2 piksel): canlandırma ekranın yenileme hızında
/// akarken her karede yeni bir boyut olsun, küçülme kademe kademe atlamasın.
/// 3'ün üstü yalnızca sallama sürdükçe kat kat büyürken gerekir, o yüzden
/// seyrek. Bu kareler `FINE_MAX_PX`'e kadar önceden üretilir; daha büyüğü
/// `Grower` o an, `BIG_STEP` adımlarla hazırlar.
pub const GROW: [f32; 44] = [
    1.0625, 1.125, 1.1875, 1.25, 1.3125, 1.375, 1.4375, 1.5, 1.5625, 1.625, 1.6875, 1.75, 1.8125, 1.875, 1.9375, 2.0, //
    2.0625, 2.125, 2.1875, 2.25, 2.3125, 2.375, 2.4375, 2.5, 2.5625, 2.625, 2.6875, 2.75, 2.8125, 2.875, 2.9375, 3.0, //
    3.5, 4.0, 4.5, 5.0, 5.5, 6.0, 7.0, 8.0, 9.0, 10.0, 12.0, 16.0,
];

/// Önceden üretilen en büyük kare (.cur dosyasındaki görüntünün üst sınırı).
const FINE_MAX_PX: u32 = 256;

/// Büyümenin tek sınırı: ok bu boyutta ekranı kaplar. Windows 256 pikselden
/// büyük imleci de gösterir (donanım yerine DWM çizer; 2160 piksele kadar
/// ölçüldü). Daha büyüğü yalnızca bellek ve takılma demek.
const BIG_MAX_PX: u32 = 2048;

/// Önceden üretilenlerin üstündeki kademelerin aralığı (kat).
const BIG_STEP: f32 = 0.25;

/// Büyük karelerin ölçeklendiği keskin çizimin boyutu.
const SHARP_PX: u32 = 768;

/// `base` boyutlu imleçte önceden üretilen kademeler (256 pikseli aşmayanlar).
fn grow_levels(base: u32) -> usize {
    GROW.iter().take_while(|&&k| grow_size(base, k) <= FINE_MAX_PX).count()
}

fn grow_size(base: u32, k: f32) -> u32 {
    (base as f32 * k).round() as u32
}

/// `n` ince kademenin sonuncusunun katı; ince kademe yoksa asıl boyut.
fn fine_top(n: usize) -> f32 {
    n.checked_sub(1).map_or(1.0, |i| GROW[i])
}

/// `base` boyutlu imlecin ulaşabildiği en büyük kat.
fn grow_max(base: u32) -> f32 {
    (BIG_MAX_PX as f32 / base as f32).max(2.0)
}

/// Kademenin katı: ilk `n` tanesi `GROW`'dan, sonrası `BIG_STEP` aralıkla.
fn level_scale(n: usize, i: usize) -> f32 {
    if i < n { GROW[i] } else { fine_top(n) + (i - n + 1) as f32 * BIG_STEP }
}

/// `k` katına en yakın kademe.
fn level_at(n: usize, k: f32) -> usize {
    let up = ((k - fine_top(n)) / BIG_STEP).round().max(0.0) as usize;
    if up > 0 || n == 0 {
        return n + up.max(1) - 1;
    }
    (0..n).min_by(|&a, &b| (GROW[a] - k).abs().total_cmp(&(GROW[b] - k).abs())).unwrap_or(0)
}

fn grow_sizes(base: u32) -> Vec<u32> {
    let mut v: Vec<u32> = GROW[..grow_levels(base)].iter().map(|&k| grow_size(base, k)).collect();
    v.dedup();
    v
}

/// CarlUI imlecinin büyüme kareleri, önceden üretilip önbellekte: her rol
/// için tek .cur, içinde her karenin boyutu ayrı görüntü. Eski ayarların
/// klasörleri silinir.
pub fn prepare_grow(cfg: &CursorConfig) -> Option<PathBuf> {
    let l = look(cfg);
    let base = size(cfg);
    if grow_levels(base) == 0 {
        return None;
    }
    let root = crate::paths::data_dir().join("cursors-grow");
    // Kademeler değişince eski önbellek kullanılmasın.
    let name = format!("{}-g4", key(&l, base));
    let dir = root.join(&name);
    let roles: Vec<Role> = Role::ALL.into_iter().filter(|r| !r.animated()).collect();
    if roles.iter().all(|r| dir.join(r.file()).exists()) {
        return Some(dir);
    }
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            if e.file_name() != name.as_str() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    std::fs::create_dir_all(&dir).ok()?;
    let renderers = grow_sizes(base).into_iter().map(|s| draw::Renderer::new(s).ok().map(|r| (s, r))).collect::<Option<Vec<_>>>()?;
    // Rol rol yazılır: bütün rollerin kareleri birden ~20 MB tutar.
    for role in &roles {
        let (hx, hy) = role.hot();
        let mut imgs = Vec::with_capacity(renderers.len());
        for (s, r) in &renderers {
            let k = *s as f32 / 32.0;
            imgs.push(curfile::Image { size: *s, px: r.render(*role, 0, &l).ok()?, hot: ((hx * k).round() as u16, (hy * k).round() as u16) });
        }
        std::fs::write(dir.join(role.file()), curfile::encode(&imgs)).ok()?;
    }
    Some(dir)
}

/// Windows şemasındaki rol dosyası (kayıt defterindeki ad).
fn scheme_file(id: u32) -> Option<PathBuf> {
    let name = match id {
        32512 => w!("Arrow"),
        32513 => w!("IBeam"),
        32515 => w!("Crosshair"),
        32516 => w!("UpArrow"),
        32631 => w!("NWPen"),
        32642 => w!("SizeNWSE"),
        32643 => w!("SizeNESW"),
        32644 => w!("SizeWE"),
        32645 => w!("SizeNS"),
        32646 => w!("SizeAll"),
        32648 => w!("No"),
        32649 => w!("Hand"),
        32651 => w!("Help"),
        32671 => w!("Pin"),
        32672 => w!("Person"),
        _ => return None,
    };
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    // RRF_RT_REG_SZ ortam değişkenlerini (%SystemRoot%) de açar.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Control Panel\\Cursors"), name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)).ok().ok()? };
    let s = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
    (!s.trim().is_empty()).then(|| PathBuf::from(s.trim()))
}

/// .cur dosyasındaki en büyük görüntü (piksel); .ani ya da bozuksa `None`.
fn largest_frame(file: &PathBuf) -> Option<u32> {
    let b = std::fs::read(file).ok()?;
    if b.len() < 6 || b[0..4] != [0, 0, 2, 0] {
        return None;
    }
    let n = u16::from_le_bytes([b[4], b[5]]) as usize;
    (0..n).filter_map(|i| b.get(6 + 16 * i).map(|&d| if d == 0 { 256 } else { d as u32 })).max()
}

fn load(file: &std::path::Path, s: u32) -> Option<HCURSOR> {
    let name = HSTRING::from(file.as_os_str());
    unsafe { LoadImageW(None, &name, IMAGE_CURSOR, s as i32, s as i32, LR_LOADFROMFILE).ok().map(|h| HCURSOR(h.0)) }
}

/// Görünen bir imlecin (`id` rolü) büyümüş kareleri. Her kademe ilk
/// istendiğinde hazırlanır ve saklanır. Kaynak: CarlUI imleci için önceden
/// üretilmiş kareler; Windows şemasında şema dosyasının en büyük görüntüsü
/// (yoksa görünen imleç) yumuşak ölçeklenerek.
///
/// 256 pikselin üstündeki kareler saklanmaz (her biri megabaytlarca), yalnızca
/// gösterileni tutulur. CarlUI imlecinde bunlar `SHARP_PX` boyutlu bir çizimden
/// ölçeklenir; çizim ayrı iş parçacığında yapılır, gelene kadar en büyük hazır
/// kare kullanılır.
pub struct Grower {
    base: u32,
    file: Option<PathBuf>,
    /// Ölçeklenecek görsel ve hangi imleç boyutuna karşılık geldiği.
    src: Option<(swap::Pixels, u32)>,
    frames: Vec<Option<HCURSOR>>,
    /// Son büyük kare: kademesi, keskin çizimden mi geldiği, imleci.
    big: Option<(usize, bool, HCURSOR)>,
    big_src: Option<(swap::Pixels, u32)>,
    /// Keskin çizilecek rol; çizim başlayınca alınır.
    sharp: Option<(Role, draw::Look)>,
    coming: Option<Receiver<swap::Pixels>>,
    is_sharp: bool,
}

impl Grower {
    pub fn new(cfg: &CursorConfig, id: u32, cur: HCURSOR) -> Option<Grower> {
        let base = if cfg.enabled { size(cfg) } else { system_size() as u32 };
        let n = grow_levels(base);
        let role = Role::ALL.into_iter().find(|r| cfg.enabled && r.ocr() == id && !r.animated());
        let (file, src) = if cfg.enabled {
            let f = role.and_then(|r| prepare_grow(cfg).map(|d| d.join(r.file())));
            let src = if f.is_none() { swap::pixels(cur).map(|p| (p, base)) } else { None };
            (f, src)
        } else {
            // Şemanın en büyük görüntüsü imleçten büyükse onu kaynak al: büyütme daha keskin olur.
            let big = scheme_file(id).and_then(|f| {
                let m = largest_frame(&f).filter(|&m| m > base)?;
                let h = load(&f, m)?;
                let p = swap::pixels(h);
                unsafe {
                    let _ = DestroyCursor(h);
                }
                Some((p?, m))
            });
            (None, big.or_else(|| swap::pixels(cur).map(|p| (p, base))))
        };
        if file.is_none() && src.is_none() {
            return None;
        }
        let sharp = role.map(|r| (r, look(cfg)));
        Some(Grower { base, file, src, frames: vec![None; n], big: None, big_src: None, sharp, coming: None, is_sharp: false })
    }

    /// Ulaşılabilen en büyük kat (ok ekranı kapladığında).
    pub fn max(&self) -> f32 {
        grow_max(self.base)
    }

    /// `k` katına en yakın kademe (0'dan başlar).
    pub fn level(&self, k: f32) -> usize {
        level_at(self.frames.len(), k)
    }

    /// Bu kademe bulanık kaynaktan gösterildi ve keskin çizim artık hazır mı?
    pub fn sharper(&mut self, i: usize) -> bool {
        self.receive();
        self.is_sharp && self.big.is_some_and(|(j, sharp, _)| j == i && !sharp)
    }

    fn receive(&mut self) {
        if let Some(p) = self.coming.as_ref().and_then(|r| r.try_recv().ok()) {
            self.big_src = Some((p, SHARP_PX));
            self.is_sharp = true;
            self.coming = None;
        }
    }

    /// Büyük karelerin keskin kaynağını arka planda çizdirir (bir kez).
    fn sharpen(&mut self) {
        let Some((role, l)) = self.sharp.take() else { return };
        let (tx, rx) = channel();
        self.coming = Some(rx);
        let draw = move || {
            let Some(px) = draw::Renderer::new(SHARP_PX).ok().and_then(|r| r.render(role, 0, &l).ok()) else { return };
            let k = SHARP_PX as f32 / 32.0;
            let n = SHARP_PX as usize;
            let hot = ((role.hot().0 * k).round() as u32, (role.hot().1 * k).round() as u32);
            let _ = tx.send(swap::crop(&swap::Pixels { w: n, h: n, hot, px }));
        };
        let _ = std::thread::Builder::new().name("cursor-sharp".into()).spawn(draw);
    }

    /// 256 pikselin üstündeki kare; öncekinin yerini alır.
    fn big_frame(&mut self, i: usize) -> Option<HCURSOR> {
        self.sharpen();
        self.receive();
        if let Some((_, _, h)) = self.big.filter(|&(j, sharp, _)| j == i && sharp == self.is_sharp) {
            return Some(h);
        }
        if self.big_src.is_none() {
            let n = self.frames.len();
            self.big_src = match &self.src {
                Some((p, nominal)) => Some((swap::crop(p), *nominal)),
                None => {
                    let top = grow_size(self.base, fine_top(n));
                    let h = n.checked_sub(1).and_then(|t| self.frame(t))?;
                    swap::pixels(h).map(|p| (swap::crop(&p), top))
                }
            };
        }
        let (p, nominal) = self.big_src.as_ref()?;
        let s = grow_size(self.base, level_scale(self.frames.len(), i).min(self.max()));
        let k = s as f32 / *nominal as f32;
        let h = swap::make(&swap::scale(p, ((p.w as f32 * k).round() as usize).max(1), ((p.h as f32 * k).round() as usize).max(1)))?;
        if let Some((_, _, old)) = self.big.replace((i, self.is_sharp, h)) {
            unsafe {
                let _ = DestroyCursor(old);
            }
        }
        Some(h)
    }

    /// `upto` kademesine kadar henüz hazırlanmamış en büyük kareyi hazırlar.
    /// İmleç büyük beklerken çağrılır: küçülme sırasında dosya okunmasın.
    /// `false`: hepsi hazır.
    pub fn warm(&mut self, upto: usize) -> bool {
        let end = (upto + 1).min(self.frames.len());
        match (0..end).rev().find(|&i| self.frames[i].is_none()) {
            Some(i) => {
                self.frame(i);
                true
            }
            None => false,
        }
    }

    /// Kademenin imleci; sahibi `Grower` kalır.
    pub fn frame(&mut self, i: usize) -> Option<HCURSOR> {
        if i >= self.frames.len() {
            return self.big_frame(i);
        }
        if self.frames[i].is_none() {
            let s = grow_size(self.base, GROW[i]);
            // Büyük kareler yaklaşıyor: keskin kaynakları şimdiden çizilsin.
            if s > FINE_MAX_PX / 2 {
                self.sharpen();
            }
            let from_file = self.file.as_ref().and_then(|f| load(f, s));
            self.frames[i] = from_file.or_else(|| {
                let (p, nominal) = self.src.as_ref()?;
                let k = s as f32 / *nominal as f32;
                swap::make(&swap::scale(p, ((p.w as f32 * k).round() as usize).max(1), ((p.h as f32 * k).round() as usize).max(1)))
            });
        }
        self.frames[i]
    }
}

impl Drop for Grower {
    fn drop(&mut self) {
        for f in self.frames.iter().flatten().chain(self.big.iter().map(|(_, _, h)| h)) {
            unsafe {
                let _ = DestroyCursor(*f);
            }
        }
    }
}

#[cfg(test)]
mod grow_tests {
    use super::*;

    #[test]
    fn buyuk_kademeler_ince_kademelerin_ustune_eklenir() {
        for base in [16, 24, 32, 48, 128, 256, 300] {
            let n = grow_levels(base);
            let max = grow_max(base);
            let scales: Vec<f32> = (0..=level_at(n, max)).map(|i| level_scale(n, i)).collect();
            assert!(scales.windows(2).all(|w| w[0] < w[1]), "{base}");
            assert!((scales[scales.len() - 1] - max).abs() <= BIG_STEP, "{base}");
            // Her kademe kendi katının en yakınıdır.
            for (i, &k) in scales.iter().enumerate() {
                assert_eq!(level_at(n, k), i, "{base} {k}");
            }
        }
        assert_eq!(grow_max(32), 64.0);
    }

    #[test]
    fn keskin_kare_gelince_buyuk_imlec_yenilenir() {
        let cfg = CursorConfig { enabled: true, ..Default::default() };
        let px = [40u8, 80, 120, 255].repeat(32 * 32);
        let src = (swap::Pixels { w: 32, h: 32, hot: (0, 0), px }, 32);
        let role = Role::ALL.into_iter().find(|r| r.ocr() == 32512).unwrap();
        let mut g = Grower {
            base: 32,
            file: None,
            src: Some(src),
            frames: vec![None; grow_levels(32)],
            big: None,
            big_src: None,
            sharp: Some((role, look(&cfg))),
            coming: None,
            is_sharp: false,
        };
        let i = g.level(20.0);
        let first = g.frame(i).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !g.sharper(i) {
            assert!(std::time::Instant::now() < end, "keskin çizim gelmedi");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(g.frame(i).is_some_and(|h| h != first));
        assert!(!g.sharper(i));
        // Saklanan ince kareler büyüklerden etkilenmez.
        assert!(g.frames.iter().all(Option::is_none));
    }

    #[test]
    fn onceden_uretilenler_256_piksele_kadar() {
        assert_eq!(grow_sizes(32).last(), Some(&256));
        assert_eq!(grow_sizes(24).last(), Some(&240));
        assert_eq!(grow_sizes(16).last(), Some(&256));
        assert!(grow_sizes(48).iter().all(|&s| s <= 256));
    }

    #[test]
    fn kademeler_sirali_ve_bir_ile_uc_arasi_sik() {
        assert!(GROW.windows(2).all(|w| w[0] < w[1]));
        let low: Vec<u32> = grow_sizes(32).into_iter().filter(|&p| p <= 96).collect();
        assert!(low.len() >= 32);
        assert!(low.windows(2).all(|w| w[1] - w[0] <= 2));
    }
}
