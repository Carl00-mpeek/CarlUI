//! Bu modül "koşullu biçim kurallarını xlsx'ten okuyup yazalım" sorununu
//! çözüyor.

use super::*;

// ---------------------------------------------------------------- xlsx

fn argb(v: &str) -> Option<u32> {
    let v = v.trim();
    let v = if v.len() == 8 { &v[2..] } else { v };
    u32::from_str_radix(v, 16).ok()
}

/// styles.xml `<dxfs>` → biçimler (sırasıyla dxfId).
pub fn load_dxfs(root: &xml::Node) -> Vec<Fx> {
    let Some(d) = root.child("dxfs") else { return Vec::new() };
    d.children_named("dxf")
        .map(|x| {
            let font = x.child("font");
            let bold = font.and_then(|f| f.child("b")).is_some_and(|b| b.attr("val").is_none_or(|v| v != "0" && v != "false"));
            let color = font.and_then(|f| f.child("color")).and_then(|c| c.attr("rgb")).and_then(argb);
            let fill = x.child("fill").and_then(|f| f.child("patternFill")).and_then(|p| p.child("bgColor").or_else(|| p.child("fgColor"))).and_then(|c| c.attr("rgb")).and_then(argb);
            Fx { fill, color, bold }
        })
        .collect()
}

fn dxf_xml(fx: &Fx) -> String {
    let mut s = String::from("<dxf>");
    if fx.bold || fx.color.is_some() {
        s.push_str("<font>");
        if fx.bold {
            s.push_str("<b/>");
        }
        if let Some(c) = fx.color {
            s.push_str(&format!("<color rgb=\"FF{c:06X}\"/>"));
        }
        s.push_str("</font>");
    }
    if let Some(c) = fx.fill {
        s.push_str(&format!("<fill><patternFill><bgColor rgb=\"FF{c:06X}\"/></patternFill></fill>"));
    }
    s.push_str("</dxf>");
    s
}

fn num_of(f: Option<&xml::Node>, src: &str) -> Option<f64> {
    f?.text(src).trim().parse().ok()
}

