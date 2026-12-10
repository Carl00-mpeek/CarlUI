//! Bu modül "tarayıcı açmadan bir dosyayı indir ve ilerlemesini gör" sorununu
//! şu yöntemle çözüyor: indirme `carlui-dl` motoruyla ayrı bir iş
//! parçacığında, sunucu izin veriyorsa birden çok bağlantıyla (ayarlardan
//! 8/16/32/64) iner. Ayarlardan seçilen klasöre (varsayılan
//! İndirilenler), türüne göre Programlar, Sıkıştırılmış… altına yazılır. Hapta gerçek yüzde ve hız görünür;
//! bitince "Aç / Klasörü aç" penceresi (İndirmeler uygulaması) açılır.
//!
//! Yarım dosya `.carlui-part` adıyla durur, yalnızca tamamlanınca asıl adını
//! alır. Duraklatınca parçaların nerede kaldığı yan dosyaya yazılır;
//! sürdürünce (CarlUI yeniden açılsa bile) kaldığı yerden devam eder.
//!
//! Liste ve geçmiş `downloads.json`'a yazılır; İndirmeler uygulaması oradan
//! okur, komutlarını veri yoluyla gönderir (bkz. `app.rs`).
//!
//! Tarayıcının kendi indirmeleri ayrı izlenir (bkz. `downloads.rs`).

mod app;
mod early;
mod keep;
mod mini;
mod run;
#[cfg(test)]
mod tests;

use crate::*;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, AtomicU8},
};

pub use early::set_conns as early_conns;
pub use mini::{mini, Mini};

pub(crate) const TIMER_DL: usize = 31;

const RUNNING: u8 = 0;
const DONE: u8 = 1;
const FAILED: u8 = 2;
const CANCELLED: u8 = 3;
const PAUSED: u8 = 4;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Job {
    id: u64,
    url: String,
    /// Ek istek başlıkları ("Cookie: …\r\nReferer: …"): eklentiden gelen oturum.
    /// Diske yazılmaz.
    headers: String,
    /// Kullanıcının "Farklı kaydet" ile seçtiği tam yol.
    dest: Option<PathBuf>,
    name: Mutex<String>,
    /// Yazılan asıl yol (ilk istekte belirlenir; sürdürünce aynısı kullanılır).
    target: Mutex<Option<PathBuf>>,
    path: Mutex<Option<PathBuf>>,
    error: Mutex<String>,
    ctl: carlui_dl::Ctl,
    state: AtomicU8,
    added: u64,
    /// Listeden kaldırıldı: bitince geçmişe yazılmaz.
    hidden: std::sync::atomic::AtomicBool,
    /// Karar bekliyor (kart açık): arka planda iner ama listede ve hapta görünmez.
    pending: std::sync::atomic::AtomicBool,
    /// Karttan "Tarayıcıya bırak" ya da "İptal": inen dosya da silinir.
    discard: std::sync::atomic::AtomicBool,
    /// Duraklatma bitmeden "Sürdür"e basıldı: iş parçacığı duraklamış olarak
    /// çıkarsa hemen yeniden başlatılır.
    again: std::sync::atomic::AtomicBool,
    /// "Farklı kaydet" ile sonradan seçilen yol ve dosyanın asıl adını alıp almadığı.
    moveto: Mutex<(Option<PathBuf>, bool)>,
}

impl Job {
    fn new(id: u64, url: String, headers: String, name: String, dest: Option<PathBuf>, target: Option<PathBuf>) -> Job {
        Job {
            id,
            url,
            headers,
            dest,
            name: Mutex::new(name),
            target: Mutex::new(target),
            path: Mutex::new(None),
            error: Mutex::new(String::new()),
            ctl: carlui_dl::Ctl::default(),
            state: AtomicU8::new(RUNNING),
            added: carlui_dl::store::now(),
            hidden: Default::default(),
            pending: Default::default(),
            discard: Default::default(),
            again: Default::default(),
            moveto: Mutex::new((None, false)),
        }
    }

