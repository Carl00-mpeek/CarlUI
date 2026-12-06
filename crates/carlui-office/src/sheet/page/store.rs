//! Bu modül "yazdırma ayarları xlsx'ten okunsun, yalnız değişen öğeler geri
//! yazılsın" sorununu çözüyor. Öğelerin sırası şemada sabittir; yanlış sıra
//! Excel'in dosyayı bozuk saymasına yol açar.

use super::Setup;
use crate::xml::{self, escape, Node};

/// `margins` dizisinin sırası.
const MARGINS: [&str; 6] = ["left", "right", "top", "bottom", "header", "footer"];

/// Yazdırma öğeleri ve onlardan sonra gelebilecekler (CT_Worksheet sırası).
const ORDER: &[&str] = &[
    "printOptions", "pageMargins", "pageSetup", "headerFooter", "rowBreaks", "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags", "drawing", "legacyDrawing",
    "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts", "extLst",
];

fn on(v: Option<&str>) -> bool {
    matches!(v, Some("1" | "true"))
}

pub fn load(root: &Node, src: &str) -> Setup {
    let mut s = Setup::default();
    if let Some(m) = root.child("pageMargins") {
        for (i, k) in MARGINS.iter().enumerate() {
            if let Some(v) = m.attr(k).and_then(|v| v.parse::<f32>().ok()).filter(|v| (0.0..20.0).contains(v)) {
                s.margins[i] = v;
            }
        }
    }
    s.lines = root.child("printOptions").is_some_and(|o| on(o.attr("gridLines")));
    let fit = root.path(&["sheetPr", "pageSetUpPr"]).is_some_and(|p| on(p.attr("fitToPage")));
    let ps = root.child("pageSetup");
    let num = |k: &str| ps.and_then(|p| p.attr(k)).and_then(|v| v.parse::<u32>().ok());
    s.landscape = ps.is_some_and(|p| p.attr("orientation") == Some("landscape"));
    s.paper = num("paperSize").unwrap_or(9);
    s.scale = num("scale").unwrap_or(100).clamp(10, 400);
    s.fit = fit.then(|| (num("fitToWidth").unwrap_or(1), num("fitToHeight").unwrap_or(1)));
    if let Some(h) = root.child("headerFooter") {
        s.header = h.child("oddHeader").map(|x| x.text(src)).unwrap_or_default();
        s.footer = h.child("oddFooter").map(|x| x.text(src)).unwrap_or_default();
    }
    s
}

/// Değişen ayarları sayfa XML'ine yazar; değişmeyene dokunmaz.
pub fn save(src: &str, s: &Setup) -> Result<String, String> {
    let old = load(&xml::parse(src)?, src);
    let mut out = src.to_string();
    if old.lines != s.lines {
        out = set_attrs(&out, "printOptions", &[("gridLines", s.lines.then(|| "1".into())), ("gridLinesSet", None)])?;
    }
    if old.margins != s.margins {
        let v: Vec<(&str, Option<String>)> = MARGINS.iter().zip(s.margins).map(|(k, v)| (*k, Some(v.to_string()))).collect();
        out = set_attrs(&out, "pageMargins", &v)?;
    }
    if (old.landscape, old.paper, old.scale, old.fit) != (s.landscape, s.paper, s.scale, s.fit) {
        let fit = |v: Option<u32>| v.filter(|v| *v != 1).map(|v| v.to_string());
        let set = [
            ("paperSize", Some(s.paper.to_string())),
            ("scale", (s.scale != 100).then(|| s.scale.to_string())),
            ("fitToWidth", fit(s.fit.map(|f| f.0))),
            ("fitToHeight", fit(s.fit.map(|f| f.1))),
            ("orientation", Some(if s.landscape { "landscape" } else { "portrait" }.into())),
        ];
        out = set_attrs(&out, "pageSetup", &set)?;
        out = set_fit(&out, s.fit.is_some())?;
    }
    if (&old.header, &old.footer) != (&s.header, &s.footer) {
        out = set_marks(&out, s)?;
    }
    Ok(out)
}

