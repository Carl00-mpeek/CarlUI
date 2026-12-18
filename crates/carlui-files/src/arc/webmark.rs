//! Bağlantı denetimi ve Web işareti (Zone.Identifier) aktarımı.

use super::*;

pub(super) fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & ATTR_REPARSE != 0)
}

/// `out` ile `dest` arasındaki klasörlerden biri bağlantı mı (bağlantının
/// içinden yazmak dosyayı hedefin dışına çıkarır).
pub(super) fn through_link(dest: &Path, out: &Path) -> bool {
    let mut p = out.parent();
    while let Some(d) = p {
        if d == dest || !d.starts_with(dest) {
            break;
        }
        if is_link(d) {
            return true;
        }
        p = d.parent();
    }
    false
}

pub(super) fn ads(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    PathBuf::from(s)
}

/// Arşivin Web işareti (internetten indiyse).
pub fn zone(archive: &Path) -> Option<Vec<u8>> {
    std::fs::read(ads(archive)).ok().filter(|z| !z.is_empty())
}

pub(super) fn mark(file: &Path, zone: Option<&[u8]>) {
    if let Some(z) = zone {
        let _ = std::fs::write(ads(file), z);
    }
}

/// Çıkarılmış ağacı denetler: bağlantıları siler, dosyalara Web işaretini
/// koyar. Kaldırılan öğeler rapora yazılır.
pub(super) fn sanitize(root: &Path, zone: Option<&[u8]>, rep: &mut Report) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            let attr = m.file_attributes();
            let name = e.file_name().to_string_lossy().into_owned();
            let bad_name = !safe_part(&name);
            if attr & ATTR_REPARSE != 0 || bad_name {
                // Bağlantının kendisi silinir, gösterdiği yer değil.
                let r = if attr & 0x10 != 0 { std::fs::remove_dir(&p) } else { std::fs::remove_file(&p) };
                let why = if bad_name { t!("güvensiz ad, çıkarılmadı", "unsafe name, not extracted") } else { t!("bağlantı (symlink), güvenlik için çıkarılmadı", "link (symlink), not extracted for safety") };
                if r.is_err() && bad_name && attr & 0x10 != 0 {
                    let _ = std::fs::remove_dir_all(&p);
                }
                rep.fail(&p, why);
                continue;
            }
            if attr & 0x10 != 0 {
                stack.push(p);
            } else {
                mark(&p, zone);
            }
        }
    }
}
