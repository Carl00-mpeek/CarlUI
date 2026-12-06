//! Bu modül "veri doğrulama ve yinelenenleri kaldırma nasıl kullanılsın"
//! sorununu çözüyor: Veri menüsü, kural panelleri, hücrenin yanındaki açılır
//! liste oku, bilgi notu ve geçersiz hücrelerin daire içine alınması. Kuralların
//! kendisi `valid`te.

use super::{
    ask::AskFor,
    cf, formula, general,
    grid::{Geo, GREEN},
    numfmt, parse_date, parse_input, say,
    valid::{self, Rule},
    view::{cursor, SheetView},
    Cell, Val,
};
use crate::app::{self, Act};
use carlui_core::t;
use carlui_ui::{
    glassmenu::{self, Icon, Row},
    paint::{self, Align, Painter, R},
};

const INK: u32 = 0x1F1F1F;
const RED: u32 = 0xD13438;

const LIST: usize = 1;
const CUSTOM: usize = 6;

/// Menüdeki kural türü → dosyadaki adı.
fn kind_name(id: usize) -> &'static str {
    ["", "list", "whole", "decimal", "date", "textLength", "custom"][id.min(6)]
}

/// Sınır alanına yazılanı formüle çevirir (`=` ile başlayan olduğu gibi formüldür).
fn bound(kind: &str, s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    if s.starts_with('=') {
        return own_formula(s);
    }
    let n = match (kind, parse_date(s), parse_input(s)) {
        ("date", Some(d), _) => d,
        (_, _, Val::Num(n)) => n,
        ("date", ..) => return Err(t!("Tarih yazın: 31.12.2026", "Enter a date: 31.12.2026").into()),
        _ => return Err(t!("Bir sayı yazın", "Enter a number").into()),
    };
    if n.fract() != 0.0 && matches!(kind, "whole" | "textLength") {
        return Err(t!("Tam sayı yazın", "Enter a whole number").into());
    }
    Ok(n.to_string())
}

fn own_formula(s: &str) -> Result<String, String> {
    let f = formula::normalize(s.trim_start_matches('=').trim());
    match formula::parse(&f) {
        Ok(_) => Ok(f),
        Err(_) => Err(t!("Formül anlaşılamadı", "Can't read the formula").into()),
    }
}

/// En az / en çok → (işleç, formül1, formül2).
fn limits(kind: &str, lo: &str, hi: &str) -> Result<(&'static str, String, String), String> {
    let (a, b) = (bound(kind, lo)?, bound(kind, hi)?);
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Err(t!("En az bir sınır yazın", "Enter at least one limit").into()),
        (false, true) => Ok(("greaterThanOrEqual", a, b)),
        (true, false) => Ok(("lessThanOrEqual", b, a)),
        _ => match (a.parse::<f64>(), b.parse::<f64>()) {
            (Ok(x), Ok(y)) if x > y => Err(t!("En az, en çoktan büyük", "Min is above max").into()),
            _ => Ok(("between", a, b)),
        },
    }
}

/// Liste alanı: `=A1:A5` aralığı ya da `;` (yoksa `,`) ile ayrılmış seçenekler.
fn list_source(s: &str) -> Result<String, String> {
    if s.starts_with('=') {
        let f = own_formula(s)?;
        return match formula::parse(&f) {
            Ok(formula::Expr::Ref(..) | formula::Expr::Range(..)) => Ok(formula::absolute(&f)),
            _ => Err(t!("Aralık yazın: =A1:A5", "Enter a range: =A1:A5").into()),
        };
    }
    let items: Vec<&str> = s.split(if s.contains(';') { ';' } else { ',' }).map(str::trim).filter(|x| !x.is_empty()).collect();
    if items.is_empty() {
        return Err(t!("Seçenekleri yazın", "Enter the options").into());
    }
    if items.iter().any(|x| x.contains(',')) {
        return Err(t!("Seçenekte virgül olamaz", "Options can't contain commas").into());
    }
    let joined = items.join(",");
    if joined.encode_utf16().count() > 255 {
        return Err(t!("Çok uzun; =A1:A50 kullanın", "Too long; use =A1:A50").into());
    }
    Ok(format!("\"{}\"", joined.replace('"', "\"\"")))
}

