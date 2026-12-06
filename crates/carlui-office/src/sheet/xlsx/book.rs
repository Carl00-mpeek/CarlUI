//! Bu modül "workbook.xml'i sayfa listesiyle uyumlu tutalım: yeni, silinen, adı değişen sayfalar" sorununu
//! çözüyor.

use super::*;

const WS_TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
const WS_CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";

/// Boş (Excel'in açabileceği en küçük) çalışma kitabı iskeleti.
pub(super) fn skeleton() -> Zip {
    let mut z = Zip::new();
    z.set(
        "[Content_Types].xml",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/></Types>".to_vec(),
    );
    z.set(
        "_rels/.rels",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>".to_vec(),
    );
    z.set(
        "xl/workbook.xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<workbook xmlns=\"{MAIN_NS}\" xmlns:r=\"{REL_NS}\"><workbookPr/><bookViews><workbookView/></bookViews><sheets></sheets><calcPr calcId=\"191029\"/></workbook>").into_bytes(),
    );
    z.set(
        "xl/_rels/workbook.xml.rels",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>".to_vec(),
    );
    z.set(
        "xl/styles.xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<styleSheet xmlns=\"{MAIN_NS}\"><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>").into_bytes(),
    );
    z
}

/// Yazı tipi öğesinin çocuk sırası (CT_Font).
pub(super) fn remove_calc_chain(z: &mut Zip, wb_part: &str) {
    let chain: Vec<String> = z.names().filter(|n| n.ends_with("calcChain.xml")).map(String::from).collect();
    if chain.is_empty() {
        return;
    }
    for c in &chain {
        z.remove(c);
    }
    if let Some(ct) = z.read_str("[Content_Types].xml") {
        if let Ok(root) = xml::parse(&ct) {
            let edits: Vec<_> = root.children.iter().filter(|c| c.attr("PartName").is_some_and(|p| p.ends_with("calcChain.xml"))).map(|c| (c.start, c.end, String::new())).collect();
            z.set("[Content_Types].xml", xml::splice(&ct, edits).into_bytes());
        }
    }
    let rp = zip::rels_path(wb_part);
    if let Some(r) = z.read_str(&rp) {
        if let Ok(root) = xml::parse(&r) {
            let edits: Vec<_> = root.children.iter().filter(|c| c.attr("Target").is_some_and(|p| p.ends_with("calcChain.xml"))).map(|c| (c.start, c.end, String::new())).collect();
            z.set(&rp, xml::splice(&r, edits).into_bytes());
        }
    }
}

pub(super) fn set_full_calc(src: &str) -> Result<String, String> {
    let root = xml::parse(src)?;
    if let Some(c) = root.child("calcPr") {
        if c.attr("fullCalcOnLoad").is_some() {
            return Ok(src.to_string());
        }
        let open = c.open_tag(src);
        let self_closing = c.self_closing(src);
        let body = open.trim_end_matches('>');
        let new = if self_closing { format!("{body} fullCalcOnLoad=\"1\"/>") } else { format!("{body} fullCalcOnLoad=\"1\">") };
        let end = if self_closing { c.end } else { c.inner.0 };
        return Ok(xml::splice(src, vec![(c.start, end, new)]));
    }
    let after = ["definedNames", "externalReferences", "functionGroups", "sheets"].iter().find_map(|n| root.child(n)).map(|n| n.end).ok_or("sheets yok")?;
    Ok(xml::splice(src, vec![(after, after, "<calcPr fullCalcOnLoad=\"1\"/>".into())]))
}

