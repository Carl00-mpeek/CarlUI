//! Bu modül "xlsx dosyasını kitaba okuyalım: stiller, ortak metinler, sayfalar" sorununu
//! çözüyor.

use super::*;

fn argb(v: &str) -> Option<u32> {
    let v = v.trim();
    let v = if v.len() == 8 { &v[2..] } else { v };
    u32::from_str_radix(v, 16).ok()
}

fn load_styles(src: &str, book: &mut Book) {
    let Ok(root) = xml::parse(src) else { return };
    let mut custom: HashMap<u32, String> = HashMap::new();
    if let Some(nf) = root.child("numFmts") {
        for f in nf.children_named("numFmt") {
            if let (Some(id), Some(code)) = (f.attr("numFmtId").and_then(|x| x.parse().ok()), f.attr("formatCode")) {
                custom.insert(id, code.to_string());
            }
        }
    }
    let fonts: Vec<(bool, bool, Option<u32>)> = root
        .child("fonts")
        .map(|f| {
            f.children_named("font")
                .map(|x| {
                    let on = |n: &str| x.child(n).is_some_and(|b| b.attr("val").is_none_or(|v| v != "0" && v != "false"));
                    (on("b"), on("i"), x.child("color").and_then(|c| c.attr("rgb")).and_then(argb))
                })
                .collect()
        })
        .unwrap_or_default();
    let fills: Vec<Option<u32>> = root
        .child("fills")
        .map(|f| {
            f.children_named("fill")
                .map(|x| {
                    let p = x.child("patternFill")?;
                    if p.attr("patternType") != Some("solid") {
                        return None;
                    }
                    p.child("fgColor").and_then(|c| c.attr("rgb")).and_then(argb)
                })
                .collect()
        })
        .unwrap_or_default();
    book.numfmt.clear();
    book.looks.clear();
    if let Some(xfs) = root.child("cellXfs") {
        for xf in xfs.children_named("xf") {
            let id: u32 = xf.attr("numFmtId").and_then(|x| x.parse().ok()).unwrap_or(0);
            let code = custom.get(&id).cloned().or_else(|| numfmt::builtin(id).map(String::from)).unwrap_or_else(|| "General".into());
            book.numfmt.push(code);
            let font = xf.attr("fontId").and_then(|x| x.parse::<usize>().ok()).and_then(|i| fonts.get(i).copied()).unwrap_or_default();
            let fill = xf.attr("fillId").and_then(|x| x.parse::<usize>().ok()).and_then(|i| fills.get(i).copied()).flatten();
            let al = xf.child("alignment");
            let align = match al.and_then(|a| a.attr("horizontal")) {
                Some("left") => 1,
                Some("center") | Some("centerContinuous") => 2,
                Some("right") => 3,
                _ => 0,
            };
            book.looks.push(Look { bold: font.0, italic: font.1, color: font.2, fill, align, wrap: al.and_then(|a| a.attr("wrapText")).is_some_and(|v| v == "1" || v == "true") });
        }
    }
    if book.numfmt.is_empty() {
        book.numfmt.push("General".into());
        book.looks.push(Look::default());
    }
    book.xf_base = book.numfmt.len();
}

fn shared_strings(src: &str) -> Vec<String> {
    let Ok(root) = xml::parse(src) else { return Vec::new() };
    root.children_named("si")
        .map(|si| {
            // Fonetik (rPh) metni hariç: doğrudan t ve r/t.
            let mut s = String::new();
            for c in &si.children {
                match c.local() {
                    "t" => s.push_str(&c.text(src)),
                    "r" => {
                        if let Some(t) = c.child("t") {
                            s.push_str(&t.text(src));
                        }
                    }
                    _ => {}
                }
            }
            s
        })
        .collect()
}

