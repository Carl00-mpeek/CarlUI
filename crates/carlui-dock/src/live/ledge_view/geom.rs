//! Kenar ölçüleri: pencere çerçevesi, yuvarlak köşe ve karın düştüğü yer.

use super::*;

/// Kenarın kendisinin örtülü sayıldığı ince şerit (kenarın hemen altı).
pub(super) fn edge_band(s: f32) -> i32 {
    (2.0 * s).ceil() as i32
}

/// Windows 11 mi (bir kez okunur).
pub(super) fn win11() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(carlui_core::os::is_win11)
}

/// `(x, y)` noktasından düşen kar nereye iner: altındaki, o x'te görünen en
/// yakın yüzey ve karının üstünün ekran y'si.
pub(super) fn landing(list: &[Ledge], x: f32, y: f32) -> Option<(isize, f32)> {
    list.iter()
        .filter(|l| l.edge.y as f32 > y + 1.0 && l.edge.spans.iter().any(|&(a, b)| x >= a as f32 && x <= b as f32))
        .min_by_key(|l| l.edge.y)
        .map(|l| (l.edge.key, l.edge.y as f32 - l.height_at(x)))
}

/// Gölgesiz görünen pencere çerçevesi (DWM), yoksa pencere dikdörtgeni.
pub(super) unsafe fn frame_rect(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_ok() && r.right > r.left {
        return Some(r);
    }
    GetWindowRect(h, &mut r).ok().map(|_| r)
}

/// Adanın görünen kısmı: pencere bölgesinin kutusu (bölge yoksa pencerenin tamamı).
pub(super) unsafe fn island_rect(h: HWND) -> Option<RECT> {
    let mut w = RECT::default();
    GetWindowRect(h, &mut w).ok()?;
    let mut b = RECT::default();
    let kind: GDI_REGION_TYPE = GetWindowRgnBox(h, &mut b);
    // 1 = NULLREGION: ada gizli (bölgesi boş), hiçbir şeyi örtmez; altındaki
    // pencerenin karı silinmesin. 2 = SIMPLEREGION, 3 = COMPLEXREGION.
    // 0 (bölge yok) ise pencerenin tamamı görünür sayılır.
    match kind.0 {
        1 => None,
        2 | 3 if b.right > b.left && b.bottom > b.top => {
            Some(RECT { left: w.left + b.left, top: w.top + b.top, right: w.left + b.right, bottom: w.top + b.bottom })
        }
        2 | 3 => None,
        _ => Some(w),
    }
}

/// Yüzeyin yuvarlak köşeleri: üst kenarın uçlarında yayın ne kadar aşağı indiği.
#[derive(Clone, Copy)]
pub(super) struct Corner {
    pub(super) x0: f32,
    pub(super) x1: f32,
    pub(super) r: f32,
}

impl Corner {
    pub(super) fn new(x0: f32, x1: f32, r: f32) -> Self {
        Self { x0, x1, r: r.clamp(0.0, (x1 - x0).max(0.0) * 0.5) }
    }

    /// `x`'te yayın üst kenardan aşağı inişi (düz kısımda 0).
    pub(super) fn drop(&self, x: f32) -> f32 {
        let d = (x - self.x0).min(self.x1 - x).max(0.0);
        if d >= self.r {
            return 0.0;
        }
        let u = self.r - d;
        self.r - (self.r * self.r - u * u).max(0.0).sqrt()
    }

    /// Yayın `depth` kadar indiği noktanın uca uzaklığı.
    pub(super) fn inset(&self, depth: f32) -> f32 {
        if depth >= self.r {
            return 0.0;
        }
        let v = self.r - depth;
        self.r - (self.r * self.r - v * v).max(0.0).sqrt()
    }

    /// Aralığı uçlardan `inset` kadar kırpar; boş kalırsa `None`.
    pub(super) fn clip(&self, a: f32, b: f32, inset: f32) -> Option<(f32, f32)> {
        let (a, b) = (a.max(self.x0 + inset), b.min(self.x1 - inset));
        (b - a > 0.5).then_some((a, b))
    }
}
