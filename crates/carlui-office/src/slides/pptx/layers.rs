//! Bu modül "tema, ana slayt ve düzen katmanlarını okuyalım" sorununu
//! çözüyor.

use super::*;

pub(super) fn bg_of(csld: &Node, th: &Theme, r: &Rels) -> Bg {
    let Some(bg) = csld.child("bg") else { return Bg::None };
    if let Some(pr) = bg.child("bgPr") {
        if let Some(f) = pr.child("solidFill") {
            return fill_color(f, th).map(Bg::Solid).unwrap_or_default();
        }
        if let Some(g) = pr.child("gradFill") {
            return g.find("gs").and_then(|g| fill_color(g, th)).map(Bg::Solid).unwrap_or_default();
        }
        if let Some(id) = pr.find("blip").and_then(|b| b.attr("r:embed")) {
            if let Some((_, p)) = r.get(id) {
                return Bg::Image(p.clone());
            }
        }
    }
    if let Some(c) = bg.child("bgRef").and_then(|b| fill_color(b, th)) {
        return Bg::Solid(c);
    }
    Bg::None
}

fn load_theme(z: &Zip, path: &str) -> Theme {
    let mut th = Theme::default();
    let Some(src) = z.read_str(path) else { return th };
    let Ok(root) = xml::parse(&src) else { return th };
    if let Some(cs) = root.find("clrScheme") {
        for c in &cs.children {
            if let Some(col) = c.children.first().and_then(|x| color_el(x, &th)) {
                th.colors.insert(c.local().to_string(), col);
            }
        }
    }
    if let Some(fs) = root.find("fontScheme") {
        let f = |k: &str| fs.child(k).and_then(|m| m.child("latin")).and_then(|l| l.attr("typeface")).unwrap_or("Calibri").to_string();
        th.major = f("majorFont");
        th.minor = f("minorFont");
    } else {
        th.major = "Calibri".into();
        th.minor = "Calibri".into();
    }
    th
}

pub(super) fn load_master(z: &Zip, path: &str, dflt: &Levels) -> Option<(Master, Layer)> {
    let src = z.read_str(path)?;
    let root = xml::parse(&src).ok()?;
    let r = rels(z, path);
    let mut m = Master::default();
    if let Some((_, tp)) = r.values().find(|(t, _)| t.ends_with("/theme")) {
        m.theme = load_theme(z, tp);
    }
    if let Some(map) = root.child("clrMap") {
        for (k, v) in &map.attrs {
            if let Some(c) = m.theme.colors.get(v.as_str()).copied() {
                m.theme.colors.insert(k.clone(), c);
            }
        }
    }
    if let Some(ts) = root.child("txStyles") {
        if let Some(t) = ts.child("titleStyle") {
            m.title = lst_levels(t, &m.theme);
        }
        if let Some(t) = ts.child("bodyStyle") {
            m.body = lst_levels(t, &m.theme);
        }
        if let Some(t) = ts.child("otherStyle") {
            m.other = lst_levels(t, &m.theme);
        }
    }
    let csld = root.child("cSld")?;
    let mut layer = Layer { bg: bg_of(csld, &m.theme, &r), show_master: true, ..Default::default() };
    if let Some(tree) = csld.child("spTree") {
        let cx = Ctx { th: &m.theme, master: Some(&m), parents: &[], dflt, rels: &r, src: &src };
        shapes(tree, &cx, &mut layer.shapes);
    }
    Some((m, layer))
}

/// Düzeni (ve asılı yoksa onu) okuyup `d.layers`'a ekler.
pub fn ensure_layout(d: &mut Deck, path: &str) {
    if d.layers.contains_key(path) {
        return;
    }
    let Some(src) = d.zip.read_str(path) else { return };
    let Ok(root) = xml::parse(&src) else { return };
    let r = rels(&d.zip, path);
    let master = r.values().find(|(t, _)| t.ends_with("/slideMaster")).map(|x| x.1.clone()).unwrap_or_default();
    if !d.masters.contains_key(&master) {
        if let Some((m, l)) = load_master(&d.zip, &master, &d.default_text) {
            d.masters.insert(master.clone(), m);
            d.layers.insert(master.clone(), l);
        }
    }
    let mut layer = Layer {
        show_master: root.attr("showMasterSp") != Some("0"),
        master: master.clone(),
        ty: root.attr("type").unwrap_or("obj").to_string(),
        ..Default::default()
    };
    let th = d.masters.get(&master).map(|m| m.theme.clone()).unwrap_or_default();
    if let Some(csld) = root.child("cSld") {
        layer.name = csld.attr("name").unwrap_or("").to_string();
        layer.bg = bg_of(csld, &th, &r);
        if let Some(tree) = csld.child("spTree") {
            let empty = Vec::new();
            let parents = d.layers.get(&master).map(|l| &l.shapes).unwrap_or(&empty);
            let cx = Ctx { th: &th, master: d.masters.get(&master), parents, dflt: &d.default_text, rels: &r, src: &src };
            shapes(tree, &cx, &mut layer.shapes);
        }
    }
    d.layers.insert(path.to_string(), layer);
}