pub(super) fn load_sheet(src: &str, sst: &[String], sh: &mut Sheet, dxfs: &[cf::Fx]) {
    let Ok(root) = xml::parse(src) else { return };
    sh.cf = cf::load(&root, src, dxfs);
    sh.valid = crate::sheet::valid::load(&root, src);
    sh.page = crate::sheet::page::load(&root, src);
    if let Some(cols) = root.child("cols") {
        for c in cols.children_named("col") {
            let (Some(a), Some(b)) = (c.attr("min").and_then(|x| x.parse::<u32>().ok()), c.attr("max").and_then(|x| x.parse::<u32>().ok())) else { continue };
            if let Some(w) = c.attr("width").and_then(|x| x.parse::<f32>().ok()) {
                for i in a.saturating_sub(1)..b.min(16384) {
                    sh.col_w.insert(i, w);
                }
            }
        }
    }
    let Some(data) = root.child("sheetData") else { return };
    // Paylaşılan formül ana hücreleri: si → (satır, sütun, formül).
    let mut masters: HashMap<u32, (u32, u32, String)> = HashMap::new();
    let mut followers: Vec<((u32, u32), u32)> = Vec::new();
    let mut next_row = 0u32;
    for row in data.children_named("row") {
        let r = row.attr("r").and_then(|x| x.parse::<u32>().ok()).map(|x| x - 1).unwrap_or(next_row);
        next_row = r + 1;
        let open = strip_spans(&row.open_tag(src));
        sh.rows.insert(r, open);
        if let Some(h) = row.attr("ht").and_then(|x| x.parse::<f32>().ok()) {
            if row.attr("customHeight").is_some_and(|v| v == "1" || v == "true") {
                sh.row_h.insert(r, h);
            }
        }
        let mut next_col = 0u32;
        for c in row.children_named("c") {
            let (col, rr) = match c.attr("r").and_then(formula::parse_ref) {
                Some((col, rr, _, _)) => (col, rr),
                None => (next_col, r),
            };
            next_col = col + 1;
            let t = c.attr("t").unwrap_or("n");
            let v = c.child("v").map(|v| v.text(src));
            let val = match (t, v) {
                ("s", Some(i)) => i.trim().parse::<usize>().ok().and_then(|i| sst.get(i)).map(|s| Val::Str(s.clone())).unwrap_or_default(),
                ("str", Some(s)) => Val::Str(s),
                ("inlineStr", _) => Val::Str(c.child("is").map(|is| is.all_text(src, "t")).unwrap_or_default()),
                ("b", Some(b)) => Val::Bool(b.trim() == "1"),
                ("e", Some(e)) => Val::Err(e),
                ("d", Some(d)) => iso_date(&d).map(Val::Num).unwrap_or(Val::Str(d)),
                (_, Some(n)) => n.trim().parse::<f64>().map(Val::Num).unwrap_or(Val::Str(n)),
                _ => Val::Empty,
            };
            let mut cell = Cell { v: val, s: c.attr("s").and_then(|x| x.parse().ok()).unwrap_or(0), raw: Some(c.raw(src).to_string()), ..Default::default() };
            if let Some(f) = c.child("f") {
                let text = formula::from_file(&f.text(src));
                if f.attr("t") == Some("shared") {
                    let si: u32 = f.attr("si").and_then(|x| x.parse().ok()).unwrap_or(0);
                    cell.si = Some(si);
                    if !text.trim().is_empty() {
                        masters.insert(si, (rr, col, text.clone()));
                        cell.f = Some(text);
                    } else {
                        followers.push(((rr, col), si));
                    }
                } else if (f.attr("t") != Some("array") || !text.is_empty()) && !text.trim().is_empty() {
                    cell.f = Some(text);
                }
            }
            sh.cells.insert((rr, col), cell);
        }
    }
    for ((r, c), si) in followers {
        if let Some((mr, mc, f)) = masters.get(&si) {
            let shifted = formula::shift(f, r as i64 - *mr as i64, c as i64 - *mc as i64);
            if let Some(cell) = sh.cells.get_mut(&(r, c)) {
                cell.f = Some(shifted);
            }
        }
    }
}