/// Sayfa XML'indeki `<conditionalFormatting>` öğeleri → kurallar.
pub fn load(root: &xml::Node, src: &str, dxfs: &[Fx]) -> Vec<Rule> {
    let mut out: Vec<(i64, Rule)> = Vec::new();
    for cf in root.children_named("conditionalFormatting") {
        let areas = parse_sqref(cf.attr("sqref").unwrap_or(""));
        if areas.is_empty() {
            continue;
        }
        for r in cf.children_named("cfRule") {
            let prio: i64 = r.attr("priority").and_then(|p| p.parse().ok()).unwrap_or(i64::MAX);
            let fx = r.attr("dxfId").and_then(|d| d.parse::<usize>().ok()).and_then(|d| dxfs.get(d).copied()).unwrap_or_default();
            let forms: Vec<&xml::Node> = r.children_named("formula").collect();
            let flag = |n: &str| r.attr(n).is_some_and(|v| v == "1" || v == "true");
            let known = r.attr("dxfId").is_some() && r.child("extLst").is_none() && !flag("stopIfTrue");
            let kind = match r.attr("type").unwrap_or("") {
                "cellIs" if known => {
                    let a = num_of(forms.first().copied(), src);
                    let b = num_of(forms.get(1).copied(), src);
                    match (r.attr("operator").unwrap_or(""), a, b) {
                        ("greaterThan", Some(a), _) => Some(Kind::Gt(a)),
                        ("lessThan", Some(a), _) => Some(Kind::Lt(a)),
                        ("equal", Some(a), _) => Some(Kind::Eq(a)),
                        ("between", Some(a), Some(b)) => Some(Kind::Between(a, b)),
                        _ => None,
                    }
                }
                "containsText" if known && r.attr("operator") == Some("containsText") => r.attr("text").map(|t| Kind::Text(t.to_string())),
                "duplicateValues" if known => Some(Kind::Dup(false)),
                "uniqueValues" if known => Some(Kind::Dup(true)),
                "top10" if known => r.attr("rank").and_then(|n| n.parse().ok()).map(|n| Kind::Top { n, bottom: flag("bottom"), percent: flag("percent") }),
                "aboveAverage" if known && r.attr("stdDev").is_none() && !flag("equalAverage") => Some(Kind::Avg { below: r.attr("aboveAverage").is_some_and(|v| v == "0" || v == "false") }),
                "colorScale" => r.child("colorScale").and_then(|s| {
                    let vo: Vec<(&str, Option<&str>)> = s.children_named("cfvo").map(|v| (v.attr("type").unwrap_or(""), v.attr("val"))).collect();
                    let cols: Vec<u32> = s.children_named("color").filter_map(|c| c.attr("rgb").and_then(argb)).collect();
                    let ok = matches!(vo.as_slice(), [("min", _), ("max", _)] | [("min", _), ("percentile", Some("50")), ("max", _)]);
                    (ok && cols.len() == vo.len() && r.child("extLst").is_none()).then_some(Kind::Scale(cols))
                }),
                "dataBar" => r.child("dataBar").and_then(|s| {
                    let vo: Vec<&str> = s.children_named("cfvo").map(|v| v.attr("type").unwrap_or("")).collect();
                    let col = s.child("color").and_then(|c| c.attr("rgb")).and_then(argb)?;
                    (vo == ["min", "max"] && r.child("extLst").is_none()).then_some(Kind::Bar(col))
                }),
                _ => None,
            };
            let kind = kind.unwrap_or_else(|| Kind::Raw(r.raw(src).to_string()));
            out.push((prio, Rule { areas: areas.clone(), kind, fx }));
        }
    }
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

fn set_priority(raw: &str, p: usize) -> String {
    let Some(i) = raw.find("priority=\"") else { return raw.to_string() };
    let s = i + "priority=\"".len();
    let Some(e) = raw[s..].find('"') else { return raw.to_string() };
    format!("{}{p}{}", &raw[..s], &raw[s + e..])
}

fn rule_xml(rule: &Rule, prio: usize, dxf: Option<usize>) -> String {
    let d = dxf.map(|d| format!(" dxfId=\"{d}\"")).unwrap_or_default();
    let n = |x: f64| format!("{x}");
    let cell_is = |op: &str, f: String| format!("<cfRule type=\"cellIs\"{d} priority=\"{prio}\" operator=\"{op}\">{f}</cfRule>");
    let form = |x: f64| format!("<formula>{}</formula>", n(x));
    match &rule.kind {
        Kind::Gt(x) => cell_is("greaterThan", form(*x)),
        Kind::Lt(x) => cell_is("lessThan", form(*x)),
        Kind::Eq(x) => cell_is("equal", form(*x)),
        Kind::Between(a, b) => cell_is("between", form(*a) + &form(*b)),
        Kind::Text(t) => {
            let at = rule.areas.first().map(|(a, _)| cell_name(a.0, a.1)).unwrap_or_else(|| "A1".into());
            let q = t.replace('"', "\"\"");
            format!("<cfRule type=\"containsText\"{d} priority=\"{prio}\" operator=\"containsText\" text=\"{}\"><formula>{}</formula></cfRule>", escape(t), escape(&format!("NOT(ISERROR(SEARCH(\"{q}\",{at})))")))
        }
        Kind::Dup(u) => format!("<cfRule type=\"{}\"{d} priority=\"{prio}\"/>", if *u { "uniqueValues" } else { "duplicateValues" }),
        Kind::Top { n, bottom, percent } => {
            let mut a = format!(" rank=\"{n}\"");
            if *percent {
                a.push_str(" percent=\"1\"");
            }
            if *bottom {
                a.push_str(" bottom=\"1\"");
            }
            format!("<cfRule type=\"top10\"{d} priority=\"{prio}\"{a}/>")
        }
        Kind::Avg { below } => format!("<cfRule type=\"aboveAverage\"{d} priority=\"{prio}\"{}/>", if *below { " aboveAverage=\"0\"" } else { "" }),
        Kind::Scale(cols) => {
            let vo = if cols.len() == 3 { "<cfvo type=\"min\"/><cfvo type=\"percentile\" val=\"50\"/><cfvo type=\"max\"/>" } else { "<cfvo type=\"min\"/><cfvo type=\"max\"/>" };
            let cs: String = cols.iter().map(|c| format!("<color rgb=\"FF{c:06X}\"/>")).collect();
            format!("<cfRule type=\"colorScale\" priority=\"{prio}\"><colorScale>{vo}{cs}</colorScale></cfRule>")
        }
        Kind::Bar(c) => format!("<cfRule type=\"dataBar\" priority=\"{prio}\"><dataBar><cfvo type=\"min\"/><cfvo type=\"max\"/><color rgb=\"FF{c:06X}\"/></dataBar></cfRule>"),
        Kind::Raw(x) => set_priority(x, prio),
    }
}

/// Kurallara gereken biçimleri styles.xml'e ekler; her kuralın dxfId'si döner
/// (`book` içindeki tüm kirli sayfalar için, sayfa sırasıyla).
pub fn add_dxfs(src: &str, book: &Book) -> Result<(String, Vec<Vec<Option<usize>>>), String> {
    let root = xml::parse(src)?;
    let mut all = load_dxfs(&root);
    let base = all.len();
    let mut ids = Vec::new();
    for sh in &book.sheets {
        let mut v = Vec::new();
        for rule in &sh.cf {
            v.push(rule.uses_fx().then(|| {
                all.iter().position(|f| *f == rule.fx).unwrap_or_else(|| {
                    all.push(rule.fx);
                    all.len() - 1
                })
            }));
        }
        ids.push(v);
    }
    if all.len() == base {
        return Ok((src.to_string(), ids));
    }
    let new: String = all[base..].iter().map(dxf_xml).collect();
    let edit = match root.child("dxfs") {
        Some(d) => (d.start, d.end, format!("<dxfs count=\"{}\">{}{new}</dxfs>", all.len(), &src[d.inner.0..d.inner.1])),
        None => {
            let at = ["cellStyles", "cellXfs"].iter().find_map(|n| root.child(n)).map(|n| n.end).ok_or("cellXfs yok")?;
            (at, at, format!("<dxfs count=\"{}\">{new}</dxfs>", all.len()))
        }
    };
    Ok((xml::splice(src, vec![edit]), ids))
}

/// `<worksheet>` içinde `conditionalFormatting`ten sonra gelebilecek öğeler.
const AFTER: &[&str] = &["dataValidations", "hyperlinks", "printOptions", "pageMargins", "pageSetup", "headerFooter", "rowBreaks", "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags", "drawing", "legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts", "extLst"];

/// Sayfa XML'i için düzenlemeler: eski kuralları kaldırıp yenilerini yazar.
pub fn sheet_edits(root: &xml::Node, rules: &[Rule], ids: &[Option<usize>]) -> Vec<(usize, usize, String)> {
    let mut out = String::new();
    // Aynı aralığı paylaşan ardışık kurallar tek öğede.
    let mut i = 0;
    while i < rules.len() {
        let sq = sqref(&rules[i].areas);
        let mut body = String::new();
        let mut j = i;
        while j < rules.len() && rules[j].areas == rules[i].areas {
            body.push_str(&rule_xml(&rules[j], j + 1, ids.get(j).copied().flatten()));
            j += 1;
        }
        out.push_str(&format!("<conditionalFormatting sqref=\"{sq}\">{body}</conditionalFormatting>"));
        i = j;
    }
    let old: Vec<&xml::Node> = root.children_named("conditionalFormatting").collect();
    let mut edits = Vec::new();
    match old.first() {
        Some(first) => {
            edits.push((first.start, first.end, out));
            for o in &old[1..] {
                edits.push((o.start, o.end, String::new()));
            }
        }
        None => {
            if out.is_empty() {
                return edits;
            }
            let at = root.children.iter().find(|c| AFTER.contains(&c.local())).map(|c| c.start).unwrap_or(root.inner.1);
            edits.push((at, at, out));
        }
    }
    edits
}
