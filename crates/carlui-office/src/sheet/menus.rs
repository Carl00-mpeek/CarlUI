//! Bu modül "tablodaki açılır menüler: sayı biçimi, dolgu / yazı rengi ve
//! sağ tık menüsü" sorununu çözüyor; seçilen komutu görünüme uygular.

use super::{ask::AskFor, cf, general, numfmt, parse_input, view::{cursor, SheetView}, Val};
use crate::app;
use carlui_core::t;
use carlui_ui::glassmenu::{self, Icon, Row};

impl SheetView {
    pub(super) fn fmt_label(&self) -> &'static str {
        let code = self.book.sheets[self.sh].get(self.act.0, self.act.1).map(|c| self.book.fmt_code(c.s)).unwrap_or("General");
        if code.eq_ignore_ascii_case("general") {
            t!("Genel", "General")
        } else if code.contains('%') {
            t!("Yüzde", "Percent")
        } else if numfmt::is_date(code) {
            t!("Tarih", "Date")
        } else if code.contains('₺') || code.contains('$') || code.contains('€') {
            t!("Para birimi", "Currency")
        } else {
            t!("Sayı", "Number")
        }
    }

    pub(super) fn num_fmt(&mut self, n: u8) {
        let tr = carlui_core::lang::is_tr();
        let code = match n {
            1 => "#,##0.00",
            2 if tr => "#,##0.00 \"₺\"",
            2 => "\"$\"#,##0.00",
            3 => "0%",
            4 if tr => "dd.mm.yyyy",
            4 => "m/d/yyyy",
            _ => "General",
        };
        self.restyle(Some(code), |_| {});
    }

    pub(super) fn fmt_menu(&mut self) {
        let items = [t!("Genel", "General"), t!("Sayı (1.234,56)", "Number (1,234.56)"), t!("Para birimi", "Currency"), t!("Yüzde", "Percent"), t!("Tarih", "Date")];
        let rows: Vec<Row> = items.iter().enumerate().map(|(i, s)| Row::Item { id: i + 1, text: s.to_string(), icon: Icon::None }).collect();
        if let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) {
            self.num_fmt((id - 1) as u8);
        }
    }

    pub(super) fn color_menu(&mut self) {
        let colors = [(0xFFF2A8, t!("Sarı", "Yellow")), (0xC6EFCE, t!("Yeşil", "Green")), (0xBDD7EE, t!("Mavi", "Blue")), (0xF8CBAD, t!("Turuncu", "Orange")), (0xFFC7CE, t!("Kırmızı", "Red")), (0xE7E6E6, t!("Gri", "Gray"))];
        let text = [(0xC00000, t!("Kırmızı", "Red")), (0x1E7B48, t!("Yeşil", "Green")), (0x2F5597, t!("Mavi", "Blue")), (0x7F7F7F, t!("Gri", "Gray"))];
        let mut rows = vec![Row::Header(t!("Dolgu rengi", "Fill color").into())];
        rows.push(Row::Item { id: 1, text: t!("Dolgu yok", "No fill").into(), icon: Icon::Glyph('\u{E711}', None) });
        for (i, (c, n)) in colors.iter().enumerate() {
            rows.push(Row::Item { id: 10 + i, text: n.to_string(), icon: Icon::Swatch('\u{E91F}', *c) });
        }
        rows.push(Row::Sep);
        rows.push(Row::Header(t!("Yazı rengi", "Font color").into()));
        rows.push(Row::Item { id: 2, text: t!("Otomatik", "Automatic").into(), icon: Icon::Glyph('\u{E8D3}', None) });
        for (i, (c, n)) in text.iter().enumerate() {
            rows.push(Row::Item { id: 20 + i, text: n.to_string(), icon: Icon::Swatch('\u{E8D3}', *c) });
        }
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(1) => self.restyle(None, |l| l.fill = None),
            Some(2) => self.restyle(None, |l| l.color = None),
            Some(id @ 10..=19) => {
                let c = colors[id - 10].0;
                self.restyle(None, move |l| l.fill = Some(c));
            }
            Some(id @ 20..=29) => {
                let c = text[id - 20].0;
                self.restyle(None, move |l| l.color = Some(c));
            }
            _ => {}
        }
    }

    pub(super) fn context_menu(&mut self) {
        let rows = vec![
            Row::Item { id: 1, text: t!("Kes", "Cut").into(), icon: Icon::Glyph('\u{E8C6}', None) },
            Row::Item { id: 2, text: t!("Kopyala", "Copy").into(), icon: Icon::Glyph('\u{E8C8}', None) },
            Row::Item { id: 3, text: t!("Yapıştır", "Paste").into(), icon: Icon::Glyph('\u{E77F}', None) },
            Row::Item { id: 25, text: t!("Özel yapıştır…", "Paste special…").into(), icon: Icon::Glyph('\u{E77F}', None) },
            Row::Sep,
            Row::Item { id: 4, text: t!("İçeriği temizle", "Clear contents").into(), icon: Icon::Glyph('\u{E894}', None) },
            Row::Sep,
            Row::Item { id: 5, text: t!("Sayı biçimi…", "Number format…").into(), icon: Icon::Glyph('\u{E8EF}', None) },
            Row::Item { id: 6, text: t!("Renk…", "Color…").into(), icon: Icon::Glyph('\u{E790}', None) },
            Row::Item { id: 7, text: t!("Koşullu biçimlendirme…", "Conditional formatting…").into(), icon: Icon::Glyph('\u{E81E}', None) },
            Row::Item { id: 8, text: t!("Grafik ekle…", "Insert chart…").into(), icon: Icon::Glyph('\u{E9D2}', None) },
            Row::Item { id: 9, text: t!("Veri araçları…", "Data tools…").into(), icon: Icon::Glyph('\u{E73A}', None) },
            Row::Sep,
            Row::Item { id: 10, text: t!("Üste satır ekle", "Insert row above").into(), icon: Icon::Glyph('\u{E710}', None) },
            Row::Item { id: 11, text: t!("Alta satır ekle", "Insert row below").into(), icon: Icon::Glyph('\u{E710}', None) },
            Row::Item { id: 12, text: t!("Satırı sil", "Delete row").into(), icon: Icon::Glyph('\u{E74D}', None) },
            Row::Sep,
            Row::Item { id: 13, text: t!("Sola sütun ekle", "Insert column left").into(), icon: Icon::Glyph('\u{E710}', None) },
            Row::Item { id: 14, text: t!("Sağa sütun ekle", "Insert column right").into(), icon: Icon::Glyph('\u{E710}', None) },
            Row::Item { id: 15, text: t!("Sütunu sil", "Delete column").into(), icon: Icon::Glyph('\u{E74D}', None) },
            Row::Sep,
            Row::Item { id: 20, text: t!("A → Z sırala", "Sort A → Z").into(), icon: Icon::Glyph('\u{E74A}', None) },
            Row::Item { id: 21, text: t!("Z → A sırala", "Sort Z → A").into(), icon: Icon::Glyph('\u{E74B}', None) },
            Row::Item { id: 22, text: t!("Süzgeç", "Filter").into(), icon: Icon::Glyph('\u{E71C}', None) },
            Row::Item { id: 23, text: t!("Bölmeleri dondur…", "Freeze panes…").into(), icon: Icon::Glyph('\u{E840}', None) },
            Row::Item { id: 24, text: t!("Sayfa düzeni…", "Page setup…").into(), icon: Icon::Glyph('\u{E7C3}', None) },
        ];
        match glassmenu::run(app::hwnd(), rows, None, cursor()) {
            Some(1) => self.cut(),
            Some(2) => {
                self.copy();
            }
            Some(3) => self.paste(),
            Some(4) => self.clear(),
            Some(5) => self.fmt_menu(),
            Some(6) => self.color_menu(),
            Some(7) => self.cf_menu(),
            Some(8) => self.chart_menu(),
            Some(9) => self.data_menu(),
            Some(10) => self.lines(true, false, false),
            Some(11) => self.lines(true, true, false),
            Some(12) => self.lines(true, false, true),
            Some(13) => self.lines(false, false, false),
            Some(14) => self.lines(false, true, false),
            Some(15) => self.lines(false, false, true),
            Some(20) => self.sort(false),
            Some(21) => self.sort(true),
            Some(22) => self.toggle_filter(),
            Some(23) => self.tool(super::tools::FREEZE),
            Some(24) => self.tool(super::tools::PAGE),
            Some(25) => self.special_menu(),
            _ => {}
        }
    }

}

