//! Bu modül "pptx yazısının biçimini ve paragraflarını okuyalım" sorununu
//! çözüyor.

use super::*;

pub fn algn(v: &str) -> Option<PAlign> {
    Some(match v {
        "l" => PAlign::Left,
        "ctr" => PAlign::Center,
        "r" => PAlign::Right,
        "just" | "dist" | "justLow" | "thaiDist" => PAlign::Justify,
        _ => return None,
    })
}

/// `a:rPr` / `a:defRPr` → biçim.
pub fn rpr_fmt(n: &Node, th: &Theme) -> Fmt {
    let flag = |k: &str| n.attr(k).map(|v| v == "1" || v == "true");
    Fmt {
        b: flag("b"),
        i: flag("i"),
        u: n.attr("u").map(|v| v != "none"),
        strike: n.attr("strike").map(|v| v != "noStrike"),
        size: n.attr("sz").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0),
        color: n.child("solidFill").and_then(|f| fill_color(f, th)),
    }
}

/// lstStyle / titleStyle … içindeki `lvlNpPr` öğeleri.
pub fn lst_levels(n: &Node, th: &Theme) -> Levels {
    let mut lv = Levels::default();
    for c in &n.children {
        let name = c.local();
        let Some(i) = name.strip_prefix("lvl").and_then(|r| r.strip_suffix("pPr")).and_then(|d| d.parse::<usize>().ok()) else { continue };
        if !(1..=9).contains(&i) {
            continue;
        }
        let i = i - 1;
        lv.algn[i] = c.attr("algn").and_then(algn);
        lv.mar[i] = emu(c.attr("marL"));
        lv.bullet[i] = bullet_of(c);
        if let Some(d) = c.child("defRPr") {
            lv.fmt[i] = rpr_fmt(d, th);
        }
    }
    lv
}

/// `a:p` → paragraf.
pub fn para(p: &Node, src: &str, th: &Theme) -> Para {
    let mut out = Para { open: p.open_tag(src), span: Some((p.start, p.end)), ..Default::default() };
    for c in &p.children {
        match c.local() {
            "pPr" => {
                out.ppr = c.raw(src).to_string();
                out.level = c.attr("lvl").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0).min(8);
                out.align = c.attr("algn").and_then(algn);
                out.orig_align = out.align;
            }
            "r" => {
                let rp = c.child("rPr");
                let fmt = rp.map(|r| rpr_fmt(r, th)).unwrap_or_default();
                let text = c.child("t").map(|t| t.text(src)).unwrap_or_default();
                out.runs.push(Run { text, fmt, orig: fmt, rpr: rp.map(|r| r.raw(src).to_string()).unwrap_or_default(), ..Default::default() });
            }
            "br" => out.runs.push(Run { text: "\n".into(), atom: Some(c.raw(src).to_string()), ..Default::default() }),
            "fld" => {
                let fmt = c.child("rPr").map(|r| rpr_fmt(r, th)).unwrap_or_default();
                let text = c.child("t").map(|t| t.text(src)).unwrap_or_default();
                out.runs.push(Run { text, fmt, orig: fmt, atom: Some(c.raw(src).to_string()), ..Default::default() });
            }
            "endParaRPr" => out.end = c.raw(src).to_string(),
            _ => {}
        }
    }
    out
}