    fn name(&self) -> String {
        self.name.lock().map(|n| n.clone()).unwrap_or_default()
    }

    fn target(&self) -> Option<PathBuf> {
        self.target.lock().ok().and_then(|t| t.clone())
    }

    /// İptal istendi: bağlantılar arkada kapanırken bile listede görünmez.
    fn cancelling(&self) -> bool {
        self.ctl.cancel.load(Ordering::Relaxed)
    }

    fn paused(&self) -> bool {
        self.ctl.pause.load(Ordering::Relaxed)
    }

    fn got(&self) -> u64 {
        self.ctl.got.load(Ordering::Relaxed)
    }

    fn total(&self) -> u64 {
        self.ctl.total.load(Ordering::Relaxed)
    }
}

static JOBS: Mutex<Vec<Arc<Job>>> = Mutex::new(Vec::new());

fn jobs() -> Vec<Arc<Job>> {
    JOBS.lock().map(|v| v.clone()).unwrap_or_default()
}

fn running() -> Vec<Arc<Job>> {
    jobs().into_iter().filter(|j| j.state.load(Ordering::Relaxed) == RUNNING).collect()
}

/// Süren ya da duraklatılmış indirmeler.
fn live() -> Vec<Arc<Job>> {
    jobs().into_iter().filter(|j| matches!(j.state.load(Ordering::Relaxed), RUNNING | PAUSED)).collect()
}

fn find(id: u64) -> Option<Arc<Job>> {
    jobs().into_iter().find(|j| j.id == id)
}

/// Adada düğmeleriyle görünen indirme satırı.
#[derive(Clone, Debug)]
pub struct DlRow {
    pub id: u64,
    pub name: String,
    pub got: u64,
    pub total: u64,
    pub speed: f64,
    pub paused: bool,
}

impl DlRow {
    /// "%12 · 420 MB / 3,5 GB · 48 MB/sn" ya da "Duraklatıldı · 420 MB / 3,5 GB".
    pub fn status(&self) -> String {
        let mut parts = Vec::new();
        if self.paused {
            parts.push(t!("Duraklatıldı", "Paused").to_string());
        } else if let Some(p) = (self.got * 100).checked_div(self.total) {
            parts.push(carlui_core::lang::pct(p.min(99) as f32));
        }
        if self.total > 0 {
            parts.push(format!("{} / {}", carlui_sys::bytes(self.got as f64), carlui_sys::bytes(self.total as f64)));
        } else {
            parts.push(carlui_sys::bytes(self.got as f64));
        }
        if !self.paused && self.speed > 1.0 {
            parts.push(format!("{}{}", carlui_sys::bytes(self.speed), t!("/sn", "/s")));
        }
        parts.join(" · ")
    }