/// Yeni sayfaları çalışma kitabına bağlar (workbook.xml, ilişkiler, içerik türleri).
pub(super) fn add_new_sheets(z: &mut Zip, wb_part: &str, book: &mut Book) -> Result<(), String> {
    let news: Vec<usize> = (0..book.sheets.len()).filter(|i| book.sheets[*i].part.is_empty()).collect();
    if news.is_empty() {
        return Ok(());
    }
    let rp = zip::rels_path(wb_part);
    let rels_src = z.read_str(&rp).unwrap_or_else(|| "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".into());
    let wb = z.read_str(wb_part).ok_or("workbook.xml yok")?;
    let ct = z.read_str("[Content_Types].xml").ok_or("içerik türleri yok")?;
    let wroot = xml::parse(&wb)?;
    let sheets = wroot.child("sheets").ok_or("sheets yok")?;
    let mut max_id = sheets.children_named("sheet").filter_map(|s| s.attr("sheetId").and_then(|x| x.parse::<u32>().ok())).max().unwrap_or(0);
    let mut rid = 1u32;
    let mut rel_add = String::new();
    let mut sheet_add = String::new();
    let mut ct_add = String::new();
    let dir = wb_part.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut n = 1;
    for i in news {
        while rels_src.contains(&format!("Id=\"rId{rid}\"")) || rel_add.contains(&format!("Id=\"rId{rid}\"")) {
            rid += 1;
        }
        while z.has(&format!("{dir}/worksheets/sheet{n}.xml")) {
            n += 1;
        }
        let path = if dir.is_empty() { format!("worksheets/sheet{n}.xml") } else { format!("{dir}/worksheets/sheet{n}.xml") };
        z.set(&path, new_sheet_xml(&book.sheets[i]).into_bytes());
        book.sheets[i].part = path.clone();
        max_id += 1;
        rel_add.push_str(&format!("<Relationship Id=\"rId{rid}\" Type=\"{WS_TYPE}\" Target=\"worksheets/sheet{n}.xml\"/>"));
        sheet_add.push_str(&format!("<sheet name=\"{}\" sheetId=\"{max_id}\" r:id=\"rId{rid}\"/>", escape(&book.sheets[i].name)));
        ct_add.push_str(&format!("<Override PartName=\"/{path}\" ContentType=\"{WS_CT}\"/>"));
        rid += 1;
        n += 1;
    }
    let rroot = xml::parse(&rels_src)?;
    z.set(&rp, xml::splice(&rels_src, vec![(rroot.inner.1, rroot.inner.1, rel_add)]).into_bytes());
    let wb2 = if sheets.self_closing(&wb) {
        xml::splice(&wb, vec![(sheets.start, sheets.end, format!("<sheets>{sheet_add}</sheets>"))])
    } else {
        xml::splice(&wb, vec![(sheets.inner.1, sheets.inner.1, sheet_add)])
    };
    z.set(wb_part, wb2.into_bytes());
    let croot = xml::parse(&ct)?;
    z.set("[Content_Types].xml", xml::splice(&ct, vec![(croot.inner.1, croot.inner.1, ct_add)]).into_bytes());
    Ok(())
}

/// Etiket metninde ` key="…"` özniteliğini değiştirir (`None`: kaldırır).
fn with_attr(tag: &str, key: &str, val: Option<&str>) -> String {
    let pat = format!(" {key}=\"");
    if let Some(i) = tag.find(&pat) {
        if let Some(j) = tag[i + pat.len()..].find('"') {
            let end = i + pat.len() + j + 1;
            return match val {
                Some(v) => format!("{}{pat}{v}\"{}", &tag[..i], &tag[end..]),
                None => format!("{}{}", &tag[..i], &tag[end..]),
            };
        }
    }
    match val {
        Some(v) => {
            let at = if tag.ends_with("/>") { tag.len() - 2 } else { tag.len() - 1 };
            format!("{}{pat}{v}\"{}", tag[..at].trim_end(), &tag[at..])
        }
        None => tag.to_string(),
    }
}

