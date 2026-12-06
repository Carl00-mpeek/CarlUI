//! Bu modül "değişen sayfanın hücrelerini ve sütunlarını XML'e yazalım" sorununu
//! çözüyor.

use super::*;

// ---------------------------------------------------------------- kaydetme

fn num_str(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

fn cell_xml(r: u32, c: u32, cell: &Cell) -> String {
    let at = formula::cell_name(r, c);
    let s = if cell.s != 0 { format!(" s=\"{}\"", cell.s) } else { String::new() };
    if let Some(f) = &cell.f {
        let (t, v) = match &cell.v {
            Val::Num(n) => ("", num_str(*n)),
            Val::Str(x) => (" t=\"str\"", escape(x)),
            Val::Bool(b) => (" t=\"b\"", if *b { "1" } else { "0" }.to_string()),
            Val::Err(e) => (" t=\"e\"", escape(e)),
            Val::Empty => ("", String::new()),
        };
        let v = if v.is_empty() { String::new() } else { format!("<v>{v}</v>") };
        return format!("<c r=\"{at}\"{s}{t}><f>{}</f>{v}</c>", escape(&formula::to_file(f)));
    }
    match &cell.v {
        Val::Empty => format!("<c r=\"{at}\"{s}/>"),
        Val::Num(n) => format!("<c r=\"{at}\"{s}><v>{}</v></c>", num_str(*n)),
        Val::Str(x) => format!("<c r=\"{at}\"{s} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", escape(x)),
        Val::Bool(b) => format!("<c r=\"{at}\"{s} t=\"b\"><v>{}</v></c>", if *b { 1 } else { 0 }),
        Val::Err(e) => format!("<c r=\"{at}\"{s} t=\"e\"><v>{}</v></c>", escape(e)),
    }
}

fn sheet_data(sh: &Sheet) -> String {
    let mut rows: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for r in sh.rows.keys() {
        rows.entry(*r).or_default();
    }
    for ((r, c), cell) in &sh.cells {
        let x = match &cell.raw {
            Some(raw) if !sh.dirty.contains(&(*r, *c)) => raw.clone(),
            _ => cell_xml(*r, *c, cell),
        };
        rows.entry(*r).or_default().push(x);
    }
    let mut out = String::from("<sheetData>");
    for (r, cells) in rows {
        let open = sh.rows.get(&r).cloned().unwrap_or_else(|| format!("<row r=\"{}\">", r + 1));
        if cells.is_empty() {
            out.push_str(&format!("{}/>", open.trim_end_matches('>')));
        } else {
            out.push_str(&open);
            for c in cells {
                out.push_str(&c);
            }
            out.push_str("</row>");
        }
    }
    out.push_str("</sheetData>");
    out
}

fn dimension(sh: &Sheet) -> String {
    let (r, c) = sh.extent();
    if r == 0 {
        "A1".into()
    } else {
        format!("A1:{}", formula::cell_name(r - 1, c - 1))
    }
}

/// Sütun genişlikleri değiştiyse `<cols>` öğesini yeniden kurar. Özgün `<col>`
/// öğelerinin (stil, gizli gibi) öznitelikleri korunur; aralık, genişliği
/// değişen sütunlarda bölünür. Kapsanmayan yeni genişlikler sona eklenir.
fn cols_xml(old: Option<&xml::Node>, sh: &Sheet) -> String {
    let mut out: Vec<(u32, String)> = Vec::new();
    let mut covered = std::collections::HashSet::new();
    let w_of = |c: u32| sh.col_w.get(&c).copied();
    let fmt_w = |w: f32| format!("{}", (w * 100.0).round() / 100.0);
    if let Some(cols) = old {
        for c in cols.children_named("col") {
            let (Some(a), Some(b)) = (c.attr("min").and_then(|x| x.parse::<u32>().ok()), c.attr("max").and_then(|x| x.parse::<u32>().ok())) else { continue };
            let rest: String = c.attrs.iter().filter(|(k, _)| !matches!(k.as_str(), "min" | "max" | "width" | "customWidth")).map(|(k, v)| format!(" {k}=\"{}\"", escape(v))).collect();
            let (a, b) = (a.max(1) - 1, b.min(16384) - 1);
            let mut i = a;
            while i <= b {
                let w = w_of(i);
                let mut j = i;
                while j < b && w_of(j + 1) == w {
                    j += 1;
                }
                for k in i..=j {
                    covered.insert(k);
                }
                let width = match w {
                    Some(w) => format!(" width=\"{}\" customWidth=\"1\"", fmt_w(w)),
                    None => c.attr("width").map(|x| format!(" width=\"{x}\"")).unwrap_or_default(),
                };
                out.push((i, format!("<col min=\"{}\" max=\"{}\"{width}{rest}/>", i + 1, j + 1)));
                i = j + 1;
            }
        }
    }
    let mut extra: Vec<(u32, f32)> = sh.col_w.iter().filter(|(c, _)| !covered.contains(*c)).map(|(c, w)| (*c, *w)).collect();
    extra.sort_by_key(|e| e.0);
    for (c, w) in extra {
        out.push((c, format!("<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", c + 1, fmt_w(w))));
    }
    out.sort_by_key(|o| o.0);
    if out.is_empty() {
        return String::new();
    }
    format!("<cols>{}</cols>", out.into_iter().map(|o| o.1).collect::<String>())
}

pub(super) fn patch_sheet(src: &str, sh: &Sheet, dxf_ids: &[Option<usize>]) -> Result<String, String> {
    let root = xml::parse(src)?;
    let mut edits = Vec::new();
    if sh.cf_dirty {
        edits.extend(cf::sheet_edits(&root, &sh.cf, dxf_ids));
    }
    if sh.valid_dirty {
        edits.extend(crate::sheet::valid::sheet_edits(&root, &sh.valid));
    }
    match root.child("sheetData") {
        Some(d) => {
            if sh.cols_dirty {
                let cols = cols_xml(root.child("cols"), sh);
                match root.child("cols") {
                    Some(c) => edits.push((c.start, c.end, cols)),
                    None => edits.push((d.start, d.start, cols)),
                }
            }
            edits.push((d.start, d.end, sheet_data(sh)));
        }
        None => return Err("sheetData yok".into()),
    }
    if let Some(d) = root.child("dimension") {
        edits.push((d.start, d.end, format!("<dimension ref=\"{}\"/>", dimension(sh))));
    }
    Ok(xml::splice(src, edits))
}

pub(super) fn new_sheet_xml(sh: &Sheet) -> String {
    let mut cols = String::new();
    if !sh.col_w.is_empty() {
        let mut v: Vec<_> = sh.col_w.iter().collect();
        v.sort_by_key(|(c, _)| **c);
        cols.push_str("<cols>");
        for (c, w) in v {
            cols.push_str(&format!("<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", c + 1, w));
        }
        cols.push_str("</cols>");
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<worksheet xmlns=\"{MAIN_NS}\" xmlns:r=\"{REL_NS}\"><dimension ref=\"{}\"/><sheetViews><sheetView workbookViewId=\"0\"/></sheetViews><sheetFormatPr defaultRowHeight=\"15\"/>{cols}<sheetData/><pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/></worksheet>",
        dimension(sh)
    )
}
