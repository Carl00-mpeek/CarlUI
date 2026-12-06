//! Bu modül "koşullu biçimlendirme: değeri bir koşulu sağlayan hücreleri
//! renklendir (büyüktür, arasında, metin içerir, yinelenen, ilk N, ortalamanın
//! üstü), renk ölçeği ve veri çubuğu çiz; xlsx'teki kuralları oku, yaz ve
//! tanımadığı kuralları olduğu gibi koru" sorununu çözüyor.

use super::{formula, Book, Val};
use crate::xml::{self, escape};
use std::collections::HashMap;

/// (sol üst (satır, sütun), sağ alt (satır, sütun)).
pub type Area = ((u32, u32), (u32, u32));

/// Kuralın hücreye uyguladığı biçim (xlsx `dxf`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fx {
    pub fill: Option<u32>,
    pub color: Option<u32>,
    pub bold: bool,
}

/// Excel'in varsayılanı: açık kırmızı dolgu, koyu kırmızı yazı.
pub const RED: Fx = Fx { fill: Some(0xFFC7CE), color: Some(0x9C0006), bold: false };
pub const YELLOW: Fx = Fx { fill: Some(0xFFEB9C), color: Some(0x9C5700), bold: false };
pub const GREEN: Fx = Fx { fill: Some(0xC6EFCE), color: Some(0x006100), bold: false };

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Gt(f64),
    Lt(f64),
    Between(f64, f64),
    Eq(f64),
    Text(String),
    /// true: benzersiz değerler.
    Dup(bool),
    Top { n: u32, bottom: bool, percent: bool },
    Avg { below: bool },
    /// En küçükten en büyüğe 2 ya da 3 renk.
    Scale(Vec<u32>),
    Bar(u32),
    /// Tanınmayan kural: `<cfRule>` XML'i olduğu gibi.
    Raw(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub areas: Vec<Area>,
    pub kind: Kind,
    pub fx: Fx,
}

impl Rule {
    pub fn covers(&self, r: u32, c: u32) -> bool {
        self.areas.iter().any(|(a, b)| (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c))
    }

    fn uses_fx(&self) -> bool {
        !matches!(self.kind, Kind::Scale(_) | Kind::Bar(_) | Kind::Raw(_))
    }
}

/// Hücrenin görünümüne kuralların katkısı.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eff {
    pub fill: Option<u32>,
    pub color: Option<u32>,
    pub bold: bool,
    /// Veri çubuğu: (0..1 doluluk, renk).
    pub bar: Option<(f32, u32)>,
}

/// Kural başına önceden hesaplanan aralık bilgisi.
pub enum Stat {
    None,
    Avg(f64),
    /// İlk/son N için eşik.
    Cut(f64),
    /// En küçük, orta (yüzdelik 50), en büyük.
    Span(f64, f64, f64),
    /// Küçük harfli görünen değer → kaç kez geçtiği.
    Count(HashMap<String, u32>),
}

fn nums(book: &Book, sh: usize, rule: &Rule) -> Vec<f64> {
    let s = &book.sheets[sh];
    let mut v = Vec::new();
    for (a, b) in &rule.areas {
        for ((_, c), cell) in s.cells.range(*a..=*b) {
            if (a.1..=b.1).contains(c) {
                if let Val::Num(n) = cell.v {
                    v.push(n);
                }
            }
        }
    }
    v
}

fn texts(book: &Book, sh: usize, rule: &Rule) -> HashMap<String, u32> {
    let s = &book.sheets[sh];
    let mut m = HashMap::new();
    for (a, b) in &rule.areas {
        for ((r, c), cell) in s.cells.range(*a..=*b) {
            if (a.1..=b.1).contains(c) && cell.v != Val::Empty {
                *m.entry(book.display(sh, *r, *c).to_lowercase()).or_insert(0) += 1;
            }
        }
    }
    m
}

