//! Bu modül "seçili veriden sütun, çubuk, çizgi ve pasta grafiği çizelim;
//! xlsx'teki bu tür grafikleri gösterip taşıyabilelim, kaydedince Excel de
//! görsün" sorununu çözüyor. Grafik hücrelere bağlı yüzen bir kutudur; değerleri
//! her karede kitaptan okunur. Anlamadığımız grafiklere dosyada dokunulmaz;
//! anladığımız ama değişmeyen grafiğin XML'i de (biçimiyle) olduğu gibi kalır.

use super::{
    ask::AskFor,
    cf, formula,
    view::{cursor, Drag, SheetView},
    xlsx, Book, Sheet, Undo, Val,
};
use crate::{
    app::{self, Act},
    xml::{self, escape},
    zip::{self, Zip},
};
use carlui_core::t;
use carlui_ui::{
    glassmenu::{self, Icon, Row},
    paint::{Align, Painter, R},
};
use std::collections::{HashMap, HashSet};

/// Bir piksel (96 dpi) kaç EMU.
pub const EMU: f64 = 9525.0;
pub const PALETTE: [u32; 6] = [0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47];
const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const XDR_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CHART_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
const DRAWING_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing";
const CHART_CT: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const DRAWING_CT: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const RELS_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Column,
    Bar,
    Line,
    Pie,
}

/// Hücre bağlantısı: sütun / satır ve hücre içindeki kayma (EMU).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Anchor {
    pub c: u32,
    pub dx: i64,
    pub r: u32,
    pub dy: i64,
}

/// Grafik verisinin aralığı (`'Satış'!$B$2:$B$13`); sayfasızsa grafiğin sayfası.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    pub sheet: Option<String>,
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    /// Seri adının hücresi.
    pub name: Option<Rng>,
    /// Hücresi yoksa düz ad.
    pub label: String,
    pub cat: Option<Rng>,
    pub val: Rng,
    /// Dosyada açıkça verilmiş renk.
    pub color: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    pub kind: Kind,
    /// `None`: otomatik (tek seride seri adı), `Some("")`: başlık yok.
    pub title: Option<String>,
    pub series: Vec<Series>,
    pub from: Anchor,
    pub to: Anchor,
    /// Dosyadaki grafik parçası (yeni grafikte yok).
    pub part: Option<String>,
}

impl Rng {
    pub fn parse(s: &str) -> Option<Rng> {
        let s = s.trim();
        let (sheet, area) = match s.rsplit_once('!') {
            Some((a, b)) => {
                let a = a.trim();
                let a = a.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')).map(|x| x.replace("''", "'")).unwrap_or_else(|| a.to_string());
                (Some(a), b)
            }
            None => (None, s),
        };
        let (a, b) = area.split_once(':').unwrap_or((area, area));
        let (c0, r0, ..) = formula::parse_ref(a.trim())?;
        let (c1, r1, ..) = formula::parse_ref(b.trim())?;
        Some(Rng { sheet, r0: r0.min(r1), c0: c0.min(c1), r1: r0.max(r1), c1: c0.max(c1) })
    }

    fn new(sheet: &str, r0: u32, c0: u32, r1: u32, c1: u32) -> Rng {
        Rng { sheet: Some(sheet.to_string()), r0, c0, r1, c1 }
    }

    /// Dosyaya yazılan biçim: `'Ad'!$B$2:$B$13`.
    pub fn to_ref(&self, here: &str) -> String {
        let name = self.sheet.as_deref().unwrap_or(here).replace('\'', "''");
        let a = |r: u32, c: u32| format!("${}${}", formula::col_name(c), r + 1);
        if self.r0 == self.r1 && self.c0 == self.c1 {
            format!("'{name}'!{}", a(self.r0, self.c0))
        } else {
            format!("'{name}'!{}:{}", a(self.r0, self.c0), a(self.r1, self.c1))
        }
    }

    fn cells(&self) -> Vec<(u32, u32)> {
        let mut v = Vec::new();
        for r in self.r0..=self.r1.min(self.r0 + 4000) {
            for c in self.c0..=self.c1.min(self.c0 + 4000) {
                v.push((r, c));
            }
        }
        v
    }

    fn sheet_of(&self, book: &Book, here: usize) -> Option<usize> {
        match &self.sheet {
            None => Some(here),
            Some(n) => book.sheet_index(n),
        }
    }
}

// ---------------------------------------------------------------- veri

/// Çizilecek değerler.
pub struct Data {
    pub cats: Vec<String>,
    /// (ad, değerler, renk)
    pub series: Vec<(String, Vec<Option<f64>>, u32)>,
    /// Değer ekseninin sayı biçimi.
    pub fmt: String,
}

pub fn data(book: &Book, here: usize, ch: &Chart) -> Data {
    let mut fmt = String::from("General");
    let mut series = Vec::new();
    let mut cats: Vec<String> = Vec::new();
    for (i, s) in ch.series.iter().enumerate() {
        let mut vals = Vec::new();
        if let Some(sh) = s.val.sheet_of(book, here) {
            for (k, (r, c)) in s.val.cells().into_iter().enumerate() {
                let cell = book.sheets[sh].get(r, c);
                if i == 0 && k == 0 {
                    if let Some(cell) = cell {
                        fmt = book.fmt_code(cell.s).to_string();
                    }
                }
                vals.push(match cell.map(|c| &c.v) {
                    Some(Val::Num(n)) => Some(*n),
                    _ => None,
                });
            }
        }
        let name = match &s.name {
            Some(n) => n.sheet_of(book, here).map(|sh| book.display(sh, n.r0, n.c0)).unwrap_or_default(),
            None => s.label.clone(),
        };
        let name = if name.is_empty() { format!("{} {}", t!("Seri", "Series"), i + 1) } else { name };
        if cats.is_empty() {
            if let Some(cr) = &s.cat {
                if let Some(sh) = cr.sheet_of(book, here) {
                    cats = cr.cells().into_iter().map(|(r, c)| book.display(sh, r, c)).collect();
                }
            }
        }
        series.push((name, vals, s.color.unwrap_or(PALETTE[i % PALETTE.len()])));
    }
    let n = series.iter().map(|s| s.1.len()).max().unwrap_or(0);
    if cats.len() < n {
        for i in cats.len()..n {
            cats.push((i + 1).to_string());
        }
    }
    cats.truncate(n);
    Data { cats, series, fmt }
}

