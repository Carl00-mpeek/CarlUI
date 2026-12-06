//! Bu modül "pptx şekillerini (yer tutucu, grup, resim, tablo) okuyalım" sorununu
//! çözüyor.

use super::*;

fn norm_ph(ty: Option<&str>) -> String {
    match ty.unwrap_or("body") {
        "ctrTitle" | "title" => "title",
        "subTitle" | "obj" | "body" => "body",
        t => t,
    }
    .to_string()
}

fn read_ph(sp: &Node, src: &str) -> Option<Ph> {
    let nv = sp.children.iter().find(|c| c.local().starts_with("nv"))?;
    let ph = nv.child("nvPr")?.child("ph")?;
    Some(Ph { ty: norm_ph(ph.attr("type")), idx: ph.attr("idx").and_then(|v| v.parse().ok()), raw: ph.raw(src).to_string() })
}

/// Grup dönüşümü: X = x·a + b, Y = y·c + d.
#[derive(Clone, Copy)]
struct Xf {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

const ID: Xf = Xf { a: 1.0, b: 0.0, c: 1.0, d: 0.0 };

fn xfrm_box(x: &Node) -> Option<(f32, f32, f32, f32)> {
    let off = x.child("off")?;
    let ext = x.child("ext");
    Some((emu(off.attr("x"))?, emu(off.attr("y"))?, ext.and_then(|e| emu(e.attr("cx"))).unwrap_or(0.0), ext.and_then(|e| emu(e.attr("cy"))).unwrap_or(0.0)))
}

pub struct Ctx<'a> {
    pub th: &'a Theme,
    pub master: Option<&'a Master>,
    /// Yer tutucu ebeveynleri (düzenin ya da asılın şekilleri).
    pub parents: &'a [Shape],
    /// Yer tutucu olmayan metnin biçemi.
    pub dflt: &'a Levels,
    pub rels: &'a Rels,
    pub src: &'a str,
}

impl Ctx<'_> {
    fn parent(&self, ph: &Ph) -> Option<&Shape> {
        let phs = || self.parents.iter().filter_map(|s| s.ph.as_ref().map(|p| (s, p)));
        if let Some(i) = ph.idx {
            if let Some((s, _)) = phs().find(|(_, p)| p.idx == Some(i) && (p.ty == ph.ty || ph.ty == "body" || p.ty == "body")) {
                return Some(s);
            }
        }
        phs().find(|(_, p)| p.ty == ph.ty).map(|(s, _)| s)
    }

    fn base_levels(&self, ph: Option<&Ph>) -> Levels {
        let m = self.master;
        match ph.map(|p| p.ty.as_str()) {
            Some("title") => m.map(|m| m.title.clone()).unwrap_or_default(),
            Some("body") => m.map(|m| m.body.clone()).unwrap_or_default(),
            Some(_) => m.map(|m| m.other.clone()).unwrap_or_default(),
            None => {
                let mut l = m.map(|m| m.other.clone()).unwrap_or_default();
                l.merge(self.dflt);
                l
            }
        }
    }
}

/// `p:spTree` (ya da grup) içindeki şekiller.
pub fn shapes(tree: &Node, cx: &Ctx, out: &mut Vec<Shape>) {
    walk(tree, cx, ID, false, out);
}

fn walk(tree: &Node, cx: &Ctx, xf: Xf, grouped: bool, out: &mut Vec<Shape>) {
    for n in &tree.children {
        match n.local() {
            "sp" | "cxnSp" | "pic" | "graphicFrame" => {
                if let Some(s) = shape(n, cx, xf, grouped) {
                    out.push(s);
                }
            }
            "grpSp" => {
                let mut inner = xf;
                if let Some(x) = n.path(&["grpSpPr", "xfrm"]) {
                    if let (Some((ox, oy, w, h)), Some(ch)) = (xfrm_box(x), x.child("chOff")) {
                        let ce = x.child("chExt");
                        let (chx, chy) = (emu(ch.attr("x")).unwrap_or(0.0), emu(ch.attr("y")).unwrap_or(0.0));
                        let (cw, chh) = (ce.and_then(|e| emu(e.attr("cx"))).unwrap_or(w), ce.and_then(|e| emu(e.attr("cy"))).unwrap_or(h));
                        let ga = if cw > 0.0 { w / cw } else { 1.0 };
                        let gc = if chh > 0.0 { h / chh } else { 1.0 };
                        let (gb, gd) = (ox - chx * ga, oy - chy * gc);
                        inner = Xf { a: xf.a * ga, b: xf.a * gb + xf.b, c: xf.c * gc, d: xf.c * gd + xf.d };
                    }
                }
                walk(n, cx, inner, true, out);
            }
            "AlternateContent" => {
                if let Some(f) = n.child("Fallback") {
                    walk(f, cx, xf, grouped, out);
                }
            }
            _ => {}
        }
    }
}

