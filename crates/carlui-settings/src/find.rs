//! Bu modül "ayar çok, hangisi hangi sayfada bulunmuyor" sorununu çözüyor:
//! kenar çubuğunun üstündeki arama kutusu. Yazınca bütün sayfalar görünmeden
//! bir kez çizilir; `Flow` çizdiği bölüm ve satır başlıklarını (ve "i"
//! açıklamalarını) konumlarıyla birlikte not eder (bkz. `ui::record`). Böylece
//! dizin elle tutulmaz, yeni eklenen her ayar kendiliğinden aranabilir olur.
//!
//! Sonuçlar içerik alanında sayfaya göre gruplanır; birine tıklamak o sayfaya
//! gider, satıra kaydırır ve satırı kısa bir süre vurgular. Eşleştirme büyük/
//! küçük harfe ve Türkçe harflere duyarsızdır ("sicaklik" → "Sıcaklık").

use crate::{
    pages::Page,
    ui::{Flow, P},
    Act, App,
};
use carlui_ui::paint::{Align, R, TEXT};
use std::time::Instant;

/// Gösterilecek en çok sonuç.
const MAX: usize = 80;

/// Dizindeki bir ayar satırı (ya da bölüm başlığı).
#[derive(Clone, Debug)]
pub struct Entry {
    pub page: Page,
    pub section: String,
    pub label: String,
    pub info: String,
    /// Sayfanın başından uzaklık ve satır yüksekliği (0: satır yok, sayfa başı).
    pub y: f32,
    pub h: f32,
    /// Sayfa ya da bölüm başıysa o an çizilmiş tıklama alanı sayısı (bölümün
    /// denetimleri `meta` için buradan başlar).
    pub hit: Option<usize>,
}

impl Entry {
    pub fn is_section(&self) -> bool {
        self.hit.is_some() && !self.section.is_empty()
    }
}

pub struct Search {
    pub query: String,
    pub focus: bool,
    /// Bu arama için çıkarılan dizin; arama bitince atılır (bir sonrakinde
    /// sayfalardaki güncel satırlarla yeniden çıkarılır).
    pub index: Option<Vec<Entry>>,
    pub since: Instant,
    pub scroll: f32,
    pub max_scroll: f32,
    /// Ctrl+A ile sorgunun tamamı seçili.
    pub all: carlui_ui::select::All,
}

impl Search {
    pub fn new() -> Self {
        Self { query: String::new(), focus: false, index: None, since: Instant::now(), scroll: 0.0, max_scroll: 0.0, all: Default::default() }
    }

    pub fn active(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.focus = false;
        self.index = None;
        self.scroll = 0.0;
        self.all.clear();
    }

    /// Bir karakteri işler; Enter ilk sonucu döndürür.
    pub fn char(&mut self, hwnd: windows::Win32::Foundation::HWND, c: u32) -> Option<Entry> {
        self.since = Instant::now();
        self.focus = true;
        if self.all.apply(&mut self.query, c, false) {
            if self.query.is_empty() {
                self.index = None;
                self.scroll = 0.0;
            }
            return None;
        }
        match c {
            0x0D => return self.results().into_iter().next(),
            0x1B => self.clear(),
            0x08 => {
                self.query.pop();
            }
            // Ctrl+Backspace: son kelimeyi sil.
            0x7F => {
                let t = self.query.trim_end().len();
                self.query.truncate(self.query[..t].rfind(' ').map(|i| i + 1).unwrap_or(0));
            }
            0x16 => {
                if let Some(t) = crate::input::clipboard(hwnd) {
                    self.query.push_str(t.split_whitespace().collect::<Vec<_>>().join(" ").as_str());
                }
            }
            c if c >= 0x20 => {
                if let Some(ch) = char::from_u32(c) {
                    if self.query.chars().count() < 60 {
                        self.query.push(ch);
                    }
                }
            }
            _ => {}
        }
        if !self.active() {
            self.index = None;
        }
        self.scroll = 0.0;
        None
    }