/// Öğeyi yenisiyle değiştirir; yoksa şemadaki yerine ekler.
fn put(src: &str, root: &Node, name: &str, new: String) -> String {
    let (a, b) = match root.child(name) {
        Some(o) => (o.start, o.end),
        None => {
            let from = ORDER.iter().position(|o| *o == name).map_or(0, |i| i + 1);
            let at = root.children.iter().find(|c| ORDER[from..].contains(&c.local())).map_or(root.inner.1, |c| c.start);
            (at, at)
        }
    };
    xml::splice(src, vec![(a, b, new)])
}

fn attr_list(attrs: &[(String, String)]) -> String {
    attrs.iter().map(|(k, v)| format!(" {k}=\"{}\"", escape(v))).collect()
}

/// Öğenin özniteliklerini değiştirir; `None` özniteliği kaldırır, öznitelik kalmazsa öğe silinir.
fn set_attrs(src: &str, name: &str, set: &[(&str, Option<String>)]) -> Result<String, String> {
    let root = xml::parse(src)?;
    let mut attrs = root.child(name).map(|o| o.attrs.clone()).unwrap_or_default();
    for (k, v) in set {
        match (attrs.iter().position(|(a, _)| a == k), v) {
            (Some(i), Some(v)) => attrs[i].1 = v.clone(),
            (Some(i), None) => {
                attrs.remove(i);
            }
            (None, Some(v)) => attrs.push((k.to_string(), v.clone())),
            (None, None) => {}
        }
    }
    let new = if attrs.is_empty() { String::new() } else { format!("<{name}{}/>", attr_list(&attrs)) };
    Ok(put(src, &root, name, new))
}

/// "Sayfaya sığdır" bayrağı ayrı yerde durur: `<sheetPr><pageSetUpPr fitToPage="1"/>`.
fn set_fit(src: &str, fit: bool) -> Result<String, String> {
    let root = xml::parse(src)?;
    let tag = "<pageSetUpPr fitToPage=\"1\"/>";
    let pr = root.child("sheetPr");
    let edit = match (pr, pr.and_then(|p| p.child("pageSetUpPr"))) {
        (_, Some(o)) => {
            let mut attrs = o.attrs.clone();
            attrs.retain(|(k, _)| k != "fitToPage");
            if fit {
                attrs.push(("fitToPage".into(), "1".into()));
            }
            (o.start, o.end, if attrs.is_empty() { String::new() } else { format!("<pageSetUpPr{}/>", attr_list(&attrs)) })
        }
        _ if !fit => return Ok(src.to_string()),
        (None, _) => (root.inner.0, root.inner.0, format!("<sheetPr>{tag}</sheetPr>")),
        (Some(p), _) if p.self_closing(src) => (p.start, p.end, format!("<sheetPr{}>{tag}</sheetPr>", attr_list(&p.attrs))),
        (Some(p), _) => (p.inner.1, p.inner.1, tag.to_string()),
    };
    Ok(xml::splice(src, vec![edit]))
}

/// Üst ve alt bilgi; çift / ilk sayfa için ayrı verilenler olduğu gibi kalır.
fn set_marks(src: &str, s: &Setup) -> Result<String, String> {
    let root = xml::parse(src)?;
    let h = root.child("headerFooter");
    let mut body = String::new();
    for (k, v) in [("oddHeader", &s.header), ("oddFooter", &s.footer)] {
        if !v.is_empty() {
            body.push_str(&format!("<{k}>{}</{k}>", escape(v)));
        }
    }
    if let Some(h) = h {
        for c in h.children.iter().filter(|c| !matches!(c.local(), "oddHeader" | "oddFooter")) {
            body.push_str(c.raw(src));
        }
    }
    let attrs = h.map(|h| attr_list(&h.attrs)).unwrap_or_default();
    let new = if body.is_empty() { String::new() } else { format!("<headerFooter{attrs}>{body}</headerFooter>") };
    Ok(put(src, &root, "headerFooter", new))
}
