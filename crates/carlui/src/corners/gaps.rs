//! Kenar boşluğu: her monitörün çalışma alanı (`SPI_SETWORKAREA`) her kenardan
//! daraltılır; büyütülen ve yakalanan pencereler bu alana oturur, tam ekran
//! uygulamalar monitörün tamamını kullandığı için etkilenmez.
//!
//! Geri alma: değiştirmeden önceki alan ("taban") hem bellekte hem durum
//! dosyasında tutulur. Normal kapanış, koruyucu süreç ve `--repair` dosyaya
//! bakarak alanı geri koyar. Ayar kalıcı değildir (`SPIF_UPDATEINIFILE` yok);
//! yeniden başlatma ya da explorer'ın yeniden başlaması da alanı sıfırlar.
//!
//! Explorer çalışma alanını kendi de yazar (görev çubuğu yer değiştirince,
//! otomatik gizle açılıp kapanınca). Bu yüzden her `apply`, monitörün şu anki
//! alanı bizim yazdığımız değilse onu yeni taban sayar.
//!
//! Koordinatlar fiziksel pikseldir: çağıran iş parçacığı "monitör başına DPI
//! farkında" olmalı (`restore_saved` bunu kendisi ayarlar).

use carlui_core::config::{scaled, shrink};
use carlui_core::{info, paths, warn};
use serde::{Deserialize, Serialize};
use windows::Win32::{
    Foundation::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

type Rect = [i32; 4];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Entry {
    /// Monitörün tamamı; monitörü tanımak için.
    monitor: Rect,
    /// Bizden önceki çalışma alanı.
    base: Rect,
    /// Bizim yazdığımız alan.
    ours: Rect,
}

#[derive(Default)]
pub struct Gaps {
    entries: Vec<Entry>,
}

fn state_path() -> std::path::PathBuf {
    paths::data_dir().join("gaps-state.json")
}

fn rect_of(r: RECT) -> Rect {
    [r.left, r.top, r.right, r.bottom]
}

/// (monitör, çalışma alanı, ölçek) listesi.
fn screens() -> Vec<(Rect, Rect, f32)> {
    carlui_core::win::monitors()
        .into_iter()
        .map(|m| {
            let (mut dx, mut dy) = (96u32, 96u32);
            unsafe {
                let _ = GetDpiForMonitor(m.handle, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            }
            (rect_of(m.rect), rect_of(m.work), dx.max(96) as f32 / 96.0)
        })
        .collect()
}

fn set_work(r: Rect) -> bool {
    let rc = RECT { left: r[0], top: r[1], right: r[2], bottom: r[3] };
    unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&rc as *const _ as *mut _), SPIF_SENDCHANGE).is_ok() }
}

impl Gaps {
    /// Boşluğu (96 DPI pikseli) uygular; 0 ise eski alanları geri koyar.
    pub fn apply(&mut self, gap: u32) {
        if gap == 0 {
            self.restore();
            return;
        }
        let mut next = Vec::new();
        for (mon, work, scale) in screens() {
            let base = match self.entries.iter().find(|e| e.monitor == mon) {
                Some(e) if e.ours == work => e.base,
                _ => work,
            };
            let ours = shrink(base, scaled(gap, scale));
            if ours != work && !set_work(ours) {
                warn!("boşluk: çalışma alanı yazılamadı ({mon:?})");
                continue;
            }
            next.push(Entry { monitor: mon, base, ours });
        }
        if next != self.entries {
            info!("boşluk: {gap} px, {} monitör", next.len());
        }
        self.entries = next;
        self.save();
    }

    /// Alanları geri koyar. Bu arada başkası (explorer) alanı değiştirdiyse
    /// onunkine dokunulmaz.
    pub fn restore(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        put_back(&self.entries);
        self.entries.clear();
        let _ = std::fs::remove_file(state_path());
        info!("boşluk: çalışma alanları geri kondu");
    }

    fn save(&self) {
        if self.entries.is_empty() {
            let _ = std::fs::remove_file(state_path());
            return;
        }
        if let Ok(text) = serde_json::to_string(&self.entries) {
            let _ = std::fs::write(state_path(), text);
        }
    }
}

fn put_back(entries: &[Entry]) {
    let now = screens();
    for e in entries {
        if let Some((_, work, _)) = now.iter().find(|(m, _, _)| *m == e.monitor) {
            if *work == e.ours && e.base != e.ours {
                set_work(e.base);
            }
        }
    }
}

/// Önceki oturumun (çökme, sonlandırma) bıraktığı daraltılmış alanları geri
/// koyar. Ana süreç DPI farkında olmadığı için bu iş parçacığı geçici olarak
/// fiziksel koordinatlara geçer.
pub fn restore_saved() {
    let path = state_path();
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let entries: Vec<Entry> = serde_json::from_str(&text).unwrap_or_default();
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        put_back(&entries);
        if !old.is_invalid() {
            SetThreadDpiAwarenessContext(old);
        }
    }
    let _ = std::fs::remove_file(&path);
    if !entries.is_empty() {
        warn!("önceki oturumdan kalan pencere boşluğu geri alındı");
    }
}
