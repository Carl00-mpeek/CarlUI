//! Bu modül "xlsx içindeki çizimden anladığımız grafikleri okuyalım" sorununu
//! çözüyor.

use super::*;

// ---------------------------------------------------------------- xlsx okuma

pub(super) fn anchor_of(n: Option<&xml::Node>, src: &str) -> Option<Anchor> {
    let n = n?;
    let num = |k: &str| n.child(k).and_then(|x| x.text(src).trim().parse::<i64>().ok());
    Some(Anchor { c: num("col")?.max(0) as u32, dx: num("colOff").unwrap_or(0), r: num("row")?.max(0) as u32, dy: num("rowOff").unwrap_or(0) })
}

fn hex(v: &str) -> Option<u32> {
    u32::from_str_radix(v.trim(), 16).ok().filter(|_| v.trim().len() == 6)
}

/// Grafik parçasını okur; anlamadığımız türde `None` (dosyada olduğu gibi kalır).
pub(super) fn parse_chart(src: &str) -> Option<(Kind, Option<String>, Vec<Series>)> {
    let root = xml::parse(src).ok()?;
    let chart = root.child("chart")?;
    let plot = chart.child("plotArea")?;
    let types: Vec<&xml::Node> = plot.children.iter().filter(|c| c.local().ends_with("Chart")).collect();
    if types.len() != 1 {
        return None;
    }
    let ty = types[0];
    let val = |n: &xml::Node, k: &str| n.child(k).and_then(|x| x.attr("val")).map(String::from);
    let kind = match ty.local() {
        "barChart" => {
            if val(ty, "barDir").as_deref() == Some("bar") {
                Kind::Bar
            } else {
                Kind::Column
            }
        }
        "lineChart" => Kind::Line,
        "pieChart" => Kind::Pie,
        _ => return None,
    };
    if let Some(g) = val(ty, "grouping") {
        if g != "clustered" && g != "standard" {
            return None;
        }
    }
    let mut series = Vec::new();
    for s in ty.children_named("ser") {
        let f = |n: Option<&xml::Node>| n.map(|x| x.text(src));
        let v = Rng::parse(&f(s.path(&["val", "numRef", "f"]))?)?;
        let cat = match s.child("cat").and_then(|c| c.children.first()) {
            Some(r) => match r.child("f") {
                Some(fx) => Some(Rng::parse(&fx.text(src))?),
                None => return None,
            },
            None => None,
        };
        let (name, label) = match s.child("tx") {
            Some(tx) => match tx.path(&["strRef", "f"]) {
                Some(fx) => (Some(Rng::parse(&fx.text(src))?), String::new()),
                None => (None, tx.child("v").map(|x| x.text(src)).unwrap_or_default()),
            },
            None => (None, String::new()),
        };
        let fill = s.path(&["spPr", "solidFill", "srgbClr"]).or_else(|| s.path(&["spPr", "ln", "solidFill", "srgbClr"]));
        let color = fill.and_then(|x| x.attr("val")).and_then(hex);
        series.push(Series { name, label, cat, val: v, color });
    }
    if series.is_empty() {
        return None;
    }
    let title = match chart.child("title") {
        Some(t) => {
            let s = t.all_text(src, "t");
            if s.is_empty() {
                let mut v = Vec::new();
                t.find_all("v", &mut v);
                Some(v.iter().map(|x| x.text(src)).collect())
            } else {
                Some(s)
            }
        }
        None if val(chart, "autoTitleDeleted").is_some_and(|v| v == "1" || v == "true") => Some(String::new()),
        None => None,
    };
    Some((kind, title, series))
}

/// Sayfanın çizim parçası: (ilişki kimliği, yol).
pub(super) fn drawing_of(z: &Zip, sheet_part: &str, root: &xml::Node) -> Option<(String, String)> {
    let id = root.child("drawing")?.attr("r:id").or_else(|| root.child("drawing")?.attr("id"))?.to_string();
    let (_, p) = xlsx::rels(z, sheet_part).get(&id)?.clone();
    Some((id, p))
}

/// Sayfadaki anlaşılan grafikler.
pub fn load(z: &Zip, sheet_part: &str, src: &str) -> Vec<Chart> {
    let Ok(root) = xml::parse(src) else { return Vec::new() };
    let Some((_, dp)) = drawing_of(z, sheet_part, &root) else { return Vec::new() };
    let Some(dsrc) = z.read_str(&dp) else { return Vec::new() };
    let Ok(droot) = xml::parse(&dsrc) else { return Vec::new() };
    let drels = xlsx::rels(z, &dp);
    let mut out = Vec::new();
    for a in droot.children.iter().filter(|c| c.local() == "twoCellAnchor") {
        let Some(id) = a.find("chart").and_then(|c| c.attr("r:id").or_else(|| c.attr("id"))) else { continue };
        let Some((_, cp)) = drels.get(id) else { continue };
        let Some((kind, title, series)) = z.read_str(cp).and_then(|s| parse_chart(&s)) else { continue };
        let (Some(from), Some(to)) = (anchor_of(a.child("from"), &dsrc), anchor_of(a.child("to"), &dsrc)) else { continue };
        out.push(Chart { kind, title, series, from, to, part: Some(cp.clone()) });
    }
    out
}
