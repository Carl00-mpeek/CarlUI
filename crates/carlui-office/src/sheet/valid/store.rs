//! Bu modül "doğrulama kurallarını xlsx'ten okuyup yazalım" sorununu
//! çözüyor.

use super::*;

// ---------------------------------------------------------------- xlsx

pub(super) fn attrs(n: &xml::Node) -> Vec<(String, String)> {
    n.attrs.iter().filter(|(k, _)| k != "sqref" && !k.contains(':')).cloned().collect()
}

/// Uzantı listesindeki (başka sayfaya başvuran kurallar için Excel'in yazdığı) bölümler.
fn ext_nodes(root: &xml::Node) -> Vec<&xml::Node> {
    root.child("extLst").map(|l| l.children_named("ext").filter(|e| e.child("dataValidations").is_some()).collect()).unwrap_or_default()
}

pub fn load(root: &xml::Node, src: &str) -> Vec<Rule> {
    let mut out = Vec::new();
    for n in root.child("dataValidations").into_iter().flat_map(|d| d.children_named("dataValidation")) {
        let f = |name: &str| n.child(name).map(|x| x.text(src).trim().to_string()).unwrap_or_default();
        out.push(Rule { areas: cf::parse_sqref(n.attr("sqref").unwrap_or("")), attrs: attrs(n), f1: f("formula1"), f2: f("formula2") });
    }
    for n in ext_nodes(root).into_iter().filter_map(|e| e.child("dataValidations")).flat_map(|d| d.children_named("dataValidation")) {
        let f = |name: &str| n.child(name).and_then(|x| x.child("f")).map(|x| x.text(src).trim().to_string()).unwrap_or_default();
        let sq = n.child("sqref").map(|x| x.text(src).to_string()).unwrap_or_default();
        out.push(Rule { areas: cf::parse_sqref(&sq), attrs: attrs(n), f1: f("formula1"), f2: f("formula2") });
    }
    out.retain(|r| !r.areas.is_empty());
    out
}

fn attr_text(s: &str) -> String {
    escape(s).replace('\r', "&#13;").replace('\n', "&#10;").replace('\t', "&#9;")
}

fn rule_xml(r: &Rule) -> String {
    let mut s = String::from("<dataValidation");
    for (k, v) in &r.attrs {
        s.push_str(&format!(" {k}=\"{}\"", attr_text(v)));
    }
    s.push_str(&format!(" sqref=\"{}\">", cf::sqref(&r.areas)));
    for (name, f) in [("formula1", &r.f1), ("formula2", &r.f2)] {
        if !f.is_empty() {
            s.push_str(&format!("<{name}>{}</{name}>", escape(f)));
        }
    }
    s.push_str("</dataValidation>");
    s
}

/// `<worksheet>` içinde `dataValidations`tan sonra gelebilecek öğeler.
const AFTER: &[&str] = &[
    "hyperlinks", "printOptions", "pageMargins", "pageSetup", "headerFooter", "rowBreaks", "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags",
    "drawing", "legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts", "extLst",
];

/// Sayfa XML'i için düzenlemeler: eski kurallar gider, hepsi tek listede yazılır.
pub fn sheet_edits(root: &xml::Node, rules: &[Rule]) -> Vec<(usize, usize, String)> {
    let old = root.child("dataValidations");
    let new = if rules.is_empty() {
        String::new()
    } else {
        let keep: String = old
            .map(|o| o.attrs.iter().filter(|(k, _)| k != "count" && !k.contains(':')).map(|(k, v)| format!(" {k}=\"{}\"", attr_text(v))).collect())
            .unwrap_or_default();
        format!("<dataValidations{keep} count=\"{}\">{}</dataValidations>", rules.len(), rules.iter().map(rule_xml).collect::<String>())
    };
    let mut edits = Vec::new();
    match old {
        Some(o) => edits.push((o.start, o.end, new)),
        None if !new.is_empty() => {
            let at = root.children.iter().find(|c| AFTER.contains(&c.local())).map_or(root.inner.1, |c| c.start);
            edits.push((at, at, new));
        }
        None => {}
    }
    let ext = ext_nodes(root);
    if let Some(l) = root.child("extLst").filter(|_| !ext.is_empty()) {
        if ext.len() == l.children_named("ext").count() {
            edits.push((l.start, l.end, String::new()));
        } else {
            edits.extend(ext.iter().map(|e| (e.start, e.end, String::new())));
        }
    }
    edits
}