/// Seçimden grafik: ilk satır metinse seri adları, ilk sütun metinse kategoriler.
/// Satırlar sütunlardan çoksa seriler sütunlardır.
pub fn from_selection(book: &Book, sh: usize, a: (u32, u32), b: (u32, u32), kind: Kind) -> Option<Chart> {
    let s = &book.sheets[sh];
    let name = s.name.clone();
    let text = |r: u32, c: u32| matches!(s.get(r, c).map(|c| &c.v), Some(Val::Str(_)));
    let (r0, c0, r1, c1) = (a.0, a.1, b.0, b.1);
    let head_row = r1 > r0 && (c0..=c1).any(|c| text(r0, c));
    let head_col = c1 > c0 && ((r0 + head_row as u32)..=r1).any(|r| text(r, c0));
    let (dr, dc) = (r0 + head_row as u32, c0 + head_col as u32);
    if dr > r1 || dc > c1 {
        return None;
    }
    let num = (dr..=r1).any(|r| (dc..=c1).any(|c| matches!(s.get(r, c).map(|c| &c.v), Some(Val::Num(_)))));
    if !num {
        return None;
    }
    let by_col = r1 - dr >= c1 - dc;
    let mut series = Vec::new();
    if by_col {
        for c in dc..=c1 {
            series.push(Series { name: head_row.then(|| Rng::new(&name, r0, c, r0, c)), label: String::new(), cat: head_col.then(|| Rng::new(&name, dr, c0, r1, c0)), val: Rng::new(&name, dr, c, r1, c), color: None });
        }
    } else {
        for r in dr..=r1 {
            series.push(Series { name: head_col.then(|| Rng::new(&name, r, c0, r, c0)), label: String::new(), cat: head_row.then(|| Rng::new(&name, r0, dc, r0, c1)), val: Rng::new(&name, r, dc, r, c1), color: None });
        }
    }
    if kind == Kind::Pie {
        series.truncate(1);
    }
    // Sağa, verinin yanına; 480 × 288 px.
    let from = Anchor { c: c1 + 2, dx: 0, r: r0, dy: 0 };
    let to = shift_y(s, shift_x(s, from, 480.0), 288.0);
    Some(Chart { kind, title: None, series, from, to, part: None })
}

/// Seçim tek hücreyse çevresindeki dolu blok (Excel'in "geçerli bölge"si).
pub fn region(s: &Sheet, at: (u32, u32)) -> ((u32, u32), (u32, u32)) {
    let full = |r: u32, c: u32| s.get(r, c).is_some_and(|c| c.v != Val::Empty || c.f.is_some());
    let (mut r0, mut c0, mut r1, mut c1) = (at.0, at.1, at.0, at.1);
    loop {
        let mut grew = false;
        if r0 > 0 && (c0.saturating_sub(1)..=c1 + 1).any(|c| full(r0 - 1, c)) {
            r0 -= 1;
            grew = true;
        }
        if r1 < 1_048_575 && (c0.saturating_sub(1)..=c1 + 1).any(|c| full(r1 + 1, c)) {
            r1 += 1;
            grew = true;
        }
        if c0 > 0 && (r0..=r1).any(|r| full(r, c0 - 1)) {
            c0 -= 1;
            grew = true;
        }
        if c1 < 16_383 && (r0..=r1).any(|r| full(r, c1 + 1)) {
            c1 += 1;
            grew = true;
        }
        if !grew || r1 - r0 > 100_000 {
            break;
        }
    }
    ((r0, c0), (r1, c1))
}

// ---------------------------------------------------------------- konum (sayfa pikseli, yakınlaştırmasız)

fn col_w(s: &Sheet, c: u32) -> f64 {
    s.col_w.get(&c).map(|w| *w as f64 * 7.0 + 5.0).unwrap_or(64.0)
}

fn row_h(s: &Sheet, r: u32) -> f64 {
    s.row_h.get(&r).map(|h| *h as f64 * 4.0 / 3.0).unwrap_or(20.0).max(4.0)
}

/// Bağlantıyı yatayda `d` piksel kaydırır.
pub fn shift_x(s: &Sheet, a: Anchor, d: f64) -> Anchor {
    let (mut c, mut x) = (a.c, a.dx as f64 / EMU + d);
    while x < 0.0 && c > 0 {
        c -= 1;
        x += col_w(s, c);
    }
    while x >= col_w(s, c) && c < 16_383 {
        x -= col_w(s, c);
        c += 1;
    }
    Anchor { c, dx: (x.max(0.0) * EMU).round() as i64, ..a }
}

pub fn shift_y(s: &Sheet, a: Anchor, d: f64) -> Anchor {
    let (mut r, mut y) = (a.r, a.dy as f64 / EMU + d);
    while y < 0.0 && r > 0 {
        r -= 1;
        y += row_h(s, r);
    }
    while y >= row_h(s, r) && r < 1_048_575 {
        y -= row_h(s, r);
        r += 1;
    }
    Anchor { r, dy: (y.max(0.0) * EMU).round() as i64, ..a }
}

/// İki bağlantı arası genişlik / yükseklik (piksel).
fn span(s: &Sheet, a: Anchor, b: Anchor) -> (f64, f64) {
    let mut w = (b.dx - a.dx) as f64 / EMU;
    if b.c >= a.c {
        w += (a.c..b.c.min(a.c + 20_000)).map(|c| col_w(s, c)).sum::<f64>();
    } else {
        w -= (b.c..a.c).map(|c| col_w(s, c)).sum::<f64>();
    }
    let mut h = (b.dy - a.dy) as f64 / EMU;
    if b.r >= a.r {
        h += (a.r..b.r.min(a.r + 20_000)).map(|r| row_h(s, r)).sum::<f64>();
    } else {
        h -= (b.r..a.r).map(|r| row_h(s, r)).sum::<f64>();
    }
    (w, h)
}

/// Satır / sütun ekleme-silme: bağlantılar ve bu sayfaya bakan aralıklar kayar.
pub fn shift(sheets: &mut [Sheet], here: usize, rows: bool, at: u32, n: i64) {
    let name = sheets[here].name.clone();
    let limit = if rows { 1_048_575 } else { 16_383 };
    for (i, s) in sheets.iter_mut().enumerate() {
        let mut changed = false;
        for ch in s.charts.iter_mut() {
            let before = ch.clone();
            if i == here {
                let (a, b) = if rows { (ch.from.r, ch.to.r) } else { (ch.from.c, ch.to.c) };
                let (a, b) = cf::shift_span(a, b, at, n, limit).unwrap_or((at.min(a), at.min(a)));
                if rows {
                    ch.from.r = a;
                    ch.to.r = b.max(a);
                } else {
                    ch.from.c = a;
                    ch.to.c = b.max(a);
                }
            }
            let mine = |r: &Rng| r.sheet.as_deref().map_or(i == here, |x| x.eq_ignore_ascii_case(&name));
            let fix = |r: &mut Rng| {
                if !mine(r) {
                    return;
                }
                let (a, b) = if rows { (r.r0, r.r1) } else { (r.c0, r.c1) };
                if let Some((a, b)) = cf::shift_span(a, b, at, n, limit) {
                    if rows {
                        (r.r0, r.r1) = (a, b);
                    } else {
                        (r.c0, r.c1) = (a, b);
                    }
                }
            };
            for se in ch.series.iter_mut() {
                fix(&mut se.val);
                if let Some(r) = se.name.as_mut() {
                    fix(r);
                }
                if let Some(r) = se.cat.as_mut() {
                    fix(r);
                }
            }
            changed |= *ch != before;
        }
        if changed {
            s.charts_dirty = true;
        }
    }
}

/// Sayfa adı değişince grafik aralıkları da yeni adı alır.
pub fn rename(sheets: &mut [Sheet], old: &str, new: &str) {
    for s in sheets.iter_mut() {
        let mut changed = false;
        for ch in s.charts.iter_mut() {
            for se in ch.series.iter_mut() {
                for r in [Some(&mut se.val), se.name.as_mut(), se.cat.as_mut()].into_iter().flatten() {
                    if r.sheet.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(old)) {
                        r.sheet = Some(new.to_string());
                        changed = true;
                    }
                }
            }
        }
        if changed {
            s.charts_dirty = true;
        }
    }
}

