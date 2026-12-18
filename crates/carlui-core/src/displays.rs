//! Bu modül "birden çok ekranın her birini ayrı ayarla" sorununu çözüyor:
//! bağlı ekranlar adları ve parlaklıklarıyla listelenir, monitörün DDC/CI ile
//! bildirdiği ek ayarlar (karşıtlık, keskinlik, ses, renk modu) okunur ve yazılır.
//!
//! Her DDC/CI çağrısı ~50 ms sürer, yetenek listesi saniyeyi bulabilir:
//! - Okumalar ([`list`], [`features`]) arka plan iş parçacığında çağrılmalı.
//! - Yazmalar [`set`] ile sıraya girer ve hemen döner; sürüklerken biriken ara
//!   değerler atlanır, her ayarın yalnızca son değeri monitöre gider.

use crate::win;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering::SeqCst},
        Mutex,
    },
    time::{Duration, Instant},
};
use windows::Win32::{Devices::Display::*, Foundation::*, Graphics::Gdi::HMONITOR};

/// VESA MCCS kodları.
pub const BRIGHTNESS: u8 = 0x10;
pub const CONTRAST: u8 = 0x12;
pub const PRESET: u8 = 0x14;
pub const VOLUME: u8 = 0x62;
pub const SHARPNESS: u8 = 0x87;

/// Ayarlarda gösterilebilen ekler. Yanlış seçilince ekranı karartan ya da
/// görüntüyü kaybettiren kodlar (güç 0xD6, giriş 0x60) bilerek yok.
const EXTRAS: [u8; 4] = [CONTRAST, SHARPNESS, VOLUME, PRESET];

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// GDI aygıt adı (`\\.\DISPLAY1`): yazarken ekranı bununla buluruz.
    pub id: String,
    /// Kullanıcıya gösterilen ad; ekranlar arasında benzersizdir.
    pub name: String,
    pub primary: bool,
    /// 0..1; monitör DDC/CI desteklemiyorsa None.
    pub brightness: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub code: u8,
    pub cur: u32,
    /// Seçenekli ayarlarda 0.
    pub max: u32,
    /// Seçenekli ayarlarda (renk modu) monitörün kabul ettiği değerler.
    pub allowed: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    /// 0..1; monitörün kendi en yüksek değerine çevrilir.
    Part(f32),
    /// Monitöre olduğu gibi giden değer.
    Raw(u32),
}

/// Ekranın ilk fiziksel monitörüyle `f`'yi çalıştırır.
fn with_physical<R>(mon: HMONITOR, f: impl FnOnce(HANDLE) -> Option<R>) -> Option<R> {
    unsafe {
        let mut n = 0u32;
        GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut n).ok()?;
        if n == 0 {
            return None;
        }
        let mut list = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(mon, &mut list).ok()?;
        let r = f(list[0].hPhysicalMonitor);
        let _ = DestroyPhysicalMonitors(&list);
        r
    }
}

/// (şimdiki, en yüksek), monitörün bildirdiği gibi. DDC/CI hattı meşgulken tek tük hata verir: yeniden denenir.
fn read(h: HANDLE, code: u8) -> Option<(u32, u32)> {
    (0..3).find_map(|n| {
        if n > 0 {
            std::thread::sleep(Duration::from_millis(40));
        }
        let (mut cur, mut max) = (0u32, 0u32);
        let ok = unsafe { GetVCPFeatureAndVCPFeatureReply(h, code, None, &mut cur, Some(&mut max)) };
        (ok != 0).then_some((cur, max))
    })
}

/// Sürekli ayarlar için: geçerli bir aralığı olan değer.
fn read_range(h: HANDLE, code: u8) -> Option<(u32, u32)> {
    read(h, code).filter(|r| r.1 > 0).map(|(cur, max)| (cur.min(max), max))
}

/// Windows'un bildiği monitör adları: aygıt adı → model ("H25T7").
fn friendly_names() -> HashMap<String, String> {
    let text = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).trim().to_string();
    let mut out = HashMap::new();
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).is_err() {
            return out;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).is_err() {
            return out;
        }
        for p in paths.iter().take(np as usize) {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = std::mem::size_of_val(&src) as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            let mut dst = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            dst.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            dst.header.size = std::mem::size_of_val(&dst) as u32;
            dst.header.adapterId = p.targetInfo.adapterId;
            dst.header.id = p.targetInfo.id;
            // SAFETY: başlıklar kendi yapılarının ilk alanı, boyutları doğru.
            if DisplayConfigGetDeviceInfo(&mut src.header) == 0 && DisplayConfigGetDeviceInfo(&mut dst.header) == 0 {
                out.entry(text(&src.viewGdiDeviceName)).or_insert(text(&dst.monitorFriendlyDeviceName));
            }
        }
    }
    out
}

