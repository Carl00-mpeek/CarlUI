//! Bu modül "dosyada styles.xml yoksa biçim yazabilmek için boş bir tane ekleyelim" sorununu
//! çözüyor. Parça isteğe bağlıdır; bazı programlar hiç yazmaz.

use super::*;

const TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";

/// Kitabın stil parçasının yolu; yoksa boş iskeleti ekler.
pub(super) fn styles_part(z: &mut Zip, wb_part: &str) -> Result<String, String> {
    let old = rels(z, wb_part).into_values().find(|(t, _)| t.ends_with("/styles")).map(|(_, p)| p);
    if let Some(p) = &old {
        if z.has(p) {
            return Ok(p.clone());
        }
    }
    let path = old.clone().unwrap_or_else(|| match wb_part.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/styles.xml"),
        None => "styles.xml".into(),
    });
    let blank = skeleton().read_str("xl/styles.xml").ok_or("boş stil yok")?;
    z.set(&path, blank.into_bytes());
    if old.is_none() {
        crate::sheet::chart::add_rel(z, wb_part, TYPE, &path)?;
    }
    let ct = z.read_str("[Content_Types].xml").ok_or("içerik türleri yok")?;
    if !ct.contains(&format!("PartName=\"/{path}\"")) {
        crate::sheet::chart::ct_add(z, &path, CT)?;
    }
    Ok(path)
}
