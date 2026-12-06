//! Bu modül "değişen grafikleri xlsx'e yazalım; ötekilere dokunmayalım"
//! sorununu çözüyor.

use super::*;

const XDR_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
pub(super) const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CHART_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
const DRAWING_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing";
const CHART_CT: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const DRAWING_CT: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
pub(super) const RELS_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>";
const AFTER_DRAWING: [&str; 9] = ["legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts", "extLst"];

/// Grafikleri değişen sayfanın çizimini günceller.
pub fn save_sheet(z: &mut Zip, book: &Book, here: usize) -> Result<(), String> {
    let sh = &book.sheets[here];
    let src = z.read_str(&sh.part).ok_or("sayfa okunamadı")?;
    let root = xml::parse(&src)?;
    let dp = match drawing_of(z, &sh.part, &root) {
        Some((_, p)) if z.has(&p) => p,
        _ if sh.charts.is_empty() => return Ok(()),
        _ => {
            if root.child("drawing").is_some() {
                return Err("çizim parçası bulunamadı".into());
            }
            let dir = sh.part.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let dir = dir.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let dp = free_part(z, dir, "drawing");
            z.set(&dp, format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<xdr:wsDr xmlns:xdr=\"{XDR_NS}\" xmlns:a=\"{A_NS}\"></xdr:wsDr>").into_bytes());
            ct_add(z, &dp, DRAWING_CT)?;
            let id = add_rel(z, &sh.part, DRAWING_REL, &dp)?;
            let tag = format!("<drawing xmlns:r=\"{R_NS}\" r:id=\"{id}\"/>");
            let at = AFTER_DRAWING.iter().find_map(|n| root.child(n)).map(|n| n.start).unwrap_or(root.inner.1);
            z.set(&sh.part, xml::splice(&src, vec![(at, at, tag)]).into_bytes());
            dp
        }
    };
    let dsrc = z.read_str(&dp).ok_or("çizim okunamadı")?;
    let droot = xml::parse(&dsrc)?;
    let drels = xlsx::rels(z, &dp);
    let mut edits = Vec::new();
    let mut kept = HashSet::new();
    let mut ids = Vec::new();
    droot.find_all("cNvPr", &mut ids);
    let mut next_id = ids.iter().filter_map(|n| n.attr("id").and_then(|v| v.parse::<u32>().ok())).max().unwrap_or(1) + 1;
    let mut removed = Vec::new();
    for a in droot.children.iter().filter(|c| c.local() == "twoCellAnchor") {
        let Some(rid) = a.find("chart").and_then(|c| c.attr("r:id").or_else(|| c.attr("id"))) else { continue };
        let Some((_, cp)) = drels.get(rid) else { continue };
        let Some((kind, title, series)) = z.read_str(cp).and_then(|s| parse_chart(&s)) else { continue };
        match sh.charts.iter().find(|c| c.part.as_deref() == Some(cp.as_str())) {
            Some(ch) => {
                kept.insert(cp.clone());
                if ch.kind != kind || ch.title != title || ch.series != series {
                    z.set(cp, chart_xml(book, here, ch).into_bytes());
                }
                if let (Some(f), Some(t)) = (a.child("from"), a.child("to")) {
                    if anchor_of(Some(f), &dsrc) != Some(ch.from) || anchor_of(Some(t), &dsrc) != Some(ch.to) {
                        edits.push((f.start, f.end, anchor_xml(&f.name, &ch.from)));
                        edits.push((t.start, t.end, anchor_xml(&t.name, &ch.to)));
                    }
                }
            }
            None => {
                edits.push((a.start, a.end, String::new()));
                removed.push((rid.to_string(), cp.clone()));
            }
        }
    }
    let mut add = String::new();
    for ch in sh.charts.iter().filter(|c| c.part.as_ref().is_none_or(|p| !kept.contains(p))) {
        let cp = free_part(z, dp.rsplit_once('/').and_then(|(d, _)| d.rsplit_once('/')).map(|(d, _)| d).unwrap_or(""), "chart");
        z.set(&cp, chart_xml(book, here, ch).into_bytes());
        ct_add(z, &cp, CHART_CT)?;
        let rid = add_rel(z, &dp, CHART_REL, &cp)?;
        add.push_str(&format!(
            "<xdr:twoCellAnchor xmlns:xdr=\"{XDR_NS}\" xmlns:a=\"{A_NS}\" editAs=\"oneCell\">{}{}<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{next_id}\" name=\"{} {}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"{C_NS}\"><c:chart xmlns:c=\"{C_NS}\" xmlns:r=\"{R_NS}\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>",
            anchor_xml("xdr:from", &ch.from),
            anchor_xml("xdr:to", &ch.to),
            escape(t!("Grafik", "Chart")),
            next_id - 1
        ));
        next_id += 1;
    }
    if !add.is_empty() {
        if droot.self_closing(&dsrc) {
            edits.push((droot.start, droot.end, format!("{}{add}</{}>", droot.open_tag(&dsrc), droot.name)));
        } else {
            edits.push((droot.inner.1, droot.inner.1, add));
        }
    }
    z.set(&dp, xml::splice(&dsrc, edits).into_bytes());
    for (rid, cp) in removed {
        remove_rel(z, &dp, &rid);
        drop_part(z, &cp);
    }
    Ok(())
}
