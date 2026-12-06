//! Bu modül "kitaptan hücre okuyalım, hücreye yazalım, biçim verelim" sorununu
//! çözüyor.

use super::*;

impl Book {
    pub fn new_blank() -> Self {
        Book { sheets: vec![Sheet::new(carlui_core::t!("Sayfa1", "Sheet1"))], numfmt: vec!["General".into()], looks: vec![Look::default()], ..Default::default() }
    }

    pub fn fmt_code(&self, s: u32) -> &str {
        self.numfmt.get(s as usize).map(|x| x.as_str()).unwrap_or("General")
    }

    pub fn look(&self, s: u32) -> Look {
        self.looks.get(s as usize).copied().unwrap_or_default()
    }

    pub fn sheet_index(&self, name: &str) -> Option<usize> {
        self.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// Hücrenin ekranda görünen metni.
    pub fn display(&self, sh: usize, r: u32, c: u32) -> String {
        let Some(cell) = self.sheets[sh].get(r, c) else { return String::new() };
        match &cell.v {
            Val::Empty => String::new(),
            Val::Num(n) => numfmt::format(*n, self.fmt_code(cell.s), self.date1904),
            Val::Str(s) => s.clone(),
            Val::Bool(b) => if *b { carlui_core::t!("DOĞRU", "TRUE") } else { carlui_core::t!("YANLIŞ", "FALSE") }.into(),
            Val::Err(e) => e.clone(),
        }
    }

    /// Formül çubuğunda düzenlenecek metin.
    pub fn edit_text(&self, sh: usize, r: u32, c: u32) -> String {
        let Some(cell) = self.sheets[sh].get(r, c) else { return String::new() };
        if let Some(f) = &cell.f {
            return format!("={f}");
        }
        match &cell.v {
            Val::Num(n) => {
                let code = self.fmt_code(cell.s);
                if numfmt::is_date(code) && !code.eq_ignore_ascii_case("general") {
                    let (y, m, d) = numfmt::ymd(*n, self.date1904);
                    return format!("{d:02}.{m:02}.{y}");
                }
                if code.contains('%') {
                    return format!("{}%", general(n * 100.0));
                }
                general(*n)
            }
            _ => self.display(sh, r, c),
        }
    }

    /// Kullanıcı girdisini hücreye yazar ve yeniden hesaplar.
    pub fn set_input(&mut self, sh: usize, r: u32, c: u32, input: &str) {
        self.write_input(sh, r, c, input);
        self.recalc();
    }

    /// Yeniden hesaplamadan yazar (çok hücre yazılırken sonda bir kez hesaplanır).
    pub fn write_input(&mut self, sh: usize, r: u32, c: u32, input: &str) {
        let style = self.sheets[sh].get(r, c).map(|x| x.s).unwrap_or(0);
        let mut cell = Cell { s: style, ..Default::default() };
        if let Some(f) = formula::typed(input) {
            let f = formula::normalize(f);
            // =BUGÜN() / =TARİH(...) gibi tarih veren formül genel biçimdeyse tarih gibi görünsün.
            let up = f.trim_start().to_uppercase();
            if ["TODAY(", "DATE(", "NOW("].iter().any(|p| up.starts_with(p)) && self.fmt_code(style).eq_ignore_ascii_case("general") {
                cell.s = if up.starts_with("NOW(") { self.style_like("dd.mm.yyyy hh:mm") } else { self.date_style() };
            }
            cell.f = Some(f);
        } else if let Some(d) = parse_date(input).filter(|_| input.contains('.') && input.matches('.').count() == 2 || input.contains('/')) {
            cell.v = Val::Num(d);
            if !numfmt::is_date(self.fmt_code(style)) {
                cell.s = self.date_style();
            }
        } else {
            cell.v = parse_input(input);
            if input.contains('%') && !self.fmt_code(style).contains('%') {
                cell.s = self.pct_style();
            }
        }
        self.put(sh, r, c, cell);
    }

    /// Hücreyi değiştirir (stil korunur), paylaşılan formül grubunu açar.
    pub fn put(&mut self, sh: usize, r: u32, c: u32, cell: Cell) {
        let s = &mut self.sheets[sh];
        if let Some(si) = s.cells.get(&(r, c)).and_then(|x| x.si) {
            // Grubun tüm hücreleri artık kendi formülüyle yazılmalı.
            let keys: Vec<_> = s.cells.iter().filter(|(_, x)| x.si == Some(si)).map(|(k, _)| *k).collect();
            for k in keys {
                if let Some(x) = s.cells.get_mut(&k) {
                    x.si = None;
                    x.raw = None;
                }
                s.dirty.insert(k);
            }
        }
        s.dirty.insert((r, c));
        if cell.v == Val::Empty && cell.f.is_none() && cell.s == 0 {
            s.cells.remove(&(r, c));
        } else {
            s.cells.insert((r, c), cell);
        }
    }

    pub(crate) fn style_like(&mut self, code: &str) -> u32 {
        if let Some(i) = self.numfmt.iter().position(|c| c == code) {
            return i as u32;
        }
        // xlsx'te yeni stil eklemek styles.xml'e dokunmayı gerektirir; kaydederken
        // `xlsx::save` eksik stilleri oluşturur.
        self.looks.resize(self.numfmt.len(), Look::default());
        self.numfmt.push(code.to_string());
        self.looks.push(Look::default());
        (self.numfmt.len() - 1) as u32
    }

    /// `s` stilinin görünümü `f` ile (ve istenirse sayı biçimi `code` ile)
    /// değişmiş halinin stil dizini. Aynısı varsa o kullanılır; yoksa yeni stil
    /// eklenir ve kaydederken özgün stilin yazı tipi/kenarlığı korunur.
    pub fn restyle(&mut self, s: u32, code: Option<&str>, f: impl Fn(&mut Look)) -> u32 {
        let mut look = self.look(s);
        f(&mut look);
        let code = code.map(String::from).unwrap_or_else(|| self.fmt_code(s).to_string());
        if look == self.look(s) && code == self.fmt_code(s) {
            return s;
        }
        let root = |b: &Book, i: u32| b.style_src.get(&i).copied().unwrap_or(i);
        let r = root(self, s);
        if let Some(i) = (0..self.numfmt.len() as u32).find(|i| root(self, *i) == r && self.numfmt[*i as usize] == code && self.look(*i) == look) {
            return i;
        }
        self.looks.resize(self.numfmt.len(), Look::default());
        self.numfmt.push(code);
        self.looks.push(look);
        let n = (self.numfmt.len() - 1) as u32;
        self.style_src.insert(n, r);
        n
    }

    fn date_style(&mut self) -> u32 {
        if let Some(i) = self.numfmt.iter().position(|c| numfmt::is_date(c) && !c.contains('h')) {
            return i as u32;
        }
        self.style_like("dd.mm.yyyy")
    }

    fn pct_style(&mut self) -> u32 {
        if let Some(i) = self.numfmt.iter().position(|c| c == "0%" || c == "0.00%") {
            return i as u32;
        }
        self.style_like("0%")
    }

    pub fn add_sheet(&mut self) -> usize {
        let mut n = self.sheets.len() + 1;
        let base = carlui_core::t!("Sayfa", "Sheet");
        while self.sheet_index(&format!("{base}{n}")).is_some() {
            n += 1;
        }
        self.sheets.push(Sheet::new(&format!("{base}{n}")));
        self.sheets.len() - 1
    }
}
