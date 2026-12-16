//! Tek panel: nerede olduğu, içeriği, süzgeç, sıralama ve seçim. Disk okuması
//! burada yapılmaz; `Ui` arka planda okur ve sonucu `set` ile verir.

use crate::{arc, fsx::Entry};
use std::{
    cmp::Ordering,
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Loc {
    /// Bu bilgisayar: sürücüler.
    Drives,
    Dir(PathBuf),
    /// Zip içi: arşiv dosyası ve içindeki klasör ("" = kök).
    Zip(PathBuf, String),
    /// Arama sonuçları: sorgu ve aranan yerin adı.
    Search(String, String),
    /// Geri Dönüşüm Kutusu (tüm sürücüler).
    Trash,
}

impl Loc {
    pub fn dir(&self) -> Option<&Path> {
        match self {
            Loc::Dir(p) => Some(p),
            _ => None,
        }
    }
}

/// Salt okunur açılmış arşiv (rar, 7z…): arşiv dosyası ve geçici kök.
#[derive(Clone, Debug)]
pub struct Unpacked {
    pub archive: PathBuf,
    pub root: PathBuf,
}

pub struct Panel {
    pub loc: Loc,
    pub all: Vec<Entry>,
    /// `all` içindeki sıralar: süzülmüş ve sıralanmış.
    pub view: Vec<usize>,
    /// Seçili öğeler (`all` sırası).
    pub sel: HashSet<usize>,
    /// İmleç: `view` içindeki konum.
    pub cursor: usize,
    anchor: usize,
    pub scroll: usize,
    pub rows: usize,
    /// 0 ad, 1 boyut, 2 tarih; ikinci öğe: azalan.
    pub sort: (u8, bool),
    pub filter: String,
    pub back: Vec<Loc>,
    /// İleri geçmişi (geri gidilince dolar, yeni gezintide boşalır).
    pub fwd: Vec<Loc>,
    pub loading: bool,
    pub error: Option<String>,
    /// Yükleme kuşağı: eski yanıtlar yok sayılır.
    pub gen: u64,
    pub zip: Option<Arc<Vec<arc::Item>>>,
    pub unpacked: Option<Unpacked>,
    /// Klasörün değişme zamanı (kendiliğinden yenileme için).
    pub stamp: u64,
    /// Yeniden yüklenince seçilecek adlar.
    pub keep: Vec<String>,
    /// Görünen satırlarda adın bittiği yer (listeye göre x; çizimde ölçülür).
    pub name_end: Vec<f32>,
    pub search_done: bool,
}

/// Doğal sıralama: "dosya2" < "dosya10".
/// Türkçe alfabe sırası: c < ç < d, g < ğ, ı < i, o < ö, s < ş, u < ü.
fn rank(c: char) -> (char, u8) {
    match c {
        'ç' => ('c', 1),
        'ğ' => ('g', 1),
        'ı' => ('i', 0),
        'i' => ('i', 1),
        'ö' => ('o', 1),
        'ş' => ('s', 1),
        'ü' => ('u', 1),
        c => (c, 0),
    }
}

fn lower(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'I' => vec!['ı'],
            'İ' => vec!['i'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

pub fn natural(a: &str, b: &str) -> Ordering {
    let (a, b) = (lower(a), lower(b));
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    n.push(c);
                    x.next();
                }
                let mut m = String::new();
                while let Some(d) = y.peek().copied().filter(char::is_ascii_digit) {
                    m.push(d);
                    y.next();
                }
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return rank(c).cmp(&rank(d));
                }
                x.next();
                y.next();
            }
        }
    }
}

impl Panel {
    pub fn new(loc: Loc) -> Self {
        Self {
            loc,
            all: Vec::new(),
            view: Vec::new(),
            sel: HashSet::new(),
            cursor: 0,
            anchor: 0,
            scroll: 0,
            rows: 10,
            sort: (0, false),
            filter: String::new(),
            back: Vec::new(),
            fwd: Vec::new(),
            loading: false,
            error: None,
            gen: 0,
            zip: None,
            unpacked: None,
            stamp: 0,
            keep: Vec::new(),
            name_end: Vec::new(),
            search_done: true,
        }
    }