// ---------------------------------------------------------------- koşullu biçimlendirme

impl SheetView {
    pub(super) fn cf_menu(&mut self) {
        if !self.commit() {
            return;
        }
        let item = |id: usize, text: &str, g: char| Row::Item { id, text: text.into(), icon: Icon::Glyph(g, None) };
        let sw = |id: usize, text: &str, c: u32| Row::Item { id, text: text.into(), icon: Icon::Swatch('\u{E91F}', c) };
        let rows = vec![
            Row::Header(t!("Hücreleri vurgula", "Highlight cells").into()),
            item(1, t!("Büyüktür…", "Greater than…"), '\u{E76C}'),
            item(2, t!("Küçüktür…", "Less than…"), '\u{E76B}'),
            item(3, t!("Arasında…", "Between…"), '\u{E8AB}'),
            item(4, t!("Eşittir…", "Equal to…"), '\u{E73E}'),
            item(5, t!("Metin içerir…", "Text contains…"), '\u{E8D2}'),
            item(6, t!("Yinelenen değerler", "Duplicate values"), '\u{E8C8}'),
            item(7, t!("Benzersiz değerler", "Unique values"), '\u{E7C3}'),
            Row::Sep,
            Row::Header(t!("İlk / son", "Top / bottom").into()),
            item(10, t!("İlk N öğe…", "Top N items…"), '\u{E74A}'),
            item(11, t!("Son N öğe…", "Bottom N items…"), '\u{E74B}'),
            item(12, t!("İlk %N…", "Top N%…"), '\u{E74A}'),
            item(13, t!("Ortalamanın üstü", "Above average"), '\u{E76C}'),
            item(14, t!("Ortalamanın altı", "Below average"), '\u{E76B}'),
            Row::Sep,
            Row::Header(t!("Veri çubukları ve renk ölçekleri", "Data bars and color scales").into()),
            sw(20, t!("Mavi veri çubuğu", "Blue data bar"), 0x638EC6),
            sw(21, t!("Yeşil veri çubuğu", "Green data bar"), 0x63BE7B),
            sw(22, t!("Turuncu veri çubuğu", "Orange data bar"), 0xFFB628),
            sw(25, t!("Yeşil – sarı – kırmızı ölçek", "Green – yellow – red scale"), 0x63BE7B),
            sw(26, t!("Kırmızı – sarı – yeşil ölçek", "Red – yellow – green scale"), 0xF8696B),
            sw(27, t!("Beyaz – yeşil ölçek", "White – green scale"), 0xC6EFCE),
            Row::Sep,
            item(30, t!("Seçimdeki kuralları temizle", "Clear rules from selection"), '\u{E894}'),
            item(31, t!("Sayfadaki tüm kuralları temizle", "Clear rules from sheet"), '\u{E74D}'),
        ];
        let Some(id) = glassmenu::run(app::hwnd(), rows, None, cursor()) else { return };
        let avg = self.sel_avg();
        let n = t!("Değer", "Value");
        match id {
            1 => self.ask(AskFor::Cf(id), t!("Şundan büyük hücreleri vurgula", "Highlight cells greater than"), &[(n, &avg)]),
            2 => self.ask(AskFor::Cf(id), t!("Şundan küçük hücreleri vurgula", "Highlight cells less than"), &[(n, &avg)]),
            3 => self.ask(AskFor::Cf(id), t!("Arasındaki hücreleri vurgula", "Highlight cells between"), &[(t!("En az", "From"), ""), (t!("En çok", "To"), "")]),
            4 => self.ask(AskFor::Cf(id), t!("Şuna eşit hücreleri vurgula", "Highlight cells equal to"), &[(n, "")]),
            5 => self.ask(AskFor::Cf(id), t!("Şu metni içeren hücreleri vurgula", "Highlight cells containing"), &[(t!("Metin", "Text"), "")]),
            10 | 11 => self.ask(AskFor::Cf(id), if id == 10 { t!("En büyük N değeri vurgula", "Highlight the top N values") } else { t!("En küçük N değeri vurgula", "Highlight the bottom N values") }, &[(t!("Öğe sayısı", "Items"), "10")]),
            12 => self.ask(AskFor::Cf(id), t!("En büyük %N değeri vurgula", "Highlight the top N% values"), &[(t!("Yüzde", "Percent"), "10")]),
            6 | 7 | 13 | 14 | 20..=29 => {
                let _ = self.cf_apply(id, &[]);
            }
            30 => {
                let s = self.sel();
                self.cf_change(|rules| {
                    for r in rules.iter_mut() {
                        r.areas = r.areas.iter().flat_map(|a| cf::subtract(*a, s)).collect();
                    }
                    rules.retain(|r| !r.areas.is_empty());
                });
            }
            31 => self.cf_change(|rules| rules.clear()),
            _ => {}
        }
    }