fn iso_date(s: &str) -> Option<f64> {
    let d = s.get(0..10)?;
    let p: Vec<&str> = d.split('-').collect();
    if p.len() != 3 {
        return None;
    }
    let mut v = numfmt::serial(p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?);
    if let Some(t) = s.get(11..19) {
        let q: Vec<f64> = t.split(':').filter_map(|x| x.parse().ok()).collect();
        if q.len() == 3 {
            v += (q[0] * 3600.0 + q[1] * 60.0 + q[2]) / 86400.0;
        }
    }
    Some(v)
}

fn strip_spans(open: &str) -> String {
    // spans yalnızca bir ipucu; satırdaki hücreler değişebileceği için atılır.
    if let Some(i) = open.find(" spans=\"") {
        if let Some(j) = open[i + 8..].find('"') {
            return format!("{}{}", &open[..i], &open[i + 9 + j..]);
        }
    }
    open.to_string()
}

pub fn load(bytes: &[u8]) -> Result<Book, String> {
    let z = Zip::parse(bytes).map_err(|e| e.to_string())?;
    let wb_part = workbook_part(&z);
    let wb = z.read_str(&wb_part).ok_or("workbook.xml yok")?;
    let root = xml::parse(&wb)?;
    let mut book = Book { kind: Some(Kind::Xlsx), ..Default::default() };
    book.date1904 = root.child("workbookPr").and_then(|p| p.attr("date1904")).is_some_and(|v| v == "1" || v == "true");
    let rel = rels(&z, &wb_part);
    let find_rel = |suffix: &str| rel.values().find(|(t, _)| t.ends_with(suffix)).map(|(_, p)| p.clone());
    let mut dxfs = Vec::new();
    if let Some(s) = find_rel("/styles").and_then(|p| z.read_str(&p)) {
        load_styles(&s, &mut book);
        if let Ok(root) = xml::parse(&s) {
            dxfs = cf::load_dxfs(&root);
        }
    } else {
        book.numfmt.push("General".into());
        book.looks.push(Look::default());
        book.xf_base = 1;
    }
    let sst = find_rel("/sharedStrings").and_then(|p| z.read_str(&p)).map(|s| shared_strings(&s)).unwrap_or_default();
    // Dosyadaki sayfa sırası → kitaptaki sayfa.
    let mut pos = Vec::new();
    if let Some(sheets) = root.child("sheets") {
        for s in sheets.children_named("sheet") {
            pos.push(None);
            let name = s.attr("name").unwrap_or("?").to_string();
            let Some((ty, part)) = s.attr("r:id").or_else(|| s.attr("id")).and_then(|id| rel.get(id)) else { continue };
            if !ty.ends_with("/worksheet") {
                // Grafik sayfası vb.: gösterilmez ama dosyada kalır.
                continue;
            }
            let mut sh = Sheet::new(&name);
            sh.part = part.clone();
            if let Some(src) = z.read_str(part) {
                load_sheet(&src, &sst, &mut sh, &dxfs);
                sh.charts = crate::sheet::chart::load(&z, part, &src);
            }
            *pos.last_mut().unwrap() = Some(book.sheets.len());
            book.sheets.push(sh);
        }
    }
    book.names = crate::sheet::names::load(&root, &wb, &pos);
    if book.sheets.is_empty() {
        return Err("sayfa yok".into());
    }
    book.zip = Some(z);
    book.recalc_quiet();
    Ok(book)
}

impl Book {
    /// Açılışta hesaplama: değer değişse bile hücreler "kirli" sayılmaz
    /// (dosya hiç dokunulmadan kaydedilirse aynı kalsın).
    pub fn recalc_quiet(&mut self) {
        let before: Vec<_> = self.sheets.iter().map(|s| s.dirty.clone()).collect();
        type Raws = Vec<((u32, u32), Option<String>)>;
        let raws: Vec<Raws> = self.sheets.iter().map(|s| s.cells.iter().filter(|(_, c)| c.f.is_some()).map(|(k, c)| (*k, c.raw.clone())).collect()).collect();
        self.recalc();
        for (i, s) in self.sheets.iter_mut().enumerate() {
            s.dirty = before[i].clone();
            for (k, raw) in &raws[i] {
                if let Some(c) = s.cells.get_mut(k) {
                    c.raw = raw.clone();
                }
            }
        }
    }
}