/// Soldan sağa sıralı ekranların görünen adları: model adı yoksa ya da başka
/// ekranla aynıysa sıra numarası kullanılır; birden çok ekranda ana ekran belirtilir.
fn labels(items: &[(String, bool)]) -> Vec<String> {
    let many = items.len() > 1;
    items
        .iter()
        .enumerate()
        .map(|(i, (name, primary))| {
            let twins = items.iter().filter(|(o, _)| o == name).count() > 1;
            let base = match (name.is_empty(), twins) {
                (true, _) if !many => t!("Ekran", "Display").to_string(),
                (true, _) => format!("{} {}", t!("Ekran", "Display"), i + 1),
                (_, true) => format!("{name} ({})", i + 1),
                _ => name.clone(),
            };
            if many && *primary { format!("{base} · {}", t!("ana ekran", "main")) } else { base }
        })
        .collect()
}

/// Bağlı ekranlar, soldan sağa. `brightness` için DDC/CI okunur (yavaş).
pub fn list() -> Vec<Display> {
    let mut mons = win::monitors();
    mons.sort_by_key(|m| (m.rect.left, m.rect.top));
    let names = friendly_names();
    let ids: Vec<String> = mons.iter().map(|m| win::device_name(m.handle)).collect();
    let items: Vec<(String, bool)> = mons.iter().zip(&ids).map(|(m, id)| (names.get(id).cloned().unwrap_or_default(), m.primary)).collect();
    // Ekranlar ayrı hatlarda: aynı anda okunur, ekran sayısı süreyi uzatmaz.
    let levels: Vec<Option<f32>> = std::thread::scope(|s| {
        let jobs: Vec<_> = mons
            .iter()
            .map(|m| {
                let raw = m.handle.0 as isize;
                s.spawn(move || with_physical(HMONITOR(raw as _), |h| read_range(h, BRIGHTNESS)).map(|(c, max)| c as f32 / max as f32))
            })
            .collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    let names = labels(&items);
    ids.into_iter()
        .zip(names)
        .zip(mons.iter().zip(levels))
        .map(|((id, name), (m, brightness))| Display { id, name, primary: m.primary, brightness })
        .collect()
}

fn handle_of(id: &str) -> Option<HMONITOR> {
    win::monitors().into_iter().map(|m| m.handle).find(|&h| win::device_name(h) == id)
}

/// Monitörün desteklediği ek ayarlar (çok yavaş: yetenek listesi okunur).
pub fn features(id: &str) -> Vec<Feature> {
    let Some(mon) = handle_of(id) else { return Vec::new() };
    with_physical(mon, |h| {
        let caps = parse_caps(&capabilities(h)?);
        // Monitörler desteklemedikleri kodlara da yanıt verebiliyor: liste esas alınır.
        let found = EXTRAS.iter().filter_map(|&code| {
            let allowed = caps.get(&code)?.clone();
            if code == PRESET && allowed.len() < 2 {
                return None;
            }
            // Seçenekli ayarda en yüksek değerin anlamı yok, değer düşük bayttadır.
            let (cur, max) = if code == PRESET { read(h, code).map(|(c, _)| (c & 0xFF, 0))? } else { read_range(h, code)? };
            Some(Feature { code, cur, max, allowed })
        });
        Some(found.collect())
    })
    .unwrap_or_default()
}

fn capabilities(h: HANDLE) -> Option<String> {
    (0..3).find_map(|_| unsafe {
        let mut len = 0u32;
        if GetCapabilitiesStringLength(h, &mut len) == 0 || len == 0 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        if CapabilitiesRequestAndCapabilitiesReply(h, &mut buf) == 0 {
            return None;
        }
        Some(String::from_utf8_lossy(&buf).trim_end_matches('\0').to_string())
    })
}

/// "…vcp(10 12 14(01 05) 60(0F 11))…" → kod → kabul edilen değerler.
fn parse_caps(caps: &str) -> HashMap<u8, Vec<u8>> {
    let mut out: HashMap<u8, Vec<u8>> = HashMap::new();
    let lower = caps.to_ascii_lowercase();
    let Some(at) = lower.find("vcp(") else { return out };
    let (mut depth, mut last, mut word) = (1, None, String::new());
    for c in lower[at + 4..].chars() {
        if c.is_ascii_hexdigit() {
            word.push(c);
            if word.len() < 2 {
                continue;
            }
        }
        // Bazı monitörler kodları boşluksuz yazar: iki hane dolunca kod biter.
        if let Ok(v) = u8::from_str_radix(&std::mem::take(&mut word), 16) {
            if depth == 1 {
                out.entry(v).or_default();
                last = Some(v);
            } else if let Some(list) = last.and_then(|l| out.get_mut(&l)) {
                list.push(v);
            }
        }
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    out
}

#[derive(Default)]
struct Queue {
    waiting: Vec<(String, u8, Level)>,
    running: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { waiting: Vec::new(), running: false });
static WRITES: AtomicU64 = AtomicU64::new(0);

impl Queue {
    /// Aynı ayarın bekleyen eski değeri yenisiyle değişir.
    fn push(&mut self, id: &str, code: u8, v: Level) {
        match self.waiting.iter_mut().find(|(i, c, _)| i == id && *c == code) {
            Some(w) => w.2 = v,
            None => self.waiting.push((id.to_string(), code, v)),
        }
    }
}

/// Ayarı sıraya koyar ve hemen döner.
pub fn set(id: &str, code: u8, v: Level) {
    WRITES.fetch_add(1, SeqCst);
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    q.push(id, code, v);
    if !q.running {
        q.running = true;
        std::thread::spawn(drain);
    }
}

/// Şimdiye dek istenen yazma sayısı: okuma sürerken değiştiyse okunan değer
/// eskidir, kaydırıcıyı geri sıçratmamak için atılmalıdır.
pub fn writes() -> u64 {
    WRITES.load(SeqCst)
}

/// Bekleyen yazmaların bitmesini en çok `limit` kadar bekler (süreç kapanırken).
pub fn finish(limit: Duration) {
    let end = Instant::now() + limit;
    while QUEUE.lock().unwrap_or_else(|e| e.into_inner()).running && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn drain() {
    // En yüksek değer ayar başına bir kez okunur; sonraki yazmalar tek çağrıdır.
    let mut tops: HashMap<(String, u8), u32> = HashMap::new();
    loop {
        let (id, code, v) = {
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            if q.waiting.is_empty() {
                q.running = false;
                return;
            }
            q.waiting.remove(0)
        };
        let Some(mon) = handle_of(&id) else { continue };
        with_physical(mon, |h| {
            let raw = match v {
                Level::Raw(n) => n,
                Level::Part(p) => {
                    let key = (id, code);
                    let top = match tops.get(&key) {
                        Some(&t) => t,
                        None => {
                            let t = read_range(h, code)?.1;
                            tops.insert(key, t);
                            t
                        }
                    };
                    (top as f32 * p.clamp(0.0, 1.0)).round() as u32
                }
            };
            for _ in 0..3 {
                if unsafe { SetVCPFeature(h, code, raw) } != 0 {
                    return Some(());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            None
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_codes_and_values() {
        let c = parse_caps("(prot(monitor)type(lcd)cmds(01 02)vcp(02 10 12 14(01 05 0B) 16 60(0F 11 ) 87)mccs_ver(2.2))");
        assert_eq!(c[&0x14], vec![1, 5, 0x0B]);
        assert_eq!(c[&0x60], vec![0x0F, 0x11]);
        assert!(c.contains_key(&SHARPNESS) && c.contains_key(&CONTRAST));
        // Liste dışındaki sayılar (cmds, mccs_ver) kod sayılmaz.
        assert!(!c.contains_key(&1) && !c.contains_key(&0x22));
    }

    #[test]
    fn caps_without_spaces_or_broken() {
        let c = parse_caps("VCP(101214(0105)62)");
        assert_eq!(c[&0x14], vec![1, 5]);
        assert!(c.contains_key(&0x10) && c.contains_key(&VOLUME));
        assert!(parse_caps("").is_empty());
        assert_eq!(parse_caps("vcp(10 14(01").len(), 2);
    }

    #[test]
    fn names_are_unique() {
        let l = labels(&[("A".into(), true), ("A".into(), false), (String::new(), false)]);
        assert!(l[0].starts_with("A (1) · "));
        assert_eq!(l[1], "A (2)");
        assert!(l[2].ends_with(" 3"));
        // Tek ekranda "ana ekran" yazmaya gerek yok.
        assert_eq!(labels(&[("A".into(), true)]), ["A"]);
    }

    #[test]
    fn queue_keeps_latest() {
        let mut q = Queue::default();
        q.push("a", BRIGHTNESS, Level::Part(0.1));
        q.push("b", BRIGHTNESS, Level::Part(0.2));
        q.push("a", BRIGHTNESS, Level::Part(0.9));
        assert_eq!(q.waiting, [("a".into(), BRIGHTNESS, Level::Part(0.9)), ("b".into(), BRIGHTNESS, Level::Part(0.2))]);
    }
}
