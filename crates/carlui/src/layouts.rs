//! Bu modül pencere yerlerini kendiliğinden hatırlar. Beş saniyede bir açık
//! pencerelerin yeri, o anki ekran dizilimi için bellekte tutulur. Ekran
//! çıkınca dizilim değişir; o andan sonra görülen yığılma mevcut dizilimin
//! kaydına yazılır, eski dizilimin kaydı bozulmaz. Ekran geri gelince ya da
//! uykudan uyanınca o dizilimin kaydı geri konur. Tam ekran oyun varken pencere
//! oynatılmaz. Ayar: `tools.window_memory`.
//!
//! Ekrana çapa: Tam ekran oyun ana ekranın çözünürlüğünü değiştirince (ör. CS2
//! 1568x1080) Windows sağdaki ekranı yeni genişliğe göre kaydırır (X 1920 → 1568).
//! Kenarlıksız tam ekran ya da büyütülmüş pencereler bu kaydırmayı her zaman
//! izlemez ve ikinci ekranda yana kaymış kalır. Dizilim değişince, boyutu aynı
//! kalıp yalnızca yeri değişen ekrandaki pencereler ekranla birlikte taşınır.
//! Z sırası ve odak değişmez; bu yüzden oyun tam ekrandayken de güvenlidir.
//!
//! Daralan ekran: Oyun ana ekranı 4:3 yapınca (ör. 1920 → 1440) o ekrandaki
//! pencereler eski genişliklerinde kalıp sağdaki ekrana taşar. Taşanlar dar
//! ekrana sığdırılır, ekran eski boyutuna dönünce eski yerlerine konur. Öndeki
//! uygulamanın (oyunun) kendi pencerelerine dokunulmaz.

use carlui_core::{info, layouts, win};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

/// Bir pencerenin son kayıtta bulunduğu ekran ve ekran içindeki yeri.
#[derive(Clone, Debug)]
struct Anchor {
    hwnd: isize,
    device: String,
    /// Kayıt anındaki ekran dikdörtgeni (sol, üst, sağ, alt).
    monitor: [i32; 4],
    /// Kayıt anındaki pencere dikdörtgeni (ekran koordinatı).
    rect: [i32; 4],
}

/// Daralan ekrana sığdırılan pencerenin asıl yeri.
#[derive(Clone, Copy, Debug)]
struct Home {
    /// Sığdırmadan önceki ekran ve pencere dikdörtgeni.
    monitor: [i32; 4],
    rect: [i32; 4],
    /// Sığdırınca konduğu yer; pencere buradan kıpırdadıysa kullanıcı taşımıştır.
    fitted: [i32; 4],
}

type Homes = Arc<Mutex<HashMap<isize, Home>>>;

#[derive(Default)]
pub struct Memory {
    /// Dizilim imzası → pencere (hwnd) → son yer.
    seen: HashMap<String, HashMap<isize, layouts::Spot>>,
    /// Son kayıttaki pencerelerin ekranları; dizilim değişince ekranla taşımak için.
    anchors: Vec<Anchor>,
    /// Dar ekrana sığdırılmış pencereler. Dar ekrandayken alınan kayıt çapaları
    /// ezdiği için asıl yerler ayrı tutulur.
    homes: Homes,
    /// Son bilinen dizilim. Değişiklik sonrası geri koyma bitene dek kayıt alınmaz.
    current: String,
    settling: bool,
}

fn rect4(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

/// Ekran aygıt adı → ekran dikdörtgeni.
fn monitor_rects() -> HashMap<String, [i32; 4]> {
    win::monitors().into_iter().map(|m| (win::device_name(m.handle), rect4(m.rect))).collect()
}

fn anchors_now() -> Vec<Anchor> {
    let mons = monitor_rects();
    layouts::capture()
        .into_iter()
        .filter_map(|e| unsafe {
            let h = HWND(e.hwnd as _);
            if IsIconic(h).as_bool() {
                return None;
            }
            let mut r = RECT::default();
            GetWindowRect(h, &mut r).ok()?;
            let device = win::device_name(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST));
            let monitor = *mons.get(&device)?;
            Some(Anchor { hwnd: e.hwnd, device, monitor, rect: rect4(r) })
        })
        .collect()
}

fn size(m: [i32; 4]) -> (i32, i32) {
    (m[2] - m[0], m[3] - m[1])
}

/// Büyütülmüş pencerenin ekrandan taşan görünmez kenarı için pay.
const EDGE: i32 = 16;