    pub fn frac(&self) -> f32 {
        if self.total > 0 { (self.got as f64 / self.total as f64).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }
}

pub fn rows() -> Vec<DlRow> {
    live().iter().filter(|j| !j.pending.load(Ordering::Relaxed) && !j.cancelling()).map(|j| DlRow { id: j.id, name: j.name(), got: j.got(), total: j.total(), speed: j.ctl.speed(), paused: j.paused() }).collect()
}

/// Süren indirmeler: (ad, inen, toplam (0 = bilinmiyor), bayt/sn). Duraklatılanlar hızsız.
pub fn active() -> Vec<(String, u64, u64, f64)> {
    rows().into_iter().map(|r| (r.name, r.got, r.total, if r.paused { 0.0 } else { r.speed })).collect()
}

/// Uzun dosya adını ortadan kısaltır, uzantıyı korur: "ubuntu-24.04…iso".
fn short_name(name: &str, max: usize) -> String {
    let n: Vec<char> = name.chars().collect();
    if n.len() <= max {
        return name.to_string();
    }
    let ext = name.rfind('.').map(|i| name[i + 1..].chars().count()).filter(|&e| e > 0 && e <= 5).unwrap_or(0);
    let head = max.saturating_sub(ext + 1).max(1);
    let tail: String = n[n.len() - ext..].iter().collect();
    format!("{}…{tail}", n[..head].iter().collect::<String>())
}

/// Kalan süre: "45 sn kaldı", "3 dk kaldı", "1 sa 5 dk kaldı".
fn eta(secs: u64) -> String {
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    if secs < 60 {
        t!(format!("{secs} sn kaldı"), format!("{secs}s left"))
    } else if h == 0 {
        t!(format!("{m} dk kaldı"), format!("{m} min left"))
    } else {
        t!(format!("{h} sa {m} dk kaldı"), format!("{h} h {m} min left"))
    }
}

/// Hapta sayılan bütün indirmeler: (ad, inen, toplam (0 = bilinmiyor), bayt/sn).
/// Kendi indirmelerimiz + eklentinin bildirdiği tarayıcı indirmeleri; ikisi de
/// yoksa (ayar açıksa) başka bir programın indirmesi (Steam'de toplam da bilinir).
fn gather(c: &carlui_core::config::DownloadConfig) -> Vec<(String, u64, u64, f64)> {
    let mut a = active();
    a.extend(crate::bridge::browser());
    if a.is_empty() {
        a.extend(crate::netwatch::current().filter(|_| c.others));
    }
    a
}

/// Haptaki metin; hangi parçaların görüneceği ayarlardan seçilir
/// ("↓ ubuntu…iso · %12 · 420 MB / 3,5 GB · 48 MB/sn · 1 dk kaldı").
pub fn pill(c: &carlui_core::config::DownloadConfig) -> Option<String> {
    let own = rows();
    let all_paused = !own.is_empty() && own.iter().all(|r| r.paused);
    let a = gather(c);
    if a.is_empty() {
        return None;
    }
    let got: u64 = a.iter().map(|d| d.1).sum();
    let total: u64 = a.iter().map(|d| d.2).sum();
    let speed: f64 = a.iter().map(|d| d.3).sum();
    let known = a.iter().all(|d| d.2 > 0) && total > 0;
    let mut parts = Vec::new();
    match a.as_slice() {
        [one] if c.name && !one.0.is_empty() => parts.push(short_name(&one.0, 26)),
        [_] => {}
        _ => parts.push(t!(format!("{} dosya", a.len()), format!("{} files", a.len()))),
    }
    if known && c.percent {
        parts.push(carlui_core::lang::pct((got * 100 / total).min(99) as f32));
    }
    if known && c.size {
        parts.push(format!("{} / {}", carlui_sys::bytes(got as f64), carlui_sys::bytes(total as f64)));
    } else if !known || !c.percent {
        parts.push(carlui_sys::bytes(got as f64));
    }
    if speed > 1.0 && c.speed {
        parts.push(format!("{}{}", carlui_sys::bytes(speed), t!("/sn", "/s")));
    }
    if speed > 1.0 && known && c.eta {
        parts.push(eta(((total.saturating_sub(got)) as f64 / speed).ceil() as u64));
    }
    if all_paused && a.len() == own.len() {
        parts.push(t!("duraklatıldı", "paused").into());
        return Some(format!("⏸ {}", parts.join(" · ")));
    }
    Some(format!("↓ {}", parts.join(" · ")))
}

/// Adresten dosya adı tahmini ("…/setup.exe?x=1" → "setup.exe").
pub fn name_from_url(url: &str) -> String {
    carlui_dl::names::from_url(url)
}

/// Dosyanın ineceği klasör: ayarlardan seçilen (boşsa İndirilenler); tür
/// klasörü açıksa onun altındaki Programlar, Video…
pub fn folder_for(c: &carlui_core::config::DownloadConfig, name: &str) -> Option<PathBuf> {
    c.base().map(|d| carlui_dl::category::folder(&d, name, c.sort))
}

/// Tıklanınca dosyayı açar.
pub fn open(path: &str) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        windows::Win32::UI::Shell::ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}