// ---------------------------------------------------------------- xlsx okuma

fn anchor_of(n: Option<&xml::Node>, src: &str) -> Option<Anchor> {
    let n = n?;
    let num = |k: &str| n.child(k).and_then(|x| x.text(src).trim().parse::<i64>().ok());
    Some(Anchor { c: num("col")?.max(0) as u32, dx: num("colOff").unwrap_or(0), r: num("row")?.max(0) as u32, dy: num("rowOff").unwrap_or(0) })
}

fn hex(v: &str) -> Option<u32> {
    u32::from_str_radix(v.trim(), 16).ok().filter(|_| v.trim().len() == 6)
}

/// Grafik parçasını okur; anlamadığımız türde `None` (dosyada olduğu gibi kalır).
fn parse_chart(src: &str) -> Option<(Kind, Option<String>, Vec<Series>)> {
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
fn drawing_of(z: &Zip, sheet_part: &str, root: &xml::Node) -> Option<(String, String)> {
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

// ---------------------------------------------------------------- xlsx yazma

fn chart_xml(book: &Book, here: usize, ch: &Chart) -> String {
    let d = data(book, here, ch);
    let sheet = &book.sheets[here].name;
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<c:chartSpace xmlns:c=\"{C_NS}\" xmlns:a=\"{A_NS}\" xmlns:r=\"{R_NS}\"><c:roundedCorners val=\"0\"/><c:chart>");
    match &ch.title {
        Some(t) if !t.is_empty() => {
            x.push_str(&format!("<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/>", escape(t)));
        }
        Some(_) => x.push_str("<c:autoTitleDeleted val=\"1\"/>"),
        None => x.push_str("<c:autoTitleDeleted val=\"0\"/>"),
    }
    x.push_str("<c:plotArea><c:layout/>");
    let open = match ch.kind {
        Kind::Column => "<c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>",
        Kind::Bar => "<c:barChart><c:barDir val=\"bar\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>",
        Kind::Line => "<c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>",
        Kind::Pie => "<c:pieChart><c:varyColors val=\"1\"/>",
    };
    x.push_str(open);
    for (i, s) in ch.series.iter().enumerate() {
        x.push_str(&format!("<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/>"));
        let (name, vals, color) = &d.series[i];
        match &s.name {
            Some(r) => x.push_str(&format!("<c:tx><c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{}</c:v></c:pt></c:strCache></c:strRef></c:tx>", escape(&r.to_ref(sheet)), escape(name))),
            None if !s.label.is_empty() => x.push_str(&format!("<c:tx><c:v>{}</c:v></c:tx>", escape(&s.label))),
            None => {}
        }
        let fill = format!("<a:solidFill><a:srgbClr val=\"{color:06X}\"/></a:solidFill>");
        match ch.kind {
            Kind::Column | Kind::Bar => x.push_str(&format!("<c:spPr>{fill}</c:spPr><c:invertIfNegative val=\"0\"/>")),
            Kind::Line => x.push_str(&format!("<c:spPr><a:ln w=\"28575\" cap=\"rnd\">{fill}<a:round/></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/><c:size val=\"5\"/><c:spPr>{fill}</c:spPr></c:marker>")),
            Kind::Pie => {
                for k in 0..vals.len() {
                    x.push_str(&format!("<c:dPt><c:idx val=\"{k}\"/><c:bubble3D val=\"0\"/><c:spPr><a:solidFill><a:srgbClr val=\"{:06X}\"/></a:solidFill><a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill></a:ln></c:spPr></c:dPt>", PALETTE[k % PALETTE.len()]));
                }
            }
        }
        if let Some(r) = &s.cat {
            x.push_str(&format!("<c:cat><c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val=\"{}\"/>", escape(&r.to_ref(sheet)), d.cats.len()));
            for (k, c) in d.cats.iter().enumerate() {
                x.push_str(&format!("<c:pt idx=\"{k}\"><c:v>{}</c:v></c:pt>", escape(c)));
            }
            x.push_str("</c:strCache></c:strRef></c:cat>");
        }
        x.push_str(&format!("<c:val><c:numRef><c:f>{}</c:f><c:numCache><c:formatCode>{}</c:formatCode><c:ptCount val=\"{}\"/>", escape(&s.val.to_ref(sheet)), escape(&d.fmt), vals.len()));
        for (k, v) in vals.iter().enumerate() {
            if let Some(v) = v {
                x.push_str(&format!("<c:pt idx=\"{k}\"><c:v>{v}</c:v></c:pt>"));
            }
        }
        x.push_str("</c:numCache></c:numRef></c:val>");
        if ch.kind == Kind::Line {
            x.push_str("<c:smooth val=\"0\"/>");
        }
        x.push_str("</c:ser>");
    }
    let axes = |cat_pos: &str, val_pos: &str| {
        format!(
            "<c:catAx><c:axId val=\"500000001\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{cat_pos}\"/><c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"500000002\"/><c:crosses val=\"autoZero\"/><c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx><c:valAx><c:axId val=\"500000002\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{val_pos}\"/><c:majorGridlines><c:spPr><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill></a:ln></c:spPr></c:majorGridlines><c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"500000001\"/><c:crosses val=\"autoZero\"/><c:crossBetween val=\"between\"/></c:valAx>"
        )
    };
    let ids = "<c:axId val=\"500000001\"/><c:axId val=\"500000002\"/>";
    match ch.kind {
        Kind::Column => x.push_str(&format!("<c:gapWidth val=\"150\"/>{ids}</c:barChart>{}", axes("b", "l"))),
        Kind::Bar => x.push_str(&format!("<c:gapWidth val=\"150\"/>{ids}</c:barChart>{}", axes("l", "b"))),
        Kind::Line => x.push_str(&format!("<c:marker val=\"1\"/>{ids}</c:lineChart>{}", axes("b", "l"))),
        Kind::Pie => x.push_str("<c:firstSliceAng val=\"0\"/></c:pieChart>"),
    }
    x.push_str("</c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend><c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart></c:chartSpace>");
    x
}

fn anchor_xml(tag: &str, a: &Anchor) -> String {
    let p = tag.rsplit_once(':').map(|(p, _)| format!("{p}:")).unwrap_or_default();
    format!("<{tag}><{p}col>{}</{p}col><{p}colOff>{}</{p}colOff><{p}row>{}</{p}row><{p}rowOff>{}</{p}rowOff></{tag}>", a.c, a.dx, a.r, a.dy)
}

/// `from` parçasından `to` parçasına göreli ilişki hedefi.
fn rel_target(from: &str, to: &str) -> String {
    let fd: Vec<&str> = from.split('/').collect();
    let td: Vec<&str> = to.split('/').collect();
    let fd = &fd[..fd.len() - 1];
    let mut i = 0;
    while i < fd.len() && i + 1 < td.len() && fd[i] == td[i] {
        i += 1;
    }
    let mut v: Vec<String> = (i..fd.len()).map(|_| "..".to_string()).collect();
    v.extend(td[i..].iter().map(|s| s.to_string()));
    v.join("/")
}

/// İlişki ekler, yeni kimliği döndürür.
fn add_rel(z: &mut Zip, part: &str, ty: &str, to: &str) -> Result<String, String> {
    let rp = zip::rels_path(part);
    let src = z.read_str(&rp).unwrap_or_else(|| RELS_HEAD.to_string());
    let root = xml::parse(&src)?;
    let mut n = 1;
    while src.contains(&format!("Id=\"rId{n}\"")) {
        n += 1;
    }
    let id = format!("rId{n}");
    let add = format!("<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"/>", escape(&rel_target(part, to)));
    let out = if root.self_closing(&src) { xml::splice(&src, vec![(root.start, root.end, format!("{}{add}</Relationships>", root.open_tag(&src)))]) } else { xml::splice(&src, vec![(root.inner.1, root.inner.1, add)]) };
    z.set(&rp, out.into_bytes());
    Ok(id)
}

fn remove_rel(z: &mut Zip, part: &str, id: &str) {
    let rp = zip::rels_path(part);
    let Some(src) = z.read_str(&rp) else { return };
    let Ok(root) = xml::parse(&src) else { return };
    let edits: Vec<_> = root.children.iter().filter(|c| c.attr("Id") == Some(id)).map(|c| (c.start, c.end, String::new())).collect();
    z.set(&rp, xml::splice(&src, edits).into_bytes());
}

fn ct_add(z: &mut Zip, path: &str, ct: &str) -> Result<(), String> {
    let src = z.read_str("[Content_Types].xml").ok_or("içerik türleri yok")?;
    let root = xml::parse(&src)?;
    let add = format!("<Override PartName=\"/{path}\" ContentType=\"{ct}\"/>");
    z.set("[Content_Types].xml", xml::splice(&src, vec![(root.inner.1, root.inner.1, add)]).into_bytes());
    Ok(())
}

fn ct_remove(z: &mut Zip, paths: &[String]) {
    let Some(src) = z.read_str("[Content_Types].xml") else { return };
    let Ok(root) = xml::parse(&src) else { return };
    let edits: Vec<_> = root.children.iter().filter(|c| c.attr("PartName").is_some_and(|p| paths.iter().any(|x| p.trim_start_matches('/') == x))).map(|c| (c.start, c.end, String::new())).collect();
    z.set("[Content_Types].xml", xml::splice(&src, edits).into_bytes());
}

fn free_part(z: &Zip, dir: &str, stem: &str) -> String {
    let mut n = 1;
    loop {
        let p = if dir.is_empty() { format!("{stem}s/{stem}{n}.xml") } else { format!("{dir}/{stem}s/{stem}{n}.xml") };
        if !z.has(&p) {
            return p;
        }
        n += 1;
    }
}

/// Grafiği kaldırılan parçayı ve ona bağlı (stil / renk) parçaları siler.
fn drop_part(z: &mut Zip, part: &str) {
    let deps: Vec<String> = xlsx::rels(z, part).into_values().map(|(_, p)| p).filter(|p| z.has(p)).collect();
    let mut gone = vec![part.to_string()];
    for d in deps {
        z.remove(&d);
        gone.push(d);
    }
    z.remove(part);
    z.remove(&zip::rels_path(part));
    ct_remove(z, &gone);
}

const AFTER_DRAWING: [&str; 9] = ["legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts", "extLst"];

/// Grafikleri değişen sayfanın çizimini günceller.
pub fn save_sheet(z: &mut Zip, book: &Book, here: usize) -> Result<(), String> {
    let sh = &book.sheets[here];
    let src = z.read_str(&sh.part).ok_or("sayfa okunamadı")?;
    let root = xml::parse(&src)?;
    let dp = match drawing_of(z, &sh.part, &root) {
        Some((_, p)) if z.has(&p) => p,
        _ if sh.charts.is_empty() => return Ok(()),
        _ => {
            if root.child("drawing").is_some() {
                return Err("çizim parçası bulunamadı".into());
            }
            let dir = sh.part.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let dir = dir.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let dp = free_part(z, dir, "drawing");
            z.set(&dp, format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<xdr:wsDr xmlns:xdr=\"{XDR_NS}\" xmlns:a=\"{A_NS}\"></xdr:wsDr>").into_bytes());
            ct_add(z, &dp, DRAWING_CT)?;
            let id = add_rel(z, &sh.part, DRAWING_REL, &dp)?;
            let tag = format!("<drawing xmlns:r=\"{R_NS}\" r:id=\"{id}\"/>");
            let at = AFTER_DRAWING.iter().find_map(|n| root.child(n)).map(|n| n.start).unwrap_or(root.inner.1);
            z.set(&sh.part, xml::splice(&src, vec![(at, at, tag)]).into_bytes());
            dp
        }
    };
    let dsrc = z.read_str(&dp).ok_or("çizim okunamadı")?;
    let droot = xml::parse(&dsrc)?;
    let drels = xlsx::rels(z, &dp);
    let mut edits = Vec::new();
    let mut kept = HashSet::new();
    let mut ids = Vec::new();
    droot.find_all("cNvPr", &mut ids);
    let mut next_id = ids.iter().filter_map(|n| n.attr("id").and_then(|v| v.parse::<u32>().ok())).max().unwrap_or(1) + 1;
    let mut removed = Vec::new();
    for a in droot.children.iter().filter(|c| c.local() == "twoCellAnchor") {
        let Some(rid) = a.find("chart").and_then(|c| c.attr("r:id").or_else(|| c.attr("id"))) else { continue };
        let Some((_, cp)) = drels.get(rid) else { continue };
        let Some((kind, title, series)) = z.read_str(cp).and_then(|s| parse_chart(&s)) else { continue };
        match sh.charts.iter().find(|c| c.part.as_deref() == Some(cp.as_str())) {
            Some(ch) => {
                kept.insert(cp.clone());
                if ch.kind != kind || ch.title != title || ch.series != series {
                    z.set(cp, chart_xml(book, here, ch).into_bytes());
                }
                if let (Some(f), Some(t)) = (a.child("from"), a.child("to")) {
                    if anchor_of(Some(f), &dsrc) != Some(ch.from) || anchor_of(Some(t), &dsrc) != Some(ch.to) {
                        edits.push((f.start, f.end, anchor_xml(&f.name, &ch.from)));
                        edits.push((t.start, t.end, anchor_xml(&t.name, &ch.to)));
                    }
                }
            }
            None => {
                edits.push((a.start, a.end, String::new()));
                removed.push((rid.to_string(), cp.clone()));
            }
        }
    }
    let mut add = String::new();
    for ch in sh.charts.iter().filter(|c| c.part.as_ref().is_none_or(|p| !kept.contains(p))) {
        let cp = free_part(z, dp.rsplit_once('/').and_then(|(d, _)| d.rsplit_once('/')).map(|(d, _)| d).unwrap_or(""), "chart");
        z.set(&cp, chart_xml(book, here, ch).into_bytes());
        ct_add(z, &cp, CHART_CT)?;
        let rid = add_rel(z, &dp, CHART_REL, &cp)?;
        add.push_str(&format!(
            "<xdr:twoCellAnchor xmlns:xdr=\"{XDR_NS}\" xmlns:a=\"{A_NS}\" editAs=\"oneCell\">{}{}<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{next_id}\" name=\"{} {}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"{C_NS}\"><c:chart xmlns:c=\"{C_NS}\" xmlns:r=\"{R_NS}\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>",
            anchor_xml("xdr:from", &ch.from),
            anchor_xml("xdr:to", &ch.to),
            escape(t!("Grafik", "Chart")),
            next_id - 1
        ));
        next_id += 1;
    }
    if !add.is_empty() {
        if droot.self_closing(&dsrc) {
            edits.push((droot.start, droot.end, format!("{}{add}</{}>", droot.open_tag(&dsrc), droot.name)));
        } else {
            edits.push((droot.inner.1, droot.inner.1, add));
        }
    }
    z.set(&dp, xml::splice(&dsrc, edits).into_bytes());
    for (rid, cp) in removed {
        remove_rel(z, &dp, &rid);
        drop_part(z, &cp);
    }
    Ok(())
}

// ---------------------------------------------------------------- çizim

/// Okunaklı eksen adımı: (alt, üst, adım).
fn ticks(lo: f64, hi: f64) -> (f64, f64, f64) {
    let (lo, hi) = (lo.min(0.0), hi.max(0.0));
    let (lo, hi) = if hi - lo < 1e-12 { (lo, lo + 1.0) } else { (lo, hi) };
    let raw = (hi - lo) / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let step = mag * if n <= 1.0 { 1.0 } else if n <= 2.0 { 2.0 } else if n <= 5.0 { 5.0 } else { 10.0 };
    ((lo / step + 1e-9).floor() * step, (hi / step - 1e-9).ceil() * step, step)
}

const INK: u32 = 0x595959;
const GRID: u32 = 0xD9D9D9;

pub fn paint<A: Clone>(p: &mut Painter<A>, box_: R, book: &Book, here: usize, ch: &Chart, zoom: f32) {
    let d = data(book, here, ch);
    p.round(box_, 3.0 * zoom, 0xFFFFFF, 1.0);
    p.outline(box_, 3.0 * zoom, GRID, 1.0);
    let z = zoom;
    let inner = R::new(box_.x + 10.0 * z, box_.y + 8.0 * z, box_.w - 20.0 * z, box_.h - 16.0 * z);
    if inner.w < 30.0 || inner.h < 30.0 {
        return;
    }
    unsafe {
        p.rt.PushAxisAlignedClip(&box_.d2d(), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let mut area = inner;
    // Başlık.
    let title = match &ch.title {
        Some(t) => t.clone(),
        None if d.series.len() == 1 => d.series[0].0.clone(),
        None => String::new(),
    };
    if !title.is_empty() {
        let h = 24.0 * z;
        p.text(&title, R::new(area.x, area.y, area.w, h), 14.0 * z, false, INK, 1.0, Align::Center);
        area.y += h + 4.0 * z;
        area.h -= h + 4.0 * z;
    }
    // Gösterge.
    let items: Vec<(String, u32)> = if ch.kind == Kind::Pie {
        d.cats.iter().enumerate().map(|(i, c)| (c.clone(), PALETTE[i % PALETTE.len()])).collect()
    } else if d.series.len() > 1 {
        d.series.iter().map(|s| (s.0.clone(), s.2)).collect()
    } else {
        Vec::new()
    };
    if !items.is_empty() {
        let fs = 11.0 * z;
        let lh = 18.0 * z;
        let widths: Vec<f32> = items.iter().map(|(s, _)| 14.0 * z + p.fonts.width(s, fs, false) + 12.0 * z).collect();
        let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
        let mut w = 0.0;
        for (i, iw) in widths.iter().enumerate() {
            if w + iw > area.w && !lines.last().unwrap().is_empty() {
                lines.push(Vec::new());
                w = 0.0;
            }
            lines.last_mut().unwrap().push(i);
            w += iw;
        }
        let lines: Vec<_> = lines.into_iter().take(3).collect();
        let total = lines.len() as f32 * lh;
        let mut y = area.bottom() - total;
        for line in &lines {
            let lw: f32 = line.iter().map(|i| widths[*i]).sum::<f32>() - 12.0 * z;
            let mut x = area.x + (area.w - lw).max(0.0) / 2.0;
            for i in line {
                let (s, c) = &items[*i];
                let sq = 8.0 * z;
                if ch.kind == Kind::Line {
                    p.fill(R::new(x, y + lh / 2.0 - 1.0 * z, sq + 2.0 * z, 2.2 * z), *c, 1.0);
                } else {
                    p.fill(R::new(x, y + (lh - sq) / 2.0, sq, sq), *c, 1.0);
                }
                p.text(s, R::new(x + 14.0 * z, y, widths[*i] - 14.0 * z, lh), fs, false, INK, 1.0, Align::Left);
                x += widths[*i];
            }
            y += lh;
        }
        area.h -= total + 6.0 * z;
    }
    if area.h > 20.0 && area.w > 20.0 {
        match ch.kind {
            Kind::Pie => paint_pie(p, area, &d, z),
            _ => paint_axes(p, area, &d, ch.kind, book, z),
        }
    }
    unsafe {
        p.rt.PopAxisAlignedClip();
    }
}

fn paint_pie<A: Clone>(p: &mut Painter<A>, area: R, d: &Data, z: f32) {
    let Some((_, vals, _)) = d.series.first() else { return };
    let vals: Vec<f64> = vals.iter().map(|v| v.unwrap_or(0.0).max(0.0)).collect();
    let sum: f64 = vals.iter().sum();
    if sum <= 0.0 {
        return;
    }
    let rad = (area.w.min(area.h) / 2.0 - 4.0 * z).max(4.0);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let mut a0 = -std::f64::consts::FRAC_PI_2;
    for (i, v) in vals.iter().enumerate() {
        if *v <= 0.0 {
            continue;
        }
        let sweep = v / sum * std::f64::consts::TAU;
        let steps = ((sweep / 0.04).ceil() as usize).max(2);
        let mut pts = vec![(cx, cy)];
        for k in 0..=steps {
            let a = a0 + sweep * k as f64 / steps as f64;
            pts.push((cx + rad * a.cos() as f32, cy + rad * a.sin() as f32));
        }
        p.poly(&pts, true, Some((PALETTE[i % PALETTE.len()], 1.0)), Some((0xFFFFFF, 1.0, 1.5 * z)));
        let pct = v / sum;
        if pct >= 0.04 && rad > 40.0 {
            let m = a0 + sweep / 2.0;
            let (lx, ly) = (cx + rad * 0.66 * m.cos() as f32, cy + rad * 0.66 * m.sin() as f32);
            let s = format!("{:.0}", pct * 100.0);
            let s = if carlui_core::lang::is_tr() { format!("%{s}") } else { format!("{s}%") };
            // Koyu kâğıtta renkler ters çevrilir: siyah orada beyaz görünür.
            let ink = if crate::paper::dark() { 0x000000 } else { 0xFFFFFF };
            p.text(&s, R::new(lx - 30.0 * z, ly - 9.0 * z, 60.0 * z, 18.0 * z), 11.0 * z, true, ink, 1.0, Align::Center);
        }
        a0 += sweep;
    }
}

fn paint_axes<A: Clone>(p: &mut Painter<A>, area: R, d: &Data, kind: Kind, book: &Book, z: f32) {
    let all: Vec<f64> = d.series.iter().flat_map(|s| s.1.iter().flatten().copied()).collect();
    if all.is_empty() || d.cats.is_empty() {
        return;
    }
    let lo = all.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = all.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (vmin, vmax, step) = ticks(lo, hi);
    let fs = 10.5 * z;
    let fmt = |v: f64| super::numfmt::format(if v.abs() < step * 1e-6 { 0.0 } else { v }, &d.fmt, book.date1904);
    let n_ticks = ((vmax - vmin) / step).round() as usize;
    let labels: Vec<(f64, String)> = (0..=n_ticks).map(|i| vmin + step * i as f64).map(|v| (v, fmt(v))).collect();
    let lab_w = labels.iter().map(|(_, s)| p.fonts.width(s, fs, false)).fold(0.0, f32::max) + 6.0 * z;
    let ncat = d.cats.len();
    let nser = d.series.len().max(1);
    let horizontal = kind == Kind::Bar;
    if !horizontal {
        // Değer ekseni solda, kategoriler altta.
        let plot = R::new(area.x + lab_w, area.y + 6.0 * z, (area.w - lab_w).max(1.0), (area.h - 6.0 * z - 20.0 * z).max(1.0));
        let y_of = |v: f64| plot.bottom() - ((v - vmin) / (vmax - vmin)) as f32 * plot.h;
        for (v, s) in &labels {
            let y = y_of(*v);
            p.fill(R::new(plot.x, y.round() - 0.5, plot.w, 1.0), GRID, 1.0);
            p.text(s, R::new(area.x, y - 9.0 * z, lab_w - 6.0 * z, 18.0 * z), fs, false, INK, 1.0, Align::Right);
        }
        let slot = plot.w / ncat as f32;
        let every = cat_every(p, &d.cats, fs, slot);
        for (i, c) in d.cats.iter().enumerate() {
            if i % every == 0 {
                p.text(c, R::new(plot.x + slot * i as f32 - slot * (every as f32 - 1.0) / 2.0, plot.bottom() + 2.0 * z, slot * every as f32, 18.0 * z), fs, false, INK, 1.0, Align::Center);
            }
        }
        let zero = y_of(0.0f64.clamp(vmin, vmax));
        if kind == Kind::Column {
            let bw = slot / (nser as f32 + 1.5);
            for (k, (_, vals, color)) in d.series.iter().enumerate() {
                for (i, v) in vals.iter().enumerate() {
                    let Some(v) = v else { continue };
                    let x = plot.x + slot * i as f32 + bw * 0.75 + bw * k as f32;
                    let y = y_of(*v);
                    p.fill(R::new(x, y.min(zero), bw.max(1.0), (y - zero).abs()), *color, 1.0);
                }
            }
        } else {
            for (_, vals, color) in &d.series {
                let mut run: Vec<(f32, f32)> = Vec::new();
                let mut runs = Vec::new();
                for (i, v) in vals.iter().enumerate() {
                    match v {
                        Some(v) => run.push((plot.x + slot * (i as f32 + 0.5), y_of(*v))),
                        None => runs.push(std::mem::take(&mut run)),
                    }
                }
                runs.push(run);
                for r in runs.iter().filter(|r| r.len() > 1) {
                    p.poly(r, false, None, Some((*color, 1.0, 2.25 * z)));
                }
                for (x, y) in runs.iter().flatten() {
                    let m = 3.0 * z;
                    p.round(R::new(x - m, y - m, m * 2.0, m * 2.0), m, *color, 1.0);
                }
            }
        }
        p.fill(R::new(plot.x, zero.round() - 0.5, plot.w, 1.0), 0xBFBFBF, 1.0);
    } else {
        // Çubuk: kategoriler solda (ilki altta), değerler altta.
        let cat_w = d.cats.iter().map(|c| p.fonts.width(c, fs, false)).fold(0.0, f32::max).min(area.w * 0.35) + 8.0 * z;
        let plot = R::new(area.x + cat_w, area.y + 4.0 * z, (area.w - cat_w - lab_w / 2.0).max(1.0), (area.h - 4.0 * z - 20.0 * z).max(1.0));
        let x_of = |v: f64| plot.x + ((v - vmin) / (vmax - vmin)) as f32 * plot.w;
        for (v, s) in &labels {
            let x = x_of(*v);
            p.fill(R::new(x.round() - 0.5, plot.y, 1.0, plot.h), GRID, 1.0);
            p.text(s, R::new(x - 40.0 * z, plot.bottom() + 2.0 * z, 80.0 * z, 18.0 * z), fs, false, INK, 1.0, Align::Center);
        }
        let slot = plot.h / ncat as f32;
        let every = ((14.0 * z / slot).ceil() as usize).max(1);
        for (i, c) in d.cats.iter().enumerate() {
            if i % every == 0 {
                let y = plot.bottom() - slot * (i as f32 + 0.5);
                p.text(c, R::new(area.x, y - 9.0 * z, cat_w - 6.0 * z, 18.0 * z), fs, false, INK, 1.0, Align::Right);
            }
        }
        let zero = x_of(0.0f64.clamp(vmin, vmax));
        let bh = slot / (nser as f32 + 1.5);
        for (k, (_, vals, color)) in d.series.iter().enumerate() {
            for (i, v) in vals.iter().enumerate() {
                let Some(v) = v else { continue };
                let y = plot.bottom() - slot * (i as f32 + 1.0) + bh * 0.75 + bh * (nser - 1 - k) as f32;
                let x = x_of(*v);
                p.fill(R::new(x.min(zero), y, (x - zero).abs(), bh.max(1.0)), *color, 1.0);
            }
        }
        p.fill(R::new(zero.round() - 0.5, plot.y, 1.0, plot.h), 0xBFBFBF, 1.0);
    }
}

/// Sığmayan kategori adlarında kaçta bir yazılacağı.
fn cat_every<A: Clone>(p: &Painter<A>, cats: &[String], fs: f32, slot: f32) -> usize {
    let w = cats.iter().map(|c| p.fonts.width(c, fs, false)).fold(0.0, f32::max) + 6.0;
    ((w / slot.max(1.0)).ceil() as usize).max(1)
}

// ---------------------------------------------------------------- görünüm

/// Tutamak boyu (piksel).
const HANDLE: f32 = 7.0;

impl SheetView {
    /// Sütunun ekrandaki sol kenarı (görünmüyorsa da hesaplanır).
    fn col_x(&self, c: u32) -> f32 {
        let (_, fc) = self.frozen();
        let mut x = self.geo.grid.x;
        if c < fc {
            return x + (0..c).map(|k| self.col_px(k)).sum::<f32>();
        }
        x += (0..fc).map(|k| self.col_px(k)).sum::<f32>();
        if c >= self.left {
            for k in self.left..c {
                x += self.col_px(k);
                if x > self.geo.grid.right() + 4000.0 {
                    break;
                }
            }
        } else {
            for k in c..self.left {
                x -= self.col_px(k);
                if x < self.geo.grid.x - 4000.0 {
                    break;
                }
            }
        }
        x
    }

    fn row_y(&self, r: u32) -> f32 {
        let (fr, _) = self.frozen();
        let mut y = self.geo.grid.y;
        if r < fr {
            return y + (0..r).map(|k| self.row_px(k)).sum::<f32>();
        }
        y += (0..fr).map(|k| self.row_px(k)).sum::<f32>();
        if r >= self.top {
            for k in self.top..r {
                y += self.row_px(k);
                if y > self.geo.grid.bottom() + 4000.0 {
                    break;
                }
            }
        } else {
            for k in r..self.top {
                y -= self.row_px(k);
                if y < self.geo.grid.y - 4000.0 {
                    break;
                }
            }
        }
        y
    }

    pub(super) fn chart_rect(&self, ch: &Chart) -> R {
        let z = self.zoom;
        let x0 = self.col_x(ch.from.c) + (ch.from.dx as f64 / EMU) as f32 * z;
        let y0 = self.row_y(ch.from.r) + (ch.from.dy as f64 / EMU) as f32 * z;
        let x1 = self.col_x(ch.to.c) + (ch.to.dx as f64 / EMU) as f32 * z;
        let y1 = self.row_y(ch.to.r) + (ch.to.dy as f64 / EMU) as f32 * z;
        R::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }

    fn picked(&self) -> Option<usize> {
        self.chart.filter(|(s, i)| *s == self.sh && *i < self.book.sheets[self.sh].charts.len()).map(|(_, i)| i)
    }

    pub(super) fn paint_charts(&self, p: &mut Painter<Act>) {
        let g = &self.geo.grid;
        let picked = self.picked();
        for (i, ch) in self.book.sheets[self.sh].charts.iter().enumerate() {
            let r = self.chart_rect(ch);
            if r.right() < g.x || r.x > g.right() || r.bottom() < g.y || r.y > g.bottom() {
                continue;
            }
            paint(p, r, &self.book, self.sh, ch, self.zoom);
            if picked == Some(i) {
                p.outline(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 3.0, super::grid::GREEN, 1.0);
                for (x, y) in corners(r) {
                    let h = R::new(x - HANDLE / 2.0, y - HANDLE / 2.0, HANDLE, HANDLE);
                    p.fill(h, 0xFFFFFF, 1.0);
                    p.outline(h, 0.0, super::grid::GREEN, 1.0);
                }
            }
        }
    }

    /// Noktadaki grafik ve sürüklenecek kenarlar (1 sol, 2 üst, 4 sağ, 8 alt; 15 taşı).
    fn chart_at(&self, pt: (f32, f32)) -> Option<(usize, u8)> {
        if !self.geo.grid.contains(pt) {
            return None;
        }
        let charts = &self.book.sheets[self.sh].charts;
        if let Some(i) = self.picked() {
            let r = self.chart_rect(&charts[i]);
            for (k, (x, y)) in corners(r).into_iter().enumerate() {
                if (pt.0 - x).abs() <= HANDLE && (pt.1 - y).abs() <= HANDLE {
                    return Some((i, [3, 6, 9, 12][k]));
                }
            }
        }
        (0..charts.len()).rev().find(|i| self.chart_rect(&charts[*i]).contains(pt)).map(|i| (i, 15))
    }

    /// Grafiğe tıklandıysa seçer ve sürüklemeyi başlatır.
    pub(super) fn chart_press(&mut self, double: bool, pt: (f32, f32)) -> bool {
        let Some((i, edges)) = self.chart_at(pt) else {
            self.chart = None;
            return false;
        };
        if !self.commit() {
            return true;
        }
        self.chart = Some((self.sh, i));
        if double {
            self.chart_edit_menu(i);
            return true;
        }
        let ch = &self.book.sheets[self.sh].charts[i];
        self.chart_undo = Some(Undo { sheet: self.sh, cells: Vec::new(), sheets: Some(Box::new(self.book.sheets.clone())) });
        self.drag = Drag::Chart { i, edges, pt0: pt, from0: ch.from, to0: ch.to };
        true
    }

    pub(super) fn chart_drag(&mut self, i: usize, edges: u8, pt0: (f32, f32), from0: Anchor, to0: Anchor, pt: (f32, f32)) {
        let z = self.zoom as f64;
        let (dx, dy) = ((pt.0 - pt0.0) as f64 / z, (pt.1 - pt0.1) as f64 / z);
        let s = &self.book.sheets[self.sh];
        let mut from = from0;
        let mut to = to0;
        if edges & 1 != 0 {
            from = shift_x(s, from, dx);
        }
        if edges & 2 != 0 {
            from = shift_y(s, from, dy);
        }
        if edges & 4 != 0 {
            to = shift_x(s, to, dx);
        }
        if edges & 8 != 0 {
            to = shift_y(s, to, dy);
        }
        let (w, h) = span(s, from, to);
        if w < 80.0 || h < 60.0 {
            return;
        }
        let ch = &mut self.book.sheets[self.sh].charts[i];
        if ch.from != from || ch.to != to {
            ch.from = from;
            ch.to = to;
        }
    }

    pub(super) fn chart_drop(&mut self) {
        let Some(u) = self.chart_undo.take() else { return };
        let moved = u.sheets.as_ref().is_some_and(|old| old[self.sh].charts != self.book.sheets[self.sh].charts);
        if moved {
            self.book.sheets[self.sh].charts_dirty = true;
            self.push(u);
        }
    }

    /// Grafikler üzerinde geri alınabilir değişiklik.
    fn chart_change(&mut self, f: impl FnOnce(&mut Vec<Chart>)) {
        let u = Undo { sheet: self.sh, cells: Vec::new(), sheets: Some(Box::new(self.book.sheets.clone())) };
        let before = self.book.sheets[self.sh].charts.clone();
        let s = &mut self.book.sheets[self.sh];
        f(&mut s.charts);
        if s.charts != before {
            s.charts_dirty = true;
            self.push(u);
        }
    }

    pub(super) fn chart_key(&mut self, vk: u16) -> bool {
        let Some(i) = self.picked() else { return false };
        match vk {
            0x2E | 0x08 => {
                self.chart_change(|c| {
                    c.remove(i);
                });
                self.chart = None;
                true
            }
            0x1B => {
                self.chart = None;
                true
            }
            _ => {
                self.chart = None;
                false
            }
        }
    }

    pub(super) fn chart_right(&mut self, pt: (f32, f32)) -> bool {
        let Some((i, _)) = self.chart_at(pt) else { return false };
        if !self.commit() {
            return true;
        }
        self.chart = Some((self.sh, i));
        self.chart_edit_menu(i);
        true
    }

    fn kind_rows(&self, cur: Option<Kind>) -> Vec<Row> {
        let item = |id: usize, text: &str, g: char, k: Kind| Row::Item { id, text: if cur == Some(k) { format!("{text}  ✓") } else { text.into() }, icon: Icon::Glyph(g, None) };
        vec![
            item(1, t!("Sütun", "Column"), '\u{E9D2}', Kind::Column),
            item(2, t!("Çubuk", "Bar"), '\u{E8FD}', Kind::Bar),
            item(3, t!("Çizgi", "Line"), '\u{E9D9}', Kind::Line),
            item(4, t!("Pasta", "Pie"), '\u{EB05}', Kind::Pie),
        ]
    }

    fn chart_edit_menu(&mut self, i: usize) {
        let cur = self.book.sheets[self.sh].charts[i].kind;
        let mut rows = vec![Row::Header(t!("Grafik türü", "Chart type").into())];
        rows.extend(self.kind_rows(Some(cur)));
        rows.push(Row::Sep);
        rows.push(Row::Item { id: 10, text: t!("Başlık…", "Title…").into(), icon: Icon::Glyph('\u{E8D2}', None) });
        rows.push(Row::Item { id: 11, text: t!("Grafiği sil", "Delete chart").into(), icon: Icon::Glyph('\u{E74D}', None) });
        let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) else { return };
        match id {
            1..=4 => {
                let k = [Kind::Column, Kind::Bar, Kind::Line, Kind::Pie][id - 1];
                self.chart_change(|c| c[i].kind = k);
            }
            10 => {
                let ch = &self.book.sheets[self.sh].charts[i];
                let cur = match &ch.title {
                    Some(t) => t.clone(),
                    None => data(&self.book, self.sh, ch).series.first().filter(|_| ch.series.len() == 1).map(|s| s.0.clone()).unwrap_or_default(),
                };
                self.ask(AskFor::ChartTitle(i), t!("Grafik başlığı", "Chart title"), &[(t!("Başlık", "Title"), &cur)]);
            }
            11 => {
                self.chart_change(|c| {
                    c.remove(i);
                });
                self.chart = None;
            }
            _ => {}
        }
    }

    pub(super) fn chart_title(&mut self, i: usize, vals: &[String]) -> Result<(), String> {
        let t = vals.first().map(|s| s.trim().to_string()).unwrap_or_default();
        if i < self.book.sheets[self.sh].charts.len() {
            self.chart_change(|c| c[i].title = Some(t));
        }
        Ok(())
    }

    /// Araç çubuğundaki "grafik ekle".
    pub(super) fn chart_menu(&mut self) {
        if !self.commit() {
            return;
        }
        let mut rows = vec![Row::Header(t!("Grafik ekle", "Insert chart").into())];
        rows.extend(self.kind_rows(None));
        let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) else { return };
        let Some(kind) = [Kind::Column, Kind::Bar, Kind::Line, Kind::Pie].get(id.wrapping_sub(1)).copied() else { return };
        let (a, b) = self.sel_used();
        let (a, b) = if a == b { region(&self.book.sheets[self.sh], a) } else { (a, b) };
        match from_selection(&self.book, self.sh, a, b, kind) {
            Some(ch) => {
                let n = self.book.sheets[self.sh].charts.len();
                self.chart_change(|c| c.push(ch));
                self.chart = Some((self.sh, n));
                let r = self.chart_rect(&self.book.sheets[self.sh].charts[n]);
                if r.right() > self.geo.grid.right() {
                    let c = self.book.sheets[self.sh].charts[n].from.c;
                    self.left = c.saturating_sub(2).max(self.left);
                }
            }
            None => app::toast(t!("Grafik için sayı içeren bir aralık seçin", "Select a range that contains numbers")),
        }
    }
}

fn corners(r: R) -> [(f32, f32); 4] {
    [(r.x, r.y), (r.right(), r.y), (r.x, r.bottom()), (r.right(), r.bottom())]
}

#[allow(dead_code)]
fn _unused(_: HashMap<(), ()>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_parse_and_ref() {
        let r = Rng::parse("'Sat''is'!$B$2:$B$13").unwrap();
        assert_eq!((r.sheet.as_deref(), r.r0, r.c0, r.r1, r.c1), (Some("Sat'is"), 1, 1, 12, 1));
        assert_eq!(r.to_ref("x"), "'Sat''is'!$B$2:$B$13");
        let r = Rng::parse("Sheet1!A1").unwrap();
        assert_eq!(r.to_ref("x"), "'Sheet1'!$A$1");
        assert!(Rng::parse("(Sheet1!A1,Sheet1!A3)").is_none());
    }

    #[test]
    fn rel_targets() {
        assert_eq!(rel_target("xl/drawings/drawing1.xml", "xl/charts/chart1.xml"), "../charts/chart1.xml");
        assert_eq!(rel_target("xl/worksheets/sheet1.xml", "xl/drawings/drawing1.xml"), "../drawings/drawing1.xml");
    }

    #[test]
    fn xlsx_roundtrip() {
        let _lang = crate::test_lang("en");
        let mut b = Book::new_blank();
        for (r, row) in [["Ay", "Gelir", "Gider"], ["Oca", "10", "4"], ["Şub", "12", "6"], ["Mar", "9", "7"]].iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                b.set_input(0, r as u32, c as u32, v);
            }
        }
        let ch = from_selection(&b, 0, (0, 0), (3, 2), Kind::Column).unwrap();
        assert_eq!(ch.series.len(), 2);
        assert_eq!(ch.series[0].cat, Some(Rng::new("Sheet1", 1, 0, 3, 0)));
        b.sheets[0].charts.push(ch);
        b.sheets[0].charts_dirty = true;
        let bytes = xlsx::save(&mut b).unwrap();
        let z = Zip::parse(&bytes).unwrap();
        assert!(z.has("xl/charts/chart1.xml") && z.has("xl/drawings/drawing1.xml"));
        assert_eq!(b.sheets[0].charts.len(), 1);
        let d = data(&b, 0, &b.sheets[0].charts[0]);
        assert_eq!(d.cats, vec!["Oca", "Şub", "Mar"]);
        assert_eq!(d.series[1].0, "Gider");
        assert_eq!(d.series[0].1, vec![Some(10.0), Some(12.0), Some(9.0)]);
        // Tür ve konum değişir; parça sayısı aynı kalır.
        b.sheets[0].charts[0].kind = Kind::Line;
        b.sheets[0].charts[0].from.c += 1;
        b.sheets[0].charts[0].title = Some("Özet".into());
        b.sheets[0].charts_dirty = true;
        let bytes = xlsx::save(&mut b).unwrap();
        let z = Zip::parse(&bytes).unwrap();
        assert!(!z.has("xl/charts/chart2.xml"));
        let c = &b.sheets[0].charts[0];
        assert_eq!((c.kind, c.title.as_deref(), c.from.c), (Kind::Line, Some("Özet"), 5));
        // Satır ekleyince aralıklar kayar.
        b.shift_lines(0, true, 0, 1);
        assert_eq!(b.sheets[0].charts[0].series[0].val.r0, 2);
        // Silinince parçalar da gider.
        b.sheets[0].charts.clear();
        b.sheets[0].charts_dirty = true;
        let bytes = xlsx::save(&mut b).unwrap();
        let z = Zip::parse(&bytes).unwrap();
        assert!(!z.has("xl/charts/chart1.xml"));
        assert!(!z.read_str("[Content_Types].xml").unwrap().contains("chart"));
    }

    #[test]
    fn nice_ticks() {
        assert_eq!(ticks(3.0, 97.0), (0.0, 100.0, 20.0));
        assert_eq!(ticks(-12.0, 40.0), (-20.0, 40.0, 20.0));
    }
}