    /// Seçimdeki sayıların ortalaması (büyüktür/küçüktür için önerilen değer).
    fn sel_avg(&self) -> String {
        let (a, b) = self.sel_used();
        let v: Vec<f64> = self.book.sheets[self.sh].cells.range(a..=b).filter(|((_, c), _)| (a.1..=b.1).contains(c)).filter_map(|(_, x)| if let Val::Num(n) = x.v { Some(n) } else { None }).collect();
        if v.is_empty() {
            return String::new();
        }
        general((v.iter().sum::<f64>() / v.len() as f64 * 100.0).round() / 100.0)
    }

    /// Kural değişikliği: geri alınabilir, kaydederken yazılır.
    pub(super) fn cf_change(&mut self, f: impl FnOnce(&mut Vec<cf::Rule>)) {
        let before = self.book.sheets[self.sh].cf.clone();
        let u = self.book.snapshot_all(self.sh);
        let s = &mut self.book.sheets[self.sh];
        f(&mut s.cf);
        if s.cf != before {
            s.cf_dirty = true;
            self.push(u);
        }
    }

    pub(super) fn cf_apply(&mut self, id: usize, vals: &[String]) -> Result<(), String> {
        let num = |i: usize| -> Result<f64, String> {
            match vals.get(i).map(|s| parse_input(s)) {
                Some(Val::Num(n)) => Ok(n),
                _ => Err(t!("Bir sayı yazın", "Enter a number").into()),
            }
        };
        let count = |i: usize| -> Result<u32, String> {
            let n = num(i)?;
            if n >= 1.0 && n.fract() == 0.0 { Ok(n as u32) } else { Err(t!("1 ya da daha büyük bir tam sayı yazın", "Enter a whole number of 1 or more").into()) }
        };
        let (kind, fx) = match id {
            1 => (cf::Kind::Gt(num(0)?), cf::RED),
            2 => (cf::Kind::Lt(num(0)?), cf::RED),
            3 => (cf::Kind::Between(num(0)?, num(1)?), cf::RED),
            4 => (cf::Kind::Eq(num(0)?), cf::RED),
            5 => {
                let t = vals.first().cloned().unwrap_or_default();
                if t.is_empty() {
                    return Err(t!("Bir metin yazın", "Enter some text").into());
                }
                (cf::Kind::Text(t), cf::RED)
            }
            6 => (cf::Kind::Dup(false), cf::RED),
            7 => (cf::Kind::Dup(true), cf::YELLOW),
            10 => (cf::Kind::Top { n: count(0)?, bottom: false, percent: false }, cf::GREEN),
            11 => (cf::Kind::Top { n: count(0)?, bottom: true, percent: false }, cf::RED),
            12 => {
                let n = count(0)?;
                if n > 100 {
                    return Err(t!("1 ile 100 arasında olmalı", "Must be between 1 and 100").into());
                }
                (cf::Kind::Top { n, bottom: false, percent: true }, cf::GREEN)
            }
            13 => (cf::Kind::Avg { below: false }, cf::GREEN),
            14 => (cf::Kind::Avg { below: true }, cf::RED),
            20 => (cf::Kind::Bar(0x638EC6), cf::Fx::default()),
            21 => (cf::Kind::Bar(0x63BE7B), cf::Fx::default()),
            22 => (cf::Kind::Bar(0xFFB628), cf::Fx::default()),
            25 => (cf::Kind::Scale(vec![0xF8696B, 0xFFEB84, 0x63BE7B]), cf::Fx::default()),
            26 => (cf::Kind::Scale(vec![0x63BE7B, 0xFFEB84, 0xF8696B]), cf::Fx::default()),
            27 => (cf::Kind::Scale(vec![0xFFFFFF, 0x63BE7B]), cf::Fx::default()),
            _ => return Ok(()),
        };
        let area = self.sel();
        self.cf_change(|rules| rules.insert(0, cf::Rule { areas: vec![area], kind, fx }));
        Ok(())
    }
}