    /// Sorguya uyan satırlar, en iyi eşleşen önce.
    pub fn results(&self) -> Vec<Entry> {
        let Some(index) = &self.index else { return Vec::new() };
        rank(index, &self.query)
    }
}

/// Karşılaştırma için: küçük harf, Türkçe harfler düz, fazla boşluk yok.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'ı' | 'İ' | 'I' | 'î' | 'Î' => out.push('i'),
            'ş' | 'Ş' => out.push('s'),
            'ğ' | 'Ğ' => out.push('g'),
            'ü' | 'Ü' | 'û' | 'Û' => out.push('u'),
            'ö' | 'Ö' => out.push('o'),
            'ç' | 'Ç' => out.push('c'),
            'â' | 'Â' => out.push('a'),
            '\u{0307}' => {}
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

pub fn rank(index: &[Entry], query: &str) -> Vec<Entry> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, usize, &Entry)> = Vec::new();
    for (i, e) in index.iter().enumerate() {
        let label = fold(&e.label);
        let place = fold(&format!("{} {}", e.page.title(), e.section));
        let info = fold(&e.info);
        let all = format!("{label} {place} {info}");
        if !words.iter().all(|w| all.contains(w.as_str())) {
            continue;
        }
        let score = if words.iter().all(|w| label.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w.as_str()))) {
            0
        } else if words.iter().all(|w| label.contains(w.as_str())) {
            1
        } else if words.iter().all(|w| label.contains(w.as_str()) || place.contains(w.as_str())) {
            2
        } else {
            3
        };
        hits.push((score, i, e));
    }
    // Aynı başlıklı tekrarlar (ör. sayfa başlığı ile aynı adlı bölüm) bir kez.
    hits.sort_by_key(|(s, i, _)| (*s, *i));
    let mut seen = std::collections::HashSet::new();
    hits.into_iter().filter(|(_, _, e)| seen.insert((e.page, fold(&e.label)))).take(MAX).map(|(_, _, e)| e.clone()).collect()
}

/// Bütün sayfaları görünmeden çizip satırlarını toplar. `place`: animasyon
/// kimliklerinin başlangıcı; ekrandaki sayfalarınki 0'dır.
pub fn build(app: &App, p: &mut P, x: f32, w: f32, place: u64) -> Vec<Entry> {
    let mut out = Vec::new();
    for (n, pg) in Page::ALL.iter().enumerate() {
        out.push(Entry { page: *pg, section: String::new(), label: pg.title().to_string(), info: String::new(), y: 0.0, h: 0.0, hit: Some(p.hits.len()) });
        crate::ui::record_start();
        let mut f = Flow::new(x, 0.0, w);
        carlui_ui::tween::place(place + n as u64 + 1, x, 0.0);
        crate::meta::set_page(Some(*pg));
        crate::pages::paint_page(app, *pg, p, &mut f);
        crate::meta::set_page(None);
        carlui_ui::tween::place(0, 0.0, 0.0);
        for r in crate::ui::record_take() {
            out.push(Entry { page: *pg, section: r.section, label: r.label, info: r.info, y: r.y, h: r.h, hit: r.hit });
        }
    }
    out
}

/// Sonuç listesi (içerik alanında, sayfaların yerine).
pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    let res = app.search.results();
    if app.search.index.is_some() && res.is_empty() {
        f.note(p, &format!("{} \"{}\"", t!("Sonuç yok:", "No results for"), app.search.query.trim()));
        return;
    }
    let mut last = None;
    for e in res {
        if last != Some(e.page) {
            f.section(p, e.page.title());
            last = Some(e.page);
        }
        let place = if e.section.is_empty() || e.section == e.label { String::new() } else { e.section.clone() };
        let r = f.row_sub(p, &e.label, "", &place, None, 24.0);
        if p.hover(r) {
            p.row(r, 0.4);
        }
        p.glyph('\u{E76C}', R::new(r.right() - 36.0, r.y, 20.0, r.h), 11.0, TEXT, 0.5);
        p.hit(r, Act::Jump(e.page, e.y, e.h));
    }
}

