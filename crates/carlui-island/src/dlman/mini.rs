//! İndirme sürerken ada saatini gösterir; yanında küçük bir indirme simgesi
//! ve çevresinde ilerleme halkası durur. Simgeye basınca ada aşağı açılıp
//! indirmeleri büyük gösterir. Bu dosya ikisine gereken özeti hazırlar.

use super::*;

/// Adadaki indirme simgesi ve açılan panel için özet.
#[derive(Clone, Debug, Default)]
pub struct Mini {
    /// Toplam oran; boyutu bilinmeyen bir indirme varsa `None` (halka çizilmez).
    pub frac: Option<f32>,
    /// Bütün kendi indirmelerimiz duraklatılmış.
    pub paused: bool,
    /// Ayarlara göre kısa durum ("ubuntu…iso · %12 · 48 MB/sn").
    pub text: String,
    /// Düğmeleriyle gösterilen kendi indirmelerimiz.
    pub rows: Vec<DlRow>,
}

/// Bir indirme sürüyorsa özeti; yoksa `None`.
pub fn mini(c: &carlui_core::config::DownloadConfig) -> Option<Mini> {
    let a = gather(c);
    let text = pill(c)?;
    let total: u64 = a.iter().map(|d| d.2).sum();
    let got: u64 = a.iter().map(|d| d.1).sum();
    let known = total > 0 && a.iter().all(|d| d.2 > 0);
    let rows = rows();
    let paused = !rows.is_empty() && rows.len() == a.len() && rows.iter().all(|r| r.paused);
    let text = text.trim_start_matches(['↓', '⏸', ' ']).to_string();
    Some(Mini { frac: known.then(|| frac(got, total)), paused, text, rows })
}

pub(super) fn frac(got: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    (got as f64 / total as f64).clamp(0.0, 1.0) as f32
}