/// Ekran daraldıysa ve pencere yeni sınırdan taşıyorsa sığacağı yer. Boyut
/// mümkünse korunur, sığmıyorsa küçülür; pencerenin eski ekranın kenarından
/// taşan payı aynı kalır. Taşmıyorsa ya da ekran daralmadıysa `None`.
fn fit_monitor(rect: [i32; 4], was: [i32; 4], now: [i32; 4]) -> Option<[i32; 4]> {
    let mut out = rect;
    for (lo, hi) in [(0, 2), (1, 3)] {
        let shift = now[lo] - was[lo];
        let shrunk = now[hi] - now[lo] < was[hi] - was[lo];
        // Uygulama yeni ekrana kendi uymuşsa yerinde kalır.
        if !shrunk || (rect[lo] >= now[lo] - EDGE && rect[hi] <= now[hi] + EDGE) {
            continue;
        }
        let min = now[lo] - (was[lo] - rect[lo]).max(0);
        let max = now[hi] + (rect[hi] - was[hi]).max(0);
        let len = (rect[hi] - rect[lo]).min(max - min);
        out[lo] = (rect[lo] + shift).clamp(min, max - len);
        out[hi] = out[lo] + len;
    }
    (out != rect).then_some(out)
}

/// Sığdırılan pencerenin döneceği yer: ekran asıl boyutuna dönmüş ve pencere
/// sığdırıldığı yerde duruyorsa. Boyuta bakılmaz: uygulama en küçük boyutunu dayatabilir.
fn back_home(home: &Home, rect: [i32; 4], now: [i32; 4]) -> Option<[i32; 4]> {
    if rect[..2] != home.fitted[..2] {
        return None;
    }
    follow_monitor(home.rect, home.monitor, now)
}