/// "A:C", "A, C" → sütunlar; aralığın dışına çıkan ya da anlaşılmayan için None.
fn parse_cols(s: &str, lo: u32, hi: u32) -> Option<Vec<u32>> {
    let mut out = std::collections::BTreeSet::new();
    let one = |x: &str| formula::col_from(&x.trim().to_ascii_uppercase()).filter(|c| (lo..=hi).contains(c));
    for part in s.split([',', ';', ' ']).filter(|x| !x.trim().is_empty()) {
        let (a, b) = part.split_once(':').unwrap_or((part, part));
        let (a, b) = (one(a)?, one(b)?);
        out.extend(a.min(b)..=a.max(b));
    }
    (!out.is_empty()).then(|| out.into_iter().collect())
}

impl SheetView {
    pub(super) fn data_menu(&mut self) {
        if !self.commit() {
            return;
        }
        let area = self.sel();
        let any = self.book.sheets[self.sh].valid.iter().any(|r| r.areas.iter().any(|x| cf::subtract(*x, area) != [*x]));
        let cur = valid::rule_at(&self.book, self.sh, self.act.0, self.act.1).map(|r| r.kind().to_string()).unwrap_or_default();
        let item = |id: usize, text: &str, g: char| {
            let on = id <= CUSTOM && kind_name(id) == cur;
            Row::Item { id, text: text.into(), icon: Icon::Glyph(if on { '\u{E73E}' } else { g }, on.then_some(GREEN)) }
        };
        let mut rows = vec![
            Row::Header(t!("Yalnızca şunlar yazılabilsin", "Allow only").into()),
            item(LIST, t!("Açılır liste…", "Drop-down list…"), '\u{E8FD}'),
            item(2, t!("Tam sayı…", "Whole number…"), '\u{E8EF}'),
            item(3, t!("Ondalık sayı…", "Decimal number…"), '\u{E8EF}'),
            item(4, t!("Tarih…", "Date…"), '\u{E787}'),
            item(5, t!("Metin uzunluğu…", "Text length…"), '\u{E8D2}'),
            item(CUSTOM, t!("Özel formül…", "Custom formula…"), '\u{E943}'),
            Row::Sep,
            item(10, if self.circles { t!("Daireleri kaldır", "Clear circles") } else { t!("Geçersiz verileri daire içine al", "Circle invalid data") }, '\u{EA3A}'),
        ];
        if any {
            rows.push(item(11, t!("Seçimin doğrulamasını temizle", "Clear validation from selection"), '\u{E894}'));
        }
        rows.push(Row::Sep);
        rows.push(item(12, t!("Yinelenenleri kaldır…", "Remove duplicates…"), '\u{E8C8}'));
        rows.push(Row::Sep);
        rows.push(item(13, t!("Metni sütunlara böl…", "Text to columns…"), '\u{E8E9}'));
        rows.push(item(14, t!("Fazla boşlukları temizle", "Clean extra spaces"), '\u{E894}'));
        rows.push(item(15, t!("Metin duran sayıları sayıya çevir", "Convert text to numbers"), '\u{E8EF}'));
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(id @ LIST..=CUSTOM) => self.valid_ask(id),
            Some(10) => self.toggle_circles(),
            Some(11) => self.valid_change(|v| valid::set(v, area, None)),
            Some(12) => self.dups_ask(),
            Some(13) => self.split_menu(),
            Some(14) => self.tidy_sel(),
            Some(15) => self.numbers_sel(),
            _ => {}
        }
    }

    fn toggle_circles(&mut self) {
        self.circles = !self.circles;
        if !self.circles {
            return;
        }
        let n = self.book.sheets[self.sh].cells.keys().filter(|(r, c)| valid::broken(&self.book, self.sh, *r, *c).is_some()).count();
        if n == 0 {
            self.circles = false;
            app::toast(t!("Kurala uymayan veri yok", "No invalid data"));
        } else {
            app::note(say(format!("{n} hücre kurala uymuyor"), format!("{n} cells break a rule")));
        }
    }

    /// Kural değişikliği: geri alınabilir, kaydederken yazılır.
    fn valid_change(&mut self, f: impl FnOnce(&mut Vec<Rule>)) {
        let u = self.book.snapshot_all(self.sh);
        let s = &mut self.book.sheets[self.sh];
        let before = s.valid.clone();
        f(&mut s.valid);
        if s.valid != before {
            s.valid_dirty = true;
            self.push(u);
        }
    }

    /// Kural panelini açar; etkin hücrede aynı türden kural varsa onunla doldurur.
    fn valid_ask(&mut self, id: usize) {
        let kind = kind_name(id);
        let (r, c) = self.act;
        let rule = valid::rule_at(&self.book, self.sh, r, c).filter(|x| x.kind() == kind).cloned().unwrap_or_default();
        let date1904 = self.book.date1904;
        let show = |f: &str| match f.parse::<f64>() {
            _ if f.is_empty() => String::new(),
            Ok(n) if kind == "date" => {
                let (y, m, d) = numfmt::ymd(n, date1904);
                format!("{d:02}.{m:02}.{y}")
            }
            Ok(n) => general(n),
            Err(_) => format!("={}", rule.at(f, r, c)),
        };
        let (title, mut fields) = match id {
            LIST => {
                let v = valid::literal(&rule.f1).map(|l| l.split(',').map(str::trim).collect::<Vec<_>>().join("; ")).unwrap_or_else(|| show(&rule.f1));
                (t!("Liste (Evet; Hayır ya da =A1:A5)", "List (Yes; No or =A1:A5)"), vec![(t!("Seçenekler", "Options"), v)])
            }
            CUSTOM => (t!("Formül DOĞRU verirse kabul edilir", "Allowed when the formula is TRUE"), vec![(t!("Formül", "Formula"), show(&rule.f1))]),
            _ => {
                let (lo, hi) = match rule.op() {
                    "between" => (show(&rule.f1), show(&rule.f2)),
                    "equal" => (show(&rule.f1), show(&rule.f1)),
                    "greaterThanOrEqual" => (show(&rule.f1), String::new()),
                    "lessThanOrEqual" => (String::new(), show(&rule.f1)),
                    _ => Default::default(),
                };
                let title = match id {
                    2 => t!("Tam sayı sınırları", "Whole number limits"),
                    3 => t!("Ondalık sayı sınırları", "Decimal limits"),
                    4 => t!("Tarih sınırları", "Date limits"),
                    _ => t!("Karakter sayısı sınırları", "Text length limits"),
                };
                (title, vec![(t!("En az", "Minimum"), lo), (t!("En çok", "Maximum"), hi)])
            }
        };
        fields.push((t!("Bilgi notu", "Input message"), rule.attr("prompt").replace('\n', " ")));
        fields.push((t!("Hata iletisi", "Error message"), rule.attr("error").replace('\n', " ")));
        let refs: Vec<(&str, &str)> = fields.iter().map(|(l, v)| (*l, v.as_str())).collect();
        self.ask(AskFor::Valid(id), title, &refs);
    }

    pub(super) fn valid_apply(&mut self, id: usize, vals: &[String]) -> Result<(), String> {
        let kind = kind_name(id);
        let get = |i: usize| vals.get(i).map_or("", |s| s.as_str());
        let (op, f1, f2, rest) = match id {
            LIST => ("", list_source(get(0))?, String::new(), 1),
            CUSTOM if get(0).is_empty() => return Err(t!("Formül yazın: =A1>0", "Enter a formula: =A1>0").into()),
            CUSTOM => ("", own_formula(get(0))?, String::new(), 1),
            _ => {
                let (op, a, b) = limits(kind, get(0), get(1))?;
                (op, a, b, 2)
            }
        };
        let area = self.sel();
        // Formül etkin hücreye göre yazıldı; kural seçimin sol üst hücresine göre tutulur.
        let d = (area.0 .0 as i64 - self.act.0 as i64, area.0 .1 as i64 - self.act.1 as i64);
        let home = |f: String| if f.is_empty() || valid::literal(&f).is_some() || d == (0, 0) { f } else { formula::shift(&f, d.0, d.1) };
        // Aynı türden eski kuralın başka ayarları (uyarı biçimi, başlıklar) korunur.
        let mut attrs = valid::rule_at(&self.book, self.sh, self.act.0, self.act.1).filter(|r| r.kind() == kind).map(|r| r.attrs.clone()).unwrap_or_default();
        let mut set = |k: &str, v: &str| {
            // Satır sonu panelde boşluk görünür: dokunulmadıysa ileti olduğu gibi kalsın.
            if attrs.iter().any(|(a, b)| a == k && b.replace('\n', " ").trim() == v) {
                return;
            }
            attrs.retain(|(a, _)| a != k);
            if !v.is_empty() {
                attrs.push((k.to_string(), v.to_string()));
            }
        };
        set("type", kind);
        set("operator", if op == "between" { "" } else { op });
        for k in ["allowBlank", "showInputMessage", "showErrorMessage"] {
            set(k, "1");
        }
        // Excel'in sınırı: 255 karakter.
        let cut = |s: &str| s.chars().take(255).collect::<String>();
        set("prompt", &cut(get(rest)));
        set("error", &cut(get(rest + 1)));
        let rule = Rule { areas: vec![area], attrs, f1: home(f1), f2: home(f2) };
        self.valid_change(|v| valid::set(v, area, Some(rule)));
        Ok(())
    }

    // ---- Açılır liste, bilgi notu, daireler ----

    /// Etkin hücrenin yanındaki açılır liste oku.
    pub(super) fn drop_rect(&self) -> Option<R> {
        if self.edit.is_some() || self.ask.is_some() {
            return None;
        }
        valid::rule_at(&self.book, self.sh, self.act.0, self.act.1).filter(|r| r.arrow())?;
        let c = self.cell_rect(self.act.0, self.act.1)?;
        let (w, h) = (18.0, c.h.min(22.0));
        // Doldurma tutamacının üstüne binmesin; sağda yer yoksa hücrenin içinde dursun.
        let x = if c.right() + 6.0 + w <= self.geo.grid.right() { c.right() + 6.0 } else { c.right() - w - 6.0 };
        Some(R::new(x, c.y, w, h))
    }

    pub(super) fn drop_menu(&mut self) {
        let (sh, (r, c)) = (self.sh, self.act);
        let Some(items) = valid::rule_at(&self.book, sh, r, c).map(|x| x.items(&self.book, sh, r, c)) else { return };
        let Some(items) = items.filter(|x| !x.is_empty()) else {
            app::note(t!("Listenin kaynağı boş ya da okunamadı", "The list source is empty or can't be read"));
            return;
        };
        let now = self.book.display(sh, r, c);
        const MAX: usize = 60;
        let mut rows: Vec<Row> = items
            .iter()
            .take(MAX)
            .enumerate()
            .map(|(i, x)| Row::Item { id: i + 1, text: x.text.clone(), icon: if x.text == now { Icon::Glyph('\u{E73E}', Some(GREEN)) } else { Icon::None } })
            .collect();
        if items.len() > MAX {
            let n = items.len() - MAX;
            rows.push(Row::Label(say(format!("+{n} seçenek daha (yazarak girin)"), format!("+{n} more (type to enter)")), Icon::None));
        }
        let Some(x) = glassmenu::run_popup(app::hwnd(), rows, None, self.under_cell()).and_then(|i| items.get(i.wrapping_sub(1))) else { return };
        let u = self.book.snapshot(sh, [(r, c)]);
        match x.s {
            None => self.book.set_input(sh, r, c, &x.text),
            Some(src) => {
                let mut s = self.book.sheets[sh].get(r, c).map_or(0, |x| x.s);
                let code = self.book.fmt_code(src).to_string();
                if self.book.fmt_code(s).eq_ignore_ascii_case("general") && !code.eq_ignore_ascii_case("general") {
                    s = self.book.restyle(s, Some(&code), |_| {});
                }
                self.book.put(sh, r, c, Cell { v: x.v.clone(), s, ..Default::default() });
                self.book.recalc();
            }
        }
        self.push(u);
    }

    pub(super) fn paint_drop(&self, p: &mut Painter<Act>) {
        let Some(r) = self.drop_rect() else { return };
        p.round(r, 3.0, if p.hover(r) { 0xE4E4E4 } else { 0xF6F6F6 }, 1.0);
        p.outline(r, 3.0, 0xB0B0B0, 1.0);
        p.glyph('\u{E70D}', r, 8.0, INK, 0.9);
    }

    pub(super) fn paint_circles(&self, p: &mut Painter<Act>, g: &Geo) {
        if !self.circles || self.book.sheets[self.sh].valid.is_empty() {
            return;
        }
        for (r, y, h) in &g.rows {
            for (c, x, w) in &g.cols {
                if valid::broken(&self.book, self.sh, *r, *c).is_some() {
                    let b = R::new(x + 1.0, y + 1.0, w - 3.0, h - 3.0);
                    p.outline(b, b.h / 2.0, RED, 1.0);
                    let i = b.inset(0.7);
                    p.outline(i, i.h / 2.0, RED, 1.0);
                }
            }
        }
    }

    /// Kuralın bilgi notu etkin hücrenin altında durur.
    pub(super) fn paint_note(&self, p: &mut Painter<Act>, g: &Geo) {
        if self.ask.is_some() {
            return;
        }
        let Some((title, msg)) = valid::rule_at(&self.book, self.sh, self.act.0, self.act.1).and_then(|r| r.prompt()) else { return };
        let Some(c) = self.cell_rect(self.act.0, self.act.1) else { return };
        let max = 220.0;
        let mut lines: Vec<(String, bool)> = Vec::new();
        for (s, bold) in [(title, true), (msg, false)] {
            if !s.is_empty() {
                lines.extend(paint::wrap(s, max, |x| p.fonts.width(x, 12.0, bold)).into_iter().map(|l| (l, bold)));
            }
        }
        lines.truncate(12);
        let w = lines.iter().map(|(l, b)| p.fonts.width(l, 12.0, *b)).fold(40.0, f32::max).min(max) + 20.0;
        let h = lines.len() as f32 * 17.0 + 12.0;
        let x = (c.x + 12.0).min(g.grid.right() - w - 4.0).max(g.grid.x);
        let y = if c.bottom() + 8.0 + h <= g.grid.bottom() { c.bottom() + 8.0 } else { (c.y - h - 6.0).max(g.grid.y) };
        let b = R::new(x, y, w, h);
        p.round(b, 5.0, 0xFFF8DC, 1.0);
        p.outline(b, 5.0, 0xC9BE93, 1.0);
        for (i, (l, bold)) in lines.iter().enumerate() {
            p.text(l, R::new(x + 10.0, y + 6.0 + i as f32 * 17.0, w - 12.0, 17.0), 12.0, *bold, INK, 0.9, Align::Left);
        }
    }

    // ---- Yinelenenleri kaldır ----

    /// Seçim tek hücreyse çevresindeki tablo, değilse seçimin dolu bölümü.
    fn dups_area(&self) -> cf::Area {
        let (a, b) = self.sel();
        if a == b {
            self.region(a)
        } else {
            self.sel_used()
        }
    }

    fn dups_ask(&mut self) {
        let (a, b) = self.dups_area();
        if a.0 == b.0 {
            app::note(t!("Önce tabloyu ya da içinden bir hücreyi seçin", "Select the table or a cell inside it first"));
            return;
        }
        let cols = if a.1 == b.1 { formula::col_name(a.1) } else { format!("{}:{}", formula::col_name(a.1), formula::col_name(b.1)) };
        let head = if self.has_header(a, b) { t!("evet", "yes") } else { t!("hayır", "no") };
        let title = format!("{} ({}:{})", t!("Yinelenenleri kaldır", "Remove duplicates"), formula::cell_name(a.0, a.1), formula::cell_name(b.0, b.1));
        self.ask(AskFor::Dups, &title, &[(t!("Bakılacak sütunlar", "Columns to check"), &cols), (t!("İlk satır başlık", "Header row"), head)]);
    }

    pub(super) fn dups_apply(&mut self, vals: &[String]) -> Result<(), String> {
        let (a, b) = self.dups_area();
        let cols = parse_cols(vals.first().map_or("", |s| s), a.1, b.1).ok_or_else(|| {
            let (x, y) = (formula::col_name(a.1), formula::col_name(b.1));
            say(format!("{x}–{y} arası sütun yazın"), format!("Enter columns {x}–{y}"))
        })?;
        let header = match vals.get(1).map(|s| s.to_lowercase()).as_deref() {
            Some("evet" | "e" | "yes" | "y" | "1") => true,
            Some("hayır" | "hayir" | "h" | "no" | "n" | "0" | "") => false,
            _ => return Err(t!("Başlık için evet ya da hayır", "Header: yes or no").into()),
        };
        let (n, u) = self.book.remove_dups(self.sh, a, b, &cols, header);
        if n == 0 {
            app::toast(t!("Yinelenen satır yok", "No duplicate rows"));
            return Ok(());
        }
        self.push(u);
        self.act = a;
        self.end = (b.0 - n, b.1);
        self.apply_filter();
        let left = b.0 - a.0 + 1 - n - header as u32;
        app::toast(say(format!("{n} yinelenen satır kaldırıldı, {left} satır kaldı"), format!("{n} duplicate rows removed, {left} left")));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs() {
        let _lang = crate::test_lang("en");
        assert_eq!(list_source("Evet; Hayır").unwrap(), "\"Evet,Hayır\"");
        assert_eq!(list_source("a,b , ,c").unwrap(), "\"a,b,c\"");
        assert_eq!(list_source("=a1:b5").unwrap(), "$A$1:$B$5");
        assert!(list_source("a,b;c").is_err() && list_source(" ;").is_err() && list_source("=1+2").is_err());
        assert!(list_source(&"x".repeat(256)).is_err());
        assert_eq!(limits("whole", "1", "100").unwrap(), ("between", "1".into(), "100".into()));
        assert_eq!(limits("decimal", "", "2.5").unwrap(), ("lessThanOrEqual", "2.5".into(), String::new()));
        assert_eq!(limits("date", "01.01.2024", "").unwrap().1, "45292");
        assert_eq!(limits("whole", "=a1", "9").unwrap(), ("between", "A1".into(), "9".into()));
        assert!(limits("whole", "5", "1").is_err() && limits("whole", "1.5", "").is_err() && limits("date", "x", "").is_err() && limits("whole", "", "").is_err());
        assert_eq!(parse_cols("a:B, D", 0, 3), Some(vec![0, 1, 3]));
        assert_eq!(parse_cols("E", 0, 3), None);
        assert_eq!(parse_cols("", 0, 3), None);
    }
}