    /// Yeni yere geçer (geri geçmişine eklenir); içerik `Ui` tarafından yüklenir.
    pub fn go(&mut self, loc: Loc) {
        if loc != self.loc {
            self.fwd.clear();
            let old = std::mem::replace(&mut self.loc, loc);
            if !matches!(old, Loc::Search(..)) {
                self.back.push(old);
                if self.back.len() > 50 {
                    self.back.remove(0);
                }
            }
        }
        // Salt okunur arşivin dışına çıkıldı mı.
        if let Some(u) = &self.unpacked {
            let inside = self.loc.dir().is_some_and(|d| crate::fsx::inside(d, &u.root));
            if !inside {
                self.unpacked = None;
            }
        }
        if !matches!(self.loc, Loc::Zip(..)) {
            self.zip = None;
        }
        self.filter.clear();
        self.all.clear();
        self.view.clear();
        self.sel.clear();
        self.cursor = 0;
        self.scroll = 0;
        self.error = None;
        self.keep.clear();
    }

    /// Bir üst konum; yoksa None.
    pub fn parent(&self) -> Option<(Loc, String)> {
        match &self.loc {
            Loc::Drives | Loc::Search(..) | Loc::Trash => None,
            Loc::Dir(p) => {
                // Açılmış arşivin kökünden yukarı: arşivin bulunduğu klasör.
                if let Some(u) = &self.unpacked {
                    if p == &u.root {
                        let name = u.archive.file_name()?.to_string_lossy().into_owned();
                        return Some((Loc::Dir(u.archive.parent()?.to_path_buf()), name));
                    }
                }
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Some(match p.parent() {
                    Some(par) => (Loc::Dir(par.to_path_buf()), name),
                    None => (Loc::Drives, p.to_string_lossy().into_owned()),
                })
            }
            Loc::Zip(f, inner) => {
                if inner.is_empty() {
                    let name = f.file_name()?.to_string_lossy().into_owned();
                    Some((Loc::Dir(f.parent()?.to_path_buf()), name))
                } else {
                    let (up, name) = inner.rsplit_once('/').unwrap_or(("", inner));
                    Some((Loc::Zip(f.clone(), up.to_string()), name.to_string()))
                }
            }
        }
    }

    pub fn set(&mut self, entries: Vec<Entry>) {
        let keep: HashSet<String> = if self.keep.is_empty() { self.selected().map(|e| e.name.clone()).collect() } else { std::mem::take(&mut self.keep).into_iter().collect() };
        let at = self.view.get(self.cursor).and_then(|&i| self.all.get(i)).map(|e| e.name.clone());
        self.all = entries;
        self.sel = self.all.iter().enumerate().filter(|(_, e)| keep.contains(&e.name)).map(|(i, _)| i).collect();
        self.loading = false;
        self.refilter();
        let first_kept = self.view.iter().position(|&i| self.sel.contains(&i));
        let at = first_kept.or_else(|| at.and_then(|n| self.view.iter().position(|&i| self.all[i].name == n)));
        self.cursor = at.unwrap_or(0).min(self.view.len().saturating_sub(1));
        self.reveal();
    }

    pub fn refilter_keep(&mut self, hidden: bool) {
        let at = self.view.get(self.cursor).copied();
        self.refilter_with(hidden);
        self.cursor = at.and_then(|a| self.view.iter().position(|&i| i == a)).unwrap_or(0);
        self.reveal();
    }

    fn refilter(&mut self) {
        self.refilter_with(crate::ui::show_hidden());
    }

