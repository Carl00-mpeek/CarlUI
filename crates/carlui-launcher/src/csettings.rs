//! CarlUI'nin kendi ayarları aramada: "dock boyutu", "pano geçmişi" yazınca
//! ayarlar penceresindeki satır çıkar; Enter o satıra gider.
//!
//! Dizini ayarlar penceresi yazar (`%LOCALAPPDATA%\CarlUI\settings-index.txt`,
//! bkz. `carlui-settings/src/meta.rs`): bütün sayfaları görünmeden çizip satır
//! başlıklarını topladığı için elle tutulan bir liste yok. Dosya yoksa ya da
//! başka sürümün / dilinse `carlui-settings --index` bir kez arka planda
//! çalıştırılır; o arada sonuç çıkmaz.

use crate::search::{norm, score, Act, Icon, Item};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::SystemTime,
};

const MAGIC: &str = "carlui-settings-index";
/// En çok kaç ayar satırı gösterilir (uygulamaların önüne geçmesin).
const MAX: usize = 4;

struct Row {
    page: String,
    page_title: String,
    section: String,
    label: String,
    norm: String,
}

static CACHE: Mutex<Option<(SystemTime, Vec<Row>)>> = Mutex::new(None);
static ASKED: AtomicBool = AtomicBool::new(false);

fn lang() -> &'static str {
    if carlui_core::lang::is_tr() {
        "tr"
    } else {
        "en"
    }
}

/// Dizin dosyasını okur. Sürüm ya da dil tutmazsa `None` (yeniden yazdırılır).
fn parse(text: &str) -> Option<Vec<Row>> {
    let mut it = text.lines();
    let head: Vec<&str> = it.next()?.split('\t').collect();
    if head.first() != Some(&MAGIC) || head.get(1) != Some(&env!("CARGO_PKG_VERSION")) || head.get(2) != Some(&lang()) {
        return None;
    }
    Some(
        it.filter_map(|l| {
            let mut f = l.split('\t');
            let (page, page_title, section, label) = (f.next()?, f.next()?, f.next()?, f.next()?.trim());
            // Kullanıcının kendi verisi olan satırlar (hariç tutulan .exe'ler,
            // kısaltmalar) ayar değildir.
            if label.is_empty() || label.starts_with(';') || label.to_lowercase().ends_with(".exe") {
                return None;
            }
            Some(Row { page: page.into(), page_title: page_title.into(), section: section.into(), label: label.into(), norm: norm(label) })
        })
        .collect(),
    )
}

/// Dizin eksik/eskiyse ayarlar programına bir kez yazdırır.
fn refresh() {
    if ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let exe = carlui_core::paths::sibling_exe("carlui-settings.exe");
    if exe.exists() {
        if let Err(e) = std::process::Command::new(&exe).arg("--index").spawn() {
            carlui_core::warn!("arama: ayar dizini yazdırılamadı: {e}");
        }
    }
}

fn with_rows<T>(f: impl FnOnce(&[Row]) -> T) -> T {
    let path = carlui_core::paths::data_dir().join("settings-index.txt");
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = matches!((&*cache, mtime), (Some((t, _)), Some(m)) if *t == m);
    if !fresh {
        let rows = mtime.and_then(|_| std::fs::read_to_string(&path).ok()).and_then(|t| parse(&t));
        if rows.is_none() {
            refresh();
        }
        *cache = Some((mtime.unwrap_or(SystemTime::UNIX_EPOCH), rows.unwrap_or_default()));
    }
    f(cache.as_ref().map(|(_, r)| r.as_slice()).unwrap_or(&[]))
}

/// `q` (normalize edilmiş sorgu) için ayar satırları ve puanları.
pub fn items(q: &str) -> Vec<(i32, Item)> {
    if q.chars().count() < 3 {
        return Vec::new();
    }
    let exe = carlui_core::paths::sibling_exe("carlui-settings.exe").to_string_lossy().into_owned();
    with_rows(|rows| {
        let mut hits: Vec<(i32, &Row)> = rows.iter().map(|r| (score(&r.norm, q), r)).filter(|(s, _)| *s >= 500).collect();
        hits.sort_by_key(|h| std::cmp::Reverse(h.0));
        let mut seen = std::collections::HashSet::new();
        hits.into_iter()
            .filter(|(_, r)| seen.insert((r.page.clone(), r.norm.clone())))
            .take(MAX)
            .map(|(s, r)| {
                let place = if r.section.is_empty() || r.section == r.label { r.page_title.clone() } else { format!("{} › {}", r.page_title, r.section) };
                let sub = if r.label == r.page_title { carlui_core::t!("CarlUI ayarları", "CarlUI settings").to_string() } else { format!("{} · {place}", carlui_core::t!("CarlUI ayarları", "CarlUI settings")) };
                let label = r.label.replace('"', "'");
                let mut it = Item::new(r.label.clone(), sub, Icon::Glyph('\u{E713}'), Act::Run { exe: exe.clone(), args: format!("--jump {} \"{label}\"", r.page) }, "Ayar");
                it.key = format!("cset:{}:{}", r.page, r.norm);
                // Windows ayarlarıyla aynı düzeyde, biraz arkasında.
                (s - 40, it)
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_other_versions_and_user_rows() {
        let head = format!("{MAGIC}\t{}\t{}", env!("CARGO_PKG_VERSION"), lang());
        let text = format!("{head}\ndock\tDock\tGörünüm\tSimge boyutu\ntools\tAraçlar\tMetin\tcmd.exe\ntools\tAraçlar\tMetin\t;tarih");
        let rows = parse(&text).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "Simge boyutu");
        assert!(parse(&format!("{MAGIC}\t0.0.1\t{}\nx\ty\tz\tw", lang())).is_none());
    }

    #[test]
    fn about_rows_found_by_everyday_words() {
        // Güncelleme sayfasının üstü "CarlUI hakkında / sürümü / kahve" adlarıyla dizinde.
        for (label, q) in [("CarlUI hakkında", "carlui hakkinda"), ("CarlUI sürümü", "carlui surum"), ("Bana bir kahve ısmarla", "kahve"), ("About CarlUI", "about carlui")] {
            assert!(score(&norm(label), &norm(q)) >= 500, "{label} / {q}");
        }
    }
}