fn shape(n: &Node, cx: &Ctx, xf: Xf, grouped: bool) -> Option<Shape> {
    let src = cx.src;
    let th = cx.th;
    let ph = read_ph(n, src);
    let parent = ph.as_ref().and_then(|p| cx.parent(p));
    let mut s = match parent {
        Some(p) => Shape {
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            fill: p.fill,
            line: p.line,
            geom: p.geom.clone(),
            lv: p.lv.clone(),
            anchor: p.anchor,
            ins: p.ins,
            scale: p.scale,
            grow: p.grow,
            wrap: p.wrap,
            font_color: p.font_color,
            ..Default::default()
        },
        None => Shape { lv: cx.base_levels(ph.as_ref()), ..Default::default() },
    };
    s.title = ph.as_ref().is_some_and(|p| p.ty == "title");
    s.ph = ph;
    s.span = (n.start, n.end);
    s.grouped = grouped;
    // p:style: dolgu / çizgi / yazı rengi varsayılanları.
    if let Some(st) = n.child("style") {
        let r = |k: &str| st.child(k).filter(|r| r.attr("idx").is_some_and(|i| i != "0")).and_then(|r| fill_color(r, th));
        if let Some(c) = r("fillRef") {
            s.fill = Some(c);
        }
        if let Some(c) = r("lnRef") {
            s.line = Some((c, 0.75));
        }
        if let Some(c) = st.child("fontRef").and_then(|r| fill_color(r, th)) {
            s.font_color = Some(c);
            for f in s.lv.fmt.iter_mut() {
                f.color = Some(c);
            }
        }
    }
    let local = n.local();
    // Konum.
    let xfrm = if local == "graphicFrame" { n.child("xfrm") } else { n.child("spPr").and_then(|p| p.child("xfrm")) };
    if let Some(x) = xfrm {
        s.xf_span = Some((x.start, x.end));
        if let Some((x0, y0, w, h)) = xfrm_box(x) {
            s.x = x0 * xf.a + xf.b;
            s.y = y0 * xf.c + xf.d;
            s.w = w * xf.a;
            s.h = h * xf.c;
        }
        if local == "cxnSp" && (x.attr("flipH") == Some("1")) != (x.attr("flipV") == Some("1")) {
            s.geom = "line/".into();
        }
    }
    if let Some(sp) = n.child("spPr") {
        s.sppr_span = Some((sp.start, sp.end));
        for c in &sp.children {
            match c.local() {
                "prstGeom" => {
                    if !s.geom.starts_with("line") {
                        s.geom = c.attr("prst").unwrap_or("rect").to_string();
                    }
                }
                "custGeom" => s.geom = "cust".into(),
                "solidFill" => s.fill = fill_color(c, th),
                "noFill" => s.fill = None,
                "gradFill" => s.fill = c.find("gs").and_then(|g| fill_color(g, th)).or(s.fill),
                "ln" => {
                    if c.child("noFill").is_some() {
                        s.line = None;
                    } else {
                        let w = emu(c.attr("w")).or(s.line.map(|l| l.1)).unwrap_or(0.75);
                        if let Some(col) = c.child("solidFill").and_then(|f| fill_color(f, th)).or(s.line.map(|l| l.0)) {
                            s.line = Some((col, w));
                        } else if let Some(l) = s.line.as_mut() {
                            l.1 = w;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    match local {
        "cxnSp" => {
            if !s.geom.starts_with("line") {
                s.geom = "line".into();
            }
            s.fill = None;
            if s.line.is_none() {
                s.line = Some((0x404040, 0.75));
            }
        }
        "pic" => {
            let id = n.find("blip").and_then(|b| b.attr("r:embed"))?;
            let path = cx.rels.get(id).map(|r| r.1.clone())?;
            s.kind = Kind::Pic(path);
        }
        "graphicFrame" => {
            let gd = n.find("graphicData")?;
            let uri = gd.attr("uri").unwrap_or("");
            s.kind = if let Some(t) = gd.child("tbl") {
                Kind::Table(Box::new(crate::slides::table::parse(t, src, cx.th)))
            } else if uri.ends_with("/chart") {
                Kind::Frame("chart".into())
            } else if uri.contains("diagram") {
                Kind::Frame("smartart".into())
            } else {
                Kind::Frame("object".into())
            };
        }
        _ => {}
    }
    // Metin gövdesi.
    if let Some(tb) = n.child("txBody") {
        if let Some(bp) = tb.child("bodyPr") {
            match bp.attr("anchor") {
                Some("t") => s.anchor = 0,
                Some("ctr") => s.anchor = 1,
                Some("b") => s.anchor = 2,
                _ => {}
            }
            for (i, k) in ["lIns", "tIns", "rIns", "bIns"].iter().enumerate() {
                if let Some(v) = emu(bp.attr(k)) {
                    s.ins[i] = v;
                }
            }
            if let Some(w) = bp.attr("wrap") {
                s.wrap = w != "none";
            }
            if let Some(a) = bp.child("normAutofit") {
                s.scale = a.attr("fontScale").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100_000.0).unwrap_or(1.0);
            } else if bp.child("spAutoFit").is_some() {
                s.grow = true;
                s.scale = 1.0;
            } else if bp.child("noAutofit").is_some() {
                s.scale = 1.0;
                s.grow = false;
            }
        }
        if let Some(ls) = tb.child("lstStyle") {
            let own = lst_levels(ls, th);
            s.lv.merge(&own);
        }
        let ps: Vec<&Node> = tb.children_named("p").collect();
        if let (Some(f), Some(l)) = (ps.first(), ps.last()) {
            s.body = Some((f.start, l.end));
            s.paras = ps.iter().map(|p| para(p, src, th)).collect();
        }
    }
    s.renumber();
    Some(s)
}