    fn refilter_with(&mut self, hidden: bool) {
        let f = crate::search::Query::new(&self.filter);
        let mut v: Vec<usize> = (0..self.all.len()).filter(|&i| (hidden || !self.all[i].hidden) && !crate::ui::pick_hides(&self.all[i]) && (f.is_empty() || f.hit(&self.all[i].name))).collect();
        let all = &self.all;
        let (col, desc) = self.sort;
        let drives = matches!(self.loc, Loc::Drives);
        v.sort_by(|&a, &b| {
            let (x, y) = (&all[a], &all[b]);
            if drives {
                return x.path.cmp(&y.path);
            }
            // Klasörler her zaman üstte.
            let o = y.dir.cmp(&x.dir).then_with(|| {
                let o = match col {
                    1 => x.size.cmp(&y.size),
                    2 => x.mtime.cmp(&y.mtime),
                    _ => Ordering::Equal,
                };
                let o = if desc { o.reverse() } else { o };
                o.then_with(|| {
                    let n = natural(&x.name, &y.name);
                    if desc && col == 0 {
                        n.reverse()
                    } else {
                        n
                    }
                })
            });
            // Aramada aynı adlar yola göre.
            o.then_with(|| x.path.cmp(&y.path))
        });
        self.sel.retain(|i| v.contains(i));
        self.view = v;
    }

    pub fn sort_by(&mut self, col: u8) {
        self.sort = if self.sort.0 == col { (col, !self.sort.1) } else { (col, col != 0) };
        let hidden = crate::ui::show_hidden();
        self.refilter_keep(hidden);
    }

    pub fn current(&self) -> Option<&Entry> {
        self.view.get(self.cursor).and_then(|&i| self.all.get(i))
    }

    /// Seçili öğeler; seçim yoksa imleçteki öğe.
    pub fn selected(&self) -> impl Iterator<Item = &Entry> {
        let use_sel = !self.sel.is_empty();
        let cur = if use_sel { None } else { self.view.get(self.cursor).copied() };
        self.view.iter().filter(move |i| if use_sel { self.sel.contains(i) } else { Some(**i) == cur }).map(|&i| &self.all[i])
    }

    pub fn picked(&self) -> Vec<Entry> {
        self.selected().cloned().collect()
    }

    pub fn reveal(&mut self) {
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.rows > 0 && self.cursor >= self.scroll + self.rows {
            self.scroll = self.cursor + 1 - self.rows;
        }
        self.clamp_scroll();
    }