/// Görünür hücreler için bir kez: her kuralın aralık istatistiği.
pub fn prepare(book: &Book, sh: usize) -> Vec<Stat> {
    book.sheets[sh]
        .cf
        .iter()
        .map(|rule| match &rule.kind {
            Kind::Avg { .. } => {
                let v = nums(book, sh, rule);
                if v.is_empty() { Stat::None } else { Stat::Avg(v.iter().sum::<f64>() / v.len() as f64) }
            }
            Kind::Top { n, bottom, percent } => {
                let mut v = nums(book, sh, rule);
                if v.is_empty() {
                    return Stat::None;
                }
                v.sort_by(|a, b| if *bottom { a.total_cmp(b) } else { b.total_cmp(a) });
                let k = if *percent { ((v.len() as f64 * *n as f64 / 100.0).floor() as usize).max(1) } else { *n as usize };
                Stat::Cut(v[k.clamp(1, v.len()) - 1])
            }
            Kind::Scale(_) | Kind::Bar(_) => {
                let mut v = nums(book, sh, rule);
                if v.is_empty() {
                    return Stat::None;
                }
                v.sort_by(f64::total_cmp);
                let mid = if v.len() % 2 == 1 { v[v.len() / 2] } else { (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0 };
                Stat::Span(v[0], mid, v[v.len() - 1])
            }
            Kind::Dup(_) => Stat::Count(texts(book, sh, rule)),
            _ => Stat::None,
        })
        .collect()
}

fn mix(a: u32, b: u32, t: f64) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| {
        let x = ((a >> s) & 0xFF) as f64;
        let y = ((b >> s) & 0xFF) as f64;
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// (r, c) hücresine uyan kuralların birleşik etkisi; önce gelen kural baskındır.
pub fn effect(book: &Book, sh: usize, stats: &[Stat], r: u32, c: u32) -> Eff {
    let sheet = &book.sheets[sh];
    let mut e = Eff::default();
    let Some(cell) = sheet.get(r, c) else { return e };
    if cell.v == Val::Empty {
        return e;
    }
    let num = if let Val::Num(n) = cell.v { Some(n) } else { None };
    for (rule, st) in sheet.cf.iter().zip(stats) {
        if !rule.covers(r, c) {
            continue;
        }
        let hit = match (&rule.kind, st) {
            (Kind::Gt(x), _) => num.is_some_and(|n| n > *x),
            (Kind::Lt(x), _) => num.is_some_and(|n| n < *x),
            (Kind::Eq(x), _) => num.is_some_and(|n| (n - x).abs() < 1e-9),
            (Kind::Between(a, b), _) => num.is_some_and(|n| n >= a.min(*b) && n <= a.max(*b)),
            (Kind::Text(t), _) => !t.is_empty() && book.display(sh, r, c).to_lowercase().contains(&t.to_lowercase()),
            (Kind::Dup(unique), Stat::Count(m)) => {
                let k = book.display(sh, r, c).to_lowercase();
                (m.get(&k).copied().unwrap_or(0) > 1) != *unique
            }
            (Kind::Top { bottom, .. }, Stat::Cut(t)) => num.is_some_and(|n| if *bottom { n <= *t } else { n >= *t }),
            (Kind::Avg { below }, Stat::Avg(a)) => num.is_some_and(|n| if *below { n < *a } else { n > *a }),
            (Kind::Scale(cols), Stat::Span(lo, mid, hi)) => {
                if let (Some(n), None) = (num, e.fill) {
                    e.fill = Some(match cols.as_slice() {
                        [a, m, b] => {
                            if n <= *mid {
                                mix(*a, *m, if mid > lo { (n - lo) / (mid - lo) } else { 1.0 })
                            } else {
                                mix(*m, *b, if hi > mid { (n - mid) / (hi - mid) } else { 1.0 })
                            }
                        }
                        [a, b] => mix(*a, *b, if hi > lo { (n - lo) / (hi - lo) } else { 1.0 }),
                        _ => continue,
                    });
                }
                false
            }
            (Kind::Bar(col), Stat::Span(lo, _, hi)) => {
                if let (Some(n), None) = (num, e.bar) {
                    // Excel gibi: en küçük değer de kısa bir çubuk alır.
                    let t = if hi > lo { ((n - lo) / (hi - lo)) as f32 } else { 1.0 };
                    e.bar = Some((0.1 + 0.9 * t.clamp(0.0, 1.0), *col));
                }
                false
            }
            _ => false,
        };
        if hit {
            e.fill = e.fill.or(rule.fx.fill);
            e.color = e.color.or(rule.fx.color);
            e.bold |= rule.fx.bold;
        }
    }
    e
}

// ---------------------------------------------------------------- aralıklar

pub fn parse_sqref(s: &str) -> Vec<Area> {
    s.split_whitespace()
        .filter_map(|part| {
            let (a, b) = part.split_once(':').unwrap_or((part, part));
            let a = formula::parse_ref(a)?;
            let b = formula::parse_ref(b)?;
            Some(((a.1.min(b.1), a.0.min(b.0)), (a.1.max(b.1), a.0.max(b.0))))
        })
        .collect()
}

fn cell_name(r: u32, c: u32) -> String {
    format!("{}{}", formula::col_name(c), r + 1)
}

pub fn sqref(areas: &[Area]) -> String {
    areas
        .iter()
        .map(|(a, b)| if a == b { cell_name(a.0, a.1) } else { format!("{}:{}", cell_name(a.0, a.1), cell_name(b.0, b.1)) })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `a`dan `cut` çıkarılınca kalan dikdörtgenler.
pub fn subtract(a: Area, cut: Area) -> Vec<Area> {
    let ((r0, c0), (r1, c1)) = a;
    let ((s0, d0), (s1, d1)) = cut;
    if s0 > r1 || s1 < r0 || d0 > c1 || d1 < c0 {
        return vec![a];
    }
    let mut out = Vec::new();
    if s0 > r0 {
        out.push(((r0, c0), (s0 - 1, c1)));
    }
    if s1 < r1 {
        out.push(((s1 + 1, c0), (r1, c1)));
    }
    let (m0, m1) = (r0.max(s0), r1.min(s1));
    if d0 > c0 {
        out.push(((m0, c0), (m1, d0 - 1)));
    }
    if d1 < c1 {
        out.push(((m0, d1 + 1), (m1, c1)));
    }
    out
}

/// Satır/sütun ekleme-silmede bir eksenin [lo, hi] aralığı; tümü silindiyse None.
pub fn shift_span(lo: u32, hi: u32, at: u32, n: i64, limit: u32) -> Option<(u32, u32)> {
    let (lo, hi, at, lim) = (lo as i64, hi as i64, at as i64, limit as i64);
    if n >= 0 {
        let f = |v: i64| if v >= at { (v + n).min(lim) } else { v };
        return Some((f(lo) as u32, f(hi) as u32));
    }
    let end = at - n;
    if lo >= at && hi < end {
        return None;
    }
    let f = |v: i64, top: bool| {
        if v >= end {
            v + n
        } else if v >= at {
            if top { at } else { at - 1 }
        } else {
            v
        }
    };
    Some((f(lo, true) as u32, f(hi, false) as u32))
}

pub fn shift(rules: &mut Vec<Rule>, rows: bool, at: u32, n: i64) {
    let limit = if rows { 1_048_575 } else { 16_383 };
    for rule in rules.iter_mut() {
        rule.areas = rule
            .areas
            .iter()
            .filter_map(|&((r0, c0), (r1, c1))| {
                if rows {
                    shift_span(r0, r1, at, n, limit).map(|(a, b)| ((a, c0), (b, c1)))
                } else {
                    shift_span(c0, c1, at, n, limit).map(|(a, b)| ((r0, a), (r1, b)))
                }
            })
            .collect();
    }
    rules.retain(|r| !r.areas.is_empty());
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas() {
        assert_eq!(parse_sqref("A1:B3 D5"), vec![((0, 0), (2, 1)), ((4, 3), (4, 3))]);
        assert_eq!(sqref(&parse_sqref("A1:B3 D5")), "A1:B3 D5");
        // Ortadan bir hücre çıkınca 4 parça kalır.
        let left = subtract(((0, 0), (2, 2)), ((1, 1), (1, 1)));
        assert_eq!(left.len(), 4);
        assert_eq!(left.iter().map(|((a, b), (c, d))| (c - a + 1) * (d - b + 1)).sum::<u32>(), 8);
        assert!(subtract(((0, 0), (2, 2)), ((0, 0), (5, 5))).is_empty());
        assert_eq!(shift_span(2, 5, 3, 2, 100), Some((2, 7)));
        assert_eq!(shift_span(2, 5, 0, -2, 100), Some((0, 3)));
        assert_eq!(shift_span(2, 5, 2, -4, 100), None);
        assert_eq!(shift_span(2, 5, 4, -5, 100), Some((2, 3)));
    }
}