/// Uygulamada silinen ya da yeniden adlandırılan sayfaları workbook.xml'e,
/// ilişkilere ve içerik türlerine işler (adlandırılmış aralıklar dahil).
pub(super) fn sync_sheets(z: &mut Zip, wb_part: &str, book: &Book) -> Result<(), String> {
    let wb = z.read_str(wb_part).ok_or("workbook.xml yok")?;
    let root = xml::parse(&wb)?;
    let Some(sheets) = root.child("sheets") else { return Ok(()) };
    let rel = rels(z, wb_part);
    let mut edits = Vec::new();
    let mut gone_pos = Vec::new();
    let mut gone = Vec::new();
    let mut renamed: Vec<(String, String)> = Vec::new();
    for (pos, s) in sheets.children_named("sheet").enumerate() {
        let Some(id) = s.attr("r:id").or_else(|| s.attr("id")) else { continue };
        let Some((ty, part)) = rel.get(id) else { continue };
        if !ty.ends_with("/worksheet") {
            continue;
        }
        let old = s.attr("name").unwrap_or("").to_string();
        match book.sheets.iter().find(|x| &x.part == part) {
            None => {
                edits.push((s.start, s.end, String::new()));
                gone_pos.push(pos);
                gone.push((id.to_string(), part.clone(), old));
            }
            Some(x) if x.name != old => {
                edits.push((s.start, s.end, with_attr(s.raw(&wb), "name", Some(&escape(&x.name)))));
                renamed.push((old, x.name.clone()));
            }
            Some(_) => {}
        }
    }
    if edits.is_empty() {
        return Ok(());
    }
    let quoted = |n: &str| if n.chars().all(|c| c.is_alphanumeric() || c == '_') { n.to_string() } else { format!("'{}'", n.replace('\'', "''")) };
    if let Some(names) = root.child("definedNames") {
        for d in names.children_named("definedName") {
            let text = d.text(&wb);
            let refs_gone = gone.iter().any(|(_, _, n)| text.contains(&format!("{}!", quoted(n))));
            let local = d.attr("localSheetId").and_then(|v| v.parse::<usize>().ok());
            if refs_gone || local.is_some_and(|l| gone_pos.contains(&l)) {
                edits.push((d.start, d.end, String::new()));
                continue;
            }
            let mut t2 = text.clone();
            for (o, n) in &renamed {
                t2 = t2.replace(&format!("{}!", quoted(o)), &format!("{}!", quoted(n)));
            }
            let shift = local.map(|l| gone_pos.iter().filter(|g| **g < l).count()).unwrap_or(0);
            if t2 != text || shift > 0 {
                let mut open = d.open_tag(&wb);
                if let Some(l) = local {
                    open = with_attr(&open, "localSheetId", Some(&(l - shift).to_string()));
                }
                edits.push((d.start, d.end, format!("{open}{}</{}>", escape(&t2), d.name)));
            }
        }
    }
    if !gone.is_empty() {
        // Etkin sekme silinmiş olabilir: ilk sayfaya dön.
        if let Some(v) = root.child("bookViews").and_then(|b| b.child("workbookView")) {
            let open = v.raw(&wb);
            if v.self_closing(&wb) {
                edits.push((v.start, v.end, with_attr(&with_attr(open, "activeTab", None), "firstSheet", None)));
            } else {
                let o = v.open_tag(&wb);
                edits.push((v.start, v.inner.0, with_attr(&with_attr(&o, "activeTab", None), "firstSheet", None)));
            }
        }
        let rp = zip::rels_path(wb_part);
        if let Some(rs) = z.read_str(&rp) {
            let rr = xml::parse(&rs)?;
            let cut: Vec<_> = rr.children.iter().filter(|c| c.attr("Id").is_some_and(|id| gone.iter().any(|g| g.0 == id))).map(|c| (c.start, c.end, String::new())).collect();
            z.set(&rp, xml::splice(&rs, cut).into_bytes());
        }
        if let Some(ct) = z.read_str("[Content_Types].xml") {
            let cr = xml::parse(&ct)?;
            let cut: Vec<_> = cr.children.iter().filter(|c| c.attr("PartName").is_some_and(|p| gone.iter().any(|g| p.trim_start_matches('/') == g.1))).map(|c| (c.start, c.end, String::new())).collect();
            z.set("[Content_Types].xml", xml::splice(&ct, cut).into_bytes());
        }
        for (_, part, _) in &gone {
            z.remove(part);
            z.remove(&zip::rels_path(part));
        }
    }
    z.set(wb_part, xml::splice(&wb, edits).into_bytes());
    Ok(())
}

/// Dosyadaki sayfa sırası → kitaptaki sayfa (gösterilmeyenler None).
pub(super) fn sheet_positions(root: &xml::Node, rel: &HashMap<String, (String, String)>, book: &Book) -> Vec<Option<usize>> {
    let Some(list) = root.child("sheets") else { return Vec::new() };
    list.children_named("sheet")
        .map(|s| {
            let (_, part) = s.attr("r:id").or_else(|| s.attr("id")).and_then(|id| rel.get(id))?;
            book.sheets.iter().position(|x| &x.part == part)
        })
        .collect()
}