/// Ekranı yalnızca yer değiştirdiyse (boyutu aynı) pencerenin ekranla birlikte
/// gideceği yer. Ekran boyutu değiştiyse `None`: onu `fit_monitor` ele alır.
fn follow_monitor(rect: [i32; 4], was: [i32; 4], now: [i32; 4]) -> Option<[i32; 4]> {
    if size(was) != size(now) {
        return None;
    }
    let (dx, dy) = (now[0] - was[0], now[1] - was[1]);
    Some([rect[0] + dx, rect[1] + dy, rect[2] + dx, rect[3] + dy])
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

/// Kenarlıksız ve ekranı tam kaplayan pencere (oyun): kendi boyutunu kendi belirler.
fn covers_bare(h: HWND, rect: [i32; 4], monitor: [i32; 4]) -> bool {
    rect == monitor && unsafe { GetWindowLongW(h, GWL_STYLE) } as u32 & WS_CAPTION.0 != WS_CAPTION.0
}

/// Kayıttaki pencereleri yeri değişmiş ekranlarıyla birlikte taşır, daralan
/// ekrandan taşanları sığdırır, eski boyutuna dönen ekrandakileri yerine koyar.
fn reanchor(anchors: Vec<Anchor>, homes: &Homes) {
    let mons = monitor_rects();
    // Ekran takılıp çıkarıldıysa çapa değil, kayıtlı dizilim geri koyması geçerli.
    if anchors.iter().any(|a| !mons.contains_key(&a.device)) {
        return;
    }
    let mut homes = homes.lock().unwrap_or_else(|e| e.into_inner());
    homes.retain(|h, _| unsafe { IsWindow(HWND(*h as _)) }.as_bool());
    let front = pid_of(unsafe { GetForegroundWindow() });
    let (mut moved, mut fitted) = (0, 0);
    for a in &anchors {
        let now = mons[&a.device];
        unsafe {
            let h = HWND(a.hwnd as _);
            if !IsWindow(h).as_bool() || IsHungAppWindow(h).as_bool() || IsIconic(h).as_bool() {
                continue;
            }
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_err() {
                continue;
            }
            let rect = rect4(r);
            let home = homes.get(&a.hwnd).copied();
            let want = if let Some(want) = home.and_then(|home| back_home(&home, rect, now)) {
                homes.remove(&a.hwnd);
                want
            } else if let Some(want) = follow_monitor(a.rect, a.monitor, now) {
                want
            } else {
                // Kullanıcının bu arada öbür ekrana aldığı pencere orada kalır.
                let here = rect == a.rect || win::device_name(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) == a.device;
                if !here || pid_of(h) == front || covers_bare(h, rect, a.monitor) {
                    continue;
                }
                let Some(want) = fit_monitor(rect, a.monitor, now) else { continue };
                // Ekran üst üste daralırsa ilk (asıl) yer korunur.
                let first = home.filter(|home| home.fitted[..2] == rect[..2]).unwrap_or(Home { monitor: a.monitor, rect, fitted: want });
                homes.insert(a.hwnd, Home { fitted: want, ..first });
                fitted += 1;
                want
            };
            if rect == want {
                continue;
            }
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
            if SetWindowPos(h, None, want[0], want[1], want[2] - want[0], want[3] - want[1], flags).is_ok() {
                moved += 1;
            }
        }
    }
    if moved > 0 {
        info!("ekranı kayan pencereler ekranıyla taşındı: {moved} (daralan ekrana sığdırılan: {fitted})");
    }
}

impl Memory {
    /// Düzenli kayıt: dizilim değişmişse yerleşmesini bekler.
    pub fn snapshot(&mut self) {
        if self.settling {
            return;
        }
        let sig = layouts::signature();
        if !self.current.is_empty() && sig != self.current {
            return;
        }
        self.current = sig.clone();
        let spots = layouts::capture().into_iter().map(|e| (e.hwnd, e.spot)).collect();
        self.seen.insert(sig, spots);
        self.anchors = anchors_now();
    }

    /// Ekran dizilimi değişti ya da bilgisayar uyumaya gidiyor/uyanıyor:
    /// geri koyma yapılana kadar yerler yazılmasın.
    pub fn hold(&mut self) {
        self.settling = true;
    }

    /// Yeni dizilimin kaydını geri koyar. `blocked`: tam ekran uygulama var.
    /// Engelliyken de pencereler kayan ekranlarıyla taşınır (z sırası değişmeden).
    pub fn restore(&mut self, blocked: bool) {
        self.settling = false;
        let sig = layouts::signature();
        let changed = sig != self.current;
        self.current = sig.clone();
        let anchors = if changed || blocked { self.anchors.clone() } else { Vec::new() };
        let spots = if blocked { None } else { self.seen.get(&sig).cloned() };
        if anchors.is_empty() && spots.is_none() {
            return;
        }
        // Yanıt vermeyen bir pencere ana süreci bekletmesin.
        let homes = self.homes.clone();
        std::thread::spawn(move || {
            reanchor(anchors, &homes);
            if let Some(spots) = spots {
                let moved = spots.iter().filter(|(h, s)| layouts::place(**h, s)).count();
                info!("pencere yerleri geri kondu: {moved}/{}", spots.len());
            }
        });
    }

    /// Ayar kapandı: bellek boşalsın.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: [i32; 4] = [0, 0, 1920, 1080];
    const IKINCI: [i32; 4] = [1920, 0, 3840, 1080];

    #[test]
    fn oyun_cozunurlugu_degisince_ikinci_ekrandaki_pencere_ekranla_gider() {
        // CS2 ana ekranı 1568x1080 yapınca ikinci ekran X=1568'e kayar.
        let simdi = [1568, 0, 3488, 1080];
        assert_eq!(follow_monitor(IKINCI, IKINCI, simdi), Some(simdi));
        assert_eq!(follow_monitor([2000, 100, 2800, 700], IKINCI, simdi), Some([1648, 100, 2448, 700]));
        // Oyundan çıkınca ekran geri gelir, pencere de eski yerine döner.
        assert_eq!(follow_monitor(IKINCI, IKINCI, IKINCI), Some(IKINCI));
    }

    /// Valorant 4:3: ana ekran 1440x1080 olur.
    const DAR: [i32; 4] = [0, 0, 1440, 1080];

    #[test]
    fn daralan_ekrandan_tasan_pencere_sigdirilir() {
        // Büyütülmüş pencere: görünmez 8 piksellik kenar payı korunur.
        assert_eq!(fit_monitor([-8, -8, 1928, 1088], ANA, DAR), Some([-8, -8, 1448, 1088]));
        // Sağdaki pencere boyutunu koruyup içeri kayar.
        assert_eq!(fit_monitor([1100, 200, 1900, 800], ANA, DAR), Some([640, 200, 1440, 800]));
        // Tamamı eski sağ kısımda kalan pencere de geri gelir.
        assert_eq!(fit_monitor([1500, 0, 1920, 500], ANA, DAR), Some([1020, 0, 1440, 500]));
        // Yeni ekrandan geniş pencere küçülür.
        assert_eq!(fit_monitor([100, 50, 1800, 900], ANA, DAR), Some([0, 50, 1440, 900]));
        // Yükseklik de azalabilir (1280x960).
        assert_eq!(fit_monitor([100, 300, 900, 1060], ANA, [0, 0, 1280, 960]), Some([100, 200, 900, 960]));
    }

    #[test]
    fn tasmayan_pencereye_dokunulmaz() {
        assert_eq!(fit_monitor([100, 100, 900, 700], ANA, DAR), None);
        // Uygulama yeni ekrana kendi uymuş.
        assert_eq!(fit_monitor([-8, -8, 1448, 1088], ANA, DAR), None);
        // Ekran büyüdü.
        assert_eq!(fit_monitor([100, 100, 500, 500], ANA, [0, 0, 2560, 1440]), None);
        assert_eq!(follow_monitor([100, 100, 500, 500], ANA, [0, 0, 2560, 1440]), None);
    }

    #[test]
    fn ekran_eski_boyutuna_donunce_pencere_yerine_doner() {
        let asil = [1100, 200, 1900, 800];
        let fitted = fit_monitor(asil, ANA, DAR).unwrap();
        let home = Home { monitor: ANA, rect: asil, fitted };
        assert_eq!(back_home(&home, fitted, ANA), Some(asil));
        // Ekran hâlâ dar: beklenir.
        assert_eq!(back_home(&home, fitted, DAR), None);
        // Kullanıcı bu arada taşımış: karışılmaz.
        assert_eq!(back_home(&home, [10, 10, 810, 610], ANA), None);
    }
}
