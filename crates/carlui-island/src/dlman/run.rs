//! Bir indirmenin iş parçacığı: dosyayı tanı, nereye ineceğine karar ver,
//! `carlui-dl` ile indir, bitince asıl adını ver.

use super::*;
use carlui_dl::{names, End};

/// İptal edilen / duraklatılan işin iç işareti (kullanıcıya gösterilmez).
pub(super) const CANCEL: &str = "cancelled";
pub(super) const PAUSE: &str = "paused";

/// Ayarlardan, başlatma anında okunan seçenekler.
#[derive(Clone, Copy)]
pub(super) struct Opts {
    pub conns: usize,
    pub sort: bool,
}

pub(super) fn run(job: &Job, o: Opts) -> std::result::Result<(), String> {
    let info = carlui_dl::probe(&job.url, &job.headers).map_err(|e| e.text())?;
    job.ctl.total.store(info.total, Ordering::Relaxed);
    let dest = match job.target() {
        Some(p) => p,
        None => {
            let dest = choose(job, info.name.clone(), o)?;
            if let Ok(mut t) = job.target.lock() {
                *t = Some(dest.clone());
            }
            dest
        }
    };
    let part = names::part_of(&dest);
    match carlui_dl::fetch(&info, &part, o.conns, &job.ctl) {
        End::Done => {
            // İnerken aynı adla başka dosya oluştuysa üstüne yazılmaz.
            let dest = if dest.exists() { names::unique(dest.parent().unwrap_or(&dest), &job.name()) } else { dest };
            std::fs::rename(&part, &dest).map_err(|e| format!("{}: {e}", t!("yeniden adlandırılamadı", "rename failed")))?;
            super::early::settle(job, dest);
            Ok(())
        }
        End::Paused => Err(PAUSE.into()),
        End::Cancelled => Err(CANCEL.into()),
        End::Failed(e) => Err(e),
    }
}

/// İlk başlatmada asıl yol: "Farklı kaydet" seçimi, yoksa tür klasöründe
/// çakışmayan ad.
fn choose(job: &Job, served: Option<String>, o: Opts) -> std::result::Result<PathBuf, String> {
    if let Some(p) = &job.dest {
        return Ok(p.clone());
    }
    let name = served.unwrap_or_else(|| job.name());
    let dir = folder_for(&name, o.sort).ok_or(t!("İndirilenler klasörü bulunamadı", "Downloads folder not found"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", t!("klasör oluşturulamadı", "could not create the folder")))?;
    let dest = names::unique(&dir, &name);
    if let Ok(mut g) = job.name.lock() {
        *g = dest.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(name);
    }
    Ok(dest)
}