    pub fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.min(self.view.len().saturating_sub(self.rows.max(1)));
    }

    /// İmleci taşır; `extend` (Shift) aralığı seçer.
    pub fn step(&mut self, by: isize, extend: bool) {
        if self.view.is_empty() {
            return;
        }
        let to = (self.cursor as isize + by).clamp(0, self.view.len() as isize - 1) as usize;
        if extend {
            if self.sel.is_empty() {
                self.anchor = self.cursor;
            }
            self.select_range(self.anchor, to);
        } else {
            self.sel.clear();
            self.anchor = to;
        }
        self.cursor = to;
        self.reveal();
    }

    fn select_range(&mut self, a: usize, b: usize) {
        let (lo, hi) = (a.min(b), a.max(b));
        self.sel = self.view[lo..=hi.min(self.view.len().saturating_sub(1))].iter().copied().collect();
    }

    /// Fareyle tıklama: Ctrl tek tek, Shift aralık seçer.
    pub fn click_row(&mut self, pos: usize, ctrl: bool, shift: bool) {
        if pos >= self.view.len() {
            return;
        }
        let i = self.view[pos];
        if shift {
            self.select_range(self.anchor.min(self.view.len() - 1), pos);
        } else if ctrl {
            if !self.sel.remove(&i) {
                self.sel.insert(i);
            }
            self.anchor = pos;
        } else {
            self.sel.clear();
            self.sel.insert(i);
            self.anchor = pos;
        }
        self.cursor = pos;
    }

    pub fn toggle_current(&mut self) {
        if let Some(&i) = self.view.get(self.cursor) {
            if !self.sel.remove(&i) {
                self.sel.insert(i);
            }
        }
        self.step(1, false);
        // `step` seçimi temizler; Insert ile seçim korunmalı.
    }

    /// Fareyle çizilen çerçeve: `base` (Ctrl ile korunan seçim) ile
    /// `a..=b` satırları.
    pub fn select_band(&mut self, base: &HashSet<usize>, a: usize, b: usize) {
        let (lo, hi) = (a.min(b), a.max(b));
        self.sel = base.clone();
        if let Some(rows) = self.view.get(lo..=hi.min(self.view.len().saturating_sub(1))) {
            self.sel.extend(rows.iter().copied());
        }
        self.cursor = b.min(self.view.len().saturating_sub(1));
        self.anchor = a.min(self.view.len().saturating_sub(1));
    }

    pub fn select_all(&mut self) {
        self.sel = self.view.iter().copied().collect();
    }

    pub fn is_selected(&self, i: usize) -> bool {
        self.sel.contains(&i)
    }

    /// Yazma yapılabilecek klasör (disk klasörü ve salt okunur arşiv değil).
    pub fn writable_dir(&self) -> Option<&Path> {
        if self.unpacked.is_some() {
            return None;
        }
        self.loc.dir()
    }

    pub fn read_only(&self) -> bool {
        self.unpacked.is_some() || matches!(self.loc, Loc::Drives | Loc::Search(..) | Loc::Trash)
    }

    /// Pencere başlığı (Gezgin gibi): tek öğe seçiliyse onun adı, yoksa
    /// bulunulan klasörün adı.
    pub fn caption(&self) -> String {
        if self.sel.len() == 1 {
            if let Some(e) = self.sel.iter().next().and_then(|&i| self.all.get(i)) {
                return e.name.clone();
            }
        }
        let t = self.title();
        match &self.loc {
            Loc::Dir(_) | Loc::Zip(..) => t.trim_end_matches('\\').rsplit('\\').next().filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or(t),
            _ => t,
        }
    }

    pub fn title(&self) -> String {
        match &self.loc {
            Loc::Drives => t!("Bu bilgisayar", "This PC").into(),
            Loc::Dir(p) => match &self.unpacked {
                Some(u) => {
                    let rel = p.strip_prefix(&u.root).ok().map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
                    let a = u.archive.to_string_lossy();
                    if rel.is_empty() {
                        a.into_owned()
                    } else {
                        format!("{a}\\{rel}")
                    }
                }
                None => p.to_string_lossy().into_owned(),
            },
            Loc::Zip(f, inner) => {
                if inner.is_empty() {
                    f.to_string_lossy().into_owned()
                } else {
                    format!("{}\\{}", f.to_string_lossy(), inner.replace('/', "\\"))
                }
            }
            Loc::Search(q, place) => t!(format!("“{q}” · {place}"), format!("“{q}” · {place}")),
            Loc::Trash => t!("Geri Dönüşüm Kutusu", "Recycle Bin").into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["dosya10", "Dosya2", "dosya1", "çanta", "cep"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["cep", "çanta", "dosya1", "Dosya2", "dosya10"]);
    }

    fn entries(names: &[(&str, bool)]) -> Vec<Entry> {
        names.iter().map(|(n, d)| Entry { name: n.to_string(), path: PathBuf::from(format!("C:\\x\\{n}")), dir: *d, ..Default::default() }).collect()
    }

    #[test]
    fn selection_and_parent() {
        let mut p = Panel::new(Loc::Dir(PathBuf::from("C:\\x")));
        p.set(entries(&[("b.txt", false), ("a", true), ("c.txt", false)]));
        assert_eq!(p.current().unwrap().name, "a");
        p.click_row(1, false, false);
        p.click_row(2, false, true);
        assert_eq!(p.picked().len(), 2);
        p.click_row(0, true, false);
        assert_eq!(p.picked().len(), 3);
        p.filter = "c".into();
        p.refilter_keep(true);
        assert_eq!(p.view.len(), 1);
        assert_eq!(p.parent().unwrap().0, Loc::Dir(PathBuf::from("C:\\")));
        let z = Panel::new(Loc::Zip(PathBuf::from("C:\\a.zip"), "k/l".into()));
        assert_eq!(z.parent().unwrap(), (Loc::Zip(PathBuf::from("C:\\a.zip"), "k".into()), "l".into()));
        let r = Panel::new(Loc::Dir(PathBuf::from("C:\\")));
        assert_eq!(r.parent().unwrap().0, Loc::Drives);
    }
}