/// Sığmayan sorgunun yalnızca sonu görünür (yazılan yer).
fn tail<'a>(p: &P, s: &'a str, w: f32) -> &'a str {
    let mut shown = s;
    while !shown.is_empty() && p.fonts.width(shown, 12.5, false) > w {
        let mut it = shown.chars();
        it.next();
        shown = it.as_str();
    }
    shown
}

/// Kenar çubuğundaki arama kutusu.
pub fn field(app: &App, p: &mut P, r: R) {
    let s = &app.search;
    let ft = carlui_ui::tween::to(carlui_ui::tween::key("search-focus"), if s.focus { 1.0 } else { 0.0 }, 18.0);
    let hot = p.hover(r);
    p.round(r, 7.0, 0x000000, 0.16 + 0.08 * ft);
    p.outline(r, 7.0, carlui_ui::paint::mix(0xFFFFFF, p.accent, ft), 0.10 + if hot { 0.06 } else { 0.0 } + 0.45 * ft);
    p.glyph('\u{E721}', R::new(r.x + 8.0, r.y, 18.0, r.h), 12.0, TEXT, 0.55);
    let tr = R::new(r.x + 32.0, r.y, r.w - 32.0 - 28.0, r.h);
    p.hit(r, Act::SearchFocus);
    let marked = s.focus && s.all.on();
    if s.query.is_empty() {
        p.text(t!("Ayarlarda ara", "Search settings"), tr, 12.5, false, TEXT, 0.4, Align::Left);
    } else {
        let shown = tail(p, &s.query, tr.w - 4.0);
        if marked {
            p.marked(tr, p.fonts.width(shown, 12.5, false));
        }
        p.text(shown, tr, 12.5, false, TEXT, 0.95, Align::Left);
        let c = R::new(r.right() - 26.0, r.y + (r.h - 20.0) / 2.0, 20.0, 20.0);
        if p.hover(c) {
            p.row(c, 1.0);
        }
        p.glyph('\u{E711}', c, 9.0, TEXT, 0.6);
        p.hit(c, Act::SearchClear);
    }
    if s.focus && !marked && (s.since.elapsed().as_millis() / 530).is_multiple_of(2) {
        let shown_w = p.fonts.width(tail(p, &s.query, tr.w - 4.0), 12.5, false);
        p.fill(R::new(tr.x + shown_w + 1.0, r.y + 8.0, 1.5, r.h - 16.0), p.accent, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(page: Page, section: &str, label: &str, info: &str) -> Entry {
        Entry { page, section: section.into(), label: label.into(), info: info.into(), y: 0.0, h: 50.0, hit: None }
    }

    #[test]
    fn fold_ignores_turkish_letters_and_case() {
        assert_eq!(fold("CPU Sıcaklığı"), "cpu sicakligi");
        assert_eq!(fold("İŞÇĞÜÖ"), "iscguo");
        assert_eq!(fold("Yapay zekâ"), "yapay zeka");
    }

    #[test]
    fn ranks_label_prefix_first_and_needs_all_words() {
        let idx = vec![
            e(Page::Island, "Sensörler", "Ağ hızı", "CPU sıcaklığı için PawnIO gerekir"),
            e(Page::Island, "Sensörler", "CPU sıcaklığı", ""),
            e(Page::Dock, "Davranış", "Otomatik gizle", ""),
        ];
        let r = rank(&idx, "sicak");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].label, "CPU sıcaklığı");
        assert!(rank(&idx, "cpu gizle").is_empty());
        assert_eq!(rank(&idx, "dock gizle")[0].label, "Otomatik gizle");
        assert!(rank(&idx, "   ").is_empty());
    }

    #[test]
    fn duplicate_labels_on_a_page_shown_once() {
        let idx = vec![e(Page::Dock, "", "Dock", ""), e(Page::Dock, "Dock", "Dock", "")];
        assert_eq!(rank(&idx, "dock").len(), 1);
    }
}
