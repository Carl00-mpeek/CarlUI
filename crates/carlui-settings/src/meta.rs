//! Ayar satırları hakkında, bütün sayfaların bir kez görünmeden çizilmesiyle
//! (bkz. `find::build`) çıkarılan bilgiler:
//!
//! - **Dizin dosyası** (`%LOCALAPPDATA%\CarlUI\settings-index.txt`): adadaki
//!   arama (Win / Ctrl+Space) CarlUI ayarlarını da bulsun diye. Sonuca
//!   tıklayınca `carlui-settings --jump <sayfa> <başlık>` o satıra gider.
//! - **"Yeni" rozeti**: güncellemeden sonra önceki sürümün dizininde olmayan
//!   satırlar ve bölümler; kenar çubuğunda o sayfanın yanında nokta. Bir
//!   sonraki güncellemeye kadar kalır. Başka bir ayar açılınca görünen satırlar
//!   rozet almaz: önceki dizinde yoklukları yeni oldukları anlamına gelmez.
//! - **Bölümü varsayılana döndür**: her bölümdeki denetimlerin (`Act::Edit`,
//!   `Act::Slider`) kapanışları ayarın bir kopyasına uygulanır; değişen
//!   alanlar o bölümün alanlarıdır. Elle liste tutulmaz, yeni eklenen her ayar
//!   kendiliğinden kapsanır. Listeler (sabitlenenler, klasör yığınları …) ve
//!   metin alanları sıfırlanmaz; yalnızca tek değerli ayarlar.

use crate::{find::fold, find::Entry, pages::Page, Act, App};
use carlui_core::config::Config;
use carlui_ui::paint::{Align, R};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::Instant,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAGIC: &str = "carlui-settings-index";

/// Ayar içindeki bir alanın yolu (ör. `["dock", "icon_size"]`).
type Path = Vec<String>;

#[derive(Default)]
struct State {
    /// Şu an çizilen sayfa (bölüm başlıkları düğmelerini bilsin diye).
    page: Option<Page>,
    /// (sayfa, bölüm) → bölümün denetlediği alanlar.
    keys: HashMap<(Page, String), Vec<Path>>,
    /// Varsayılandan farklı bölümler (düğme yalnızca bunlarda çıkar).
    changed: HashSet<(Page, String)>,
    /// `changed` hangi ayara göre hesaplandı.
    seen: Option<Config>,
    /// Bu sürümde yeni olan başlıklar (`fold` edilmiş) ve sayfaları.
    new: HashSet<String>,
    new_pages: HashSet<Page>,
    /// "Varsayılana döndür" bir kez tıklandı, onay bekliyor.
    armed: Option<((Page, String), Instant)>,
}

thread_local! {
    static S: RefCell<State> = RefCell::default();
    static PROBING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn index_file() -> PathBuf {
    carlui_core::paths::data_dir().join("settings-index.txt")
}

fn new_file() -> PathBuf {
    carlui_core::paths::data_dir().join("settings-new.txt")
}

fn lang() -> &'static str {
    if carlui_core::lang::is_tr() {
        "tr"
    } else {
        "en"
    }
}

/// Bölüm denetimleri ayarın kopyasında deneniyor: pencere açan denetimler
/// (renk, dosya seçici) bu sırada hiçbir şey yapmamalı.
pub fn probing() -> bool {
    PROBING.with(|p| p.get())
}

pub fn set_page(page: Option<Page>) {
    S.with(|s| s.borrow_mut().page = page);
}

pub fn page() -> Option<Page> {
    S.with(|s| s.borrow().page)
}

pub fn is_new(label: &str) -> bool {
    S.with(|s| {
        let s = s.borrow();
        !s.new.is_empty() && s.new.contains(&fold(label.trim()))
    })
}

pub fn page_has_new(page: Page) -> bool {
    S.with(|s| s.borrow().new_pages.contains(&page))
}

pub fn changed(page: Page, section: &str) -> bool {
    S.with(|s| s.borrow().changed.contains(&(page, section.to_string())))
}

pub fn disarm() {
    S.with(|s| s.borrow_mut().armed = None);
}

pub fn armed(page: Page, section: &str) -> bool {
    S.with(|s| s.borrow().armed.as_ref().is_some_and(|((p, t), at)| *p == page && t == section && at.elapsed().as_secs() < 4))
}

/// Dizin çıkarıldıktan sonra: bölüm alanları, "yeni" listesi ve dizin dosyası.
/// `hits` dizin çizilirken toplanan tıklama alanlarıdır (`Entry::hit` bunun içine işaret eder).
/// `steady`: bkz. `news`.
pub fn init(app: &App, index: &[Entry], hits: &[(R, Act)], steady: Option<&HashSet<String>>) {
    PROBING.with(|p| p.set(true));
    let keys = section_keys(&app.cfg, index, hits);
    PROBING.with(|p| p.set(false));
    // Dil seçici denenirken arayüz dili de değişir; geri al.
    carlui_core::lang::apply(&app.cfg.general.language);
    if std::env::var_os("CARLUI_META_DEBUG").is_some() {
        let mut v: Vec<_> = keys.iter().map(|((p, s), k)| format!("{p:?}/{s}: {}", k.iter().map(|k| k.join(".")).collect::<Vec<_>>().join(", "))).collect();
        v.sort();
        carlui_core::info!("ayarlar: bölüm alanları\n{}", v.join("\n"));
    }
    let (new, new_pages) = news(index, steady);
    S.with(|s| {
        let mut s = s.borrow_mut();
        s.keys = keys;
        s.new = new;
        s.new_pages = new_pages;
        s.seen = None;
    });
    refresh(&app.cfg);
}

/// Ayar değiştiyse hangi bölümlerin varsayılandan farklı olduğunu yeniden hesaplar.
pub fn refresh(cfg: &Config) {
    let stale = S.with(|s| s.borrow().seen.as_ref() != Some(cfg));
    if !stale {
        return;
    }
    let cur = serde_json::to_value(cfg).unwrap_or(Value::Null);
    let def = serde_json::to_value(Config::default()).unwrap_or(Value::Null);
    S.with(|s| {
        let mut s = s.borrow_mut();
        let changed = s.keys.iter().filter(|(_, paths)| paths.iter().any(|p| get(&cur, p) != get(&def, p))).map(|(k, _)| k.clone()).collect();
        s.changed = changed;
        s.seen = Some(cfg.clone());
    });
}

/// "Varsayılana döndür" tıklandı: ilk tıklama onay ister, ikincisi uygular.
/// Uygulandıysa yeni ayarı döndürür.
pub fn reset_click(cfg: &Config, page: Page, section: &str) -> Option<Config> {
    if !armed(page, section) {
        S.with(|s| s.borrow_mut().armed = Some(((page, section.to_string()), Instant::now())));
        return None;
    }
    S.with(|s| s.borrow_mut().armed = None);
    let paths = S.with(|s| s.borrow().keys.get(&(page, section.to_string())).cloned())?;
    let out = reset(cfg, &paths);
    carlui_core::info!("ayarlar: \"{section}\" bölümü varsayılana döndürüldü ({} alan)", paths.len());
    Some(out)
}

/// `paths` alanlarını varsayılan değerlerine döndürür, gerisine dokunmaz.
pub fn reset(cfg: &Config, paths: &[Path]) -> Config {
    let mut cur = serde_json::to_value(cfg).unwrap_or(Value::Null);
    let def = serde_json::to_value(Config::default()).unwrap_or(Value::Null);
    for p in paths {
        if let (Some(d), Some(slot)) = (get(&def, p).cloned(), get_mut(&mut cur, p)) {
            *slot = d;
        }
    }
    serde_json::from_value(cur).unwrap_or_else(|_| cfg.clone())
}

fn get<'a>(v: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get(k.as_str()))
}

fn get_mut<'a>(v: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    path.iter().try_fold(v, |v, k| v.get_mut(k.as_str()))
}

/// İki değer arasında farklı olan tek değerli alanlar. Listeler (ve
/// içindekiler) ile metinler bilerek dışarıda: kullanıcının verisidir.
fn diff(a: &Value, b: &Value, path: &mut Path, out: &mut Vec<Path>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, va) in x {
                if let Some(vb) = y.get(k) {
                    path.push(k.clone());
                    diff(va, vb, path, out);
                    path.pop();
                }
            }
        }
        (Value::Array(_), _) | (_, Value::Array(_)) => {}
        _ if a != b => {
            // Metin alanı yalnızca seçenek gibi davranıyorsa (iki taraf da kısa,
            // boşluksuz bir ad) sayılır: ör. "bottom" → "left".
            let enum_like = |v: &Value| v.as_str().is_none_or(|s| !s.is_empty() && s.len() <= 24 && !s.contains([' ', '\\', '/', ':']));
            if enum_like(a) && enum_like(b) && !out.contains(path) {
                out.push(path.clone());
            }
        }
        _ => {}
    }
}

/// Her bölümün denetimlerini ayarın kopyasına uygulayıp değişen alanları bulur.
fn section_keys(cfg: &Config, index: &[Entry], hits: &[(R, Act)]) -> HashMap<(Page, String), Vec<Path>> {
    let base = serde_json::to_value(cfg).unwrap_or(Value::Null);
    let mut out = HashMap::new();
    for (i, e) in index.iter().enumerate() {
        if !e.is_section() {
            continue;
        }
        // Bölüm, aynı sayfadaki bir sonraki bölüme ya da sayfa sonuna kadar sürer.
        let start = e.hit.unwrap_or(0);
        let end = index[i + 1..].iter().find_map(|n| n.hit).unwrap_or(hits.len());
        let mut paths = Vec::new();
        for (_, act) in hits.get(start..end.max(start)).unwrap_or(&[]) {
            let mut probes: Vec<Config> = Vec::new();
            match act {
                Act::Edit(f) => {
                    let mut c = cfg.clone();
                    f(&mut c);
                    probes.push(c);
                }
                Act::Slider(f, _) => {
                    for v in [0.0, 1.0] {
                        let mut c = cfg.clone();
                        f(&mut c, v);
                        probes.push(c);
                    }
                }
                _ => {}
            }
            for c in probes {
                let v = serde_json::to_value(&c).unwrap_or(Value::Null);
                diff(&base, &v, &mut Vec::new(), &mut paths);
            }
        }
        if !paths.is_empty() {
            out.insert((e.page, e.section.clone()), paths);
        }
    }
    out
}

/// Dizin dosyasının satırları: sayfa, sayfa adı, bölüm, başlık.
fn lines(index: &[Entry]) -> Vec<String> {
    let clean = |s: &str| s.replace(['\t', '\r', '\n'], " ");
    let mut seen = HashSet::new();
    index
        .iter()
        .filter(|e| !e.label.trim().is_empty() && seen.insert((e.page, fold(&e.label))))
        .map(|e| format!("{}\t{}\t{}\t{}", e.page.arg(), clean(e.page.title()), clean(&e.section), clean(e.label.trim())))
        .collect()
}

fn header() -> String {
    format!("{MAGIC}\t{VERSION}\t{}", lang())
}

pub fn labels(index: &[Entry]) -> HashSet<String> {
    index.iter().map(|e| fold(e.label.trim())).collect()
}

/// Dizin dosyası başka bir sürümden mi kaldı?
pub fn updated() -> bool {
    let old = std::fs::read_to_string(index_file()).unwrap_or_default();
    let mut head = old.lines().next().unwrap_or("").split('\t');
    head.next() == Some(MAGIC) && head.next() != Some(VERSION)
}

/// Bütün açma kapamaları ters çevrilmiş ayar: bunlara bağlı satırlar onunla
/// çizilince kaybolur.
pub fn flipped(cfg: &Config) -> Config {
    fn flip(v: &mut Value) {
        match v {
            Value::Bool(b) => *b = !*b,
            Value::Object(m) => m.values_mut().for_each(flip),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(cfg).unwrap_or(Value::Null);
    flip(&mut v);
    serde_json::from_value(v).unwrap_or_else(|_| cfg.clone())
}

/// Önceki sürümde olmayan ve başka bir ayara bağlı olmayan başlıklar.
fn fresh(labels: &HashSet<String>, before: &HashSet<String>, steady: Option<&HashSet<String>>) -> HashSet<String> {
    labels.iter().filter(|l| !before.contains(*l) && steady.is_none_or(|s| s.contains(*l))).cloned().collect()
}

/// Önceki sürümün dizinine göre bu sürümde yeni olanlar; dizin dosyasını da
/// yazar. `steady`: açma kapamalar tersken ve varsayılan ayarla da görünen başlıklar.
fn news(index: &[Entry], steady: Option<&HashSet<String>>) -> (HashSet<String>, HashSet<Page>) {
    let body = lines(index);
    let labels = labels(index);
    let old = std::fs::read_to_string(index_file()).unwrap_or_default();
    let mut it = old.lines();
    let head: Vec<&str> = it.next().unwrap_or("").split('\t').collect();
    let mut new: HashSet<String> = HashSet::new();
    if head.first() == Some(&MAGIC) && head.get(2) == Some(&lang()) {
        if head.get(1) != Some(&VERSION) {
            // Güncelleme sonrası ilk açılış: farkı bul ve bu sürüm için sakla.
            let before: HashSet<String> = it.filter_map(|l| l.split('\t').nth(3)).map(|l| fold(l.trim())).collect();
            new = fresh(&labels, &before, steady);
            let mut text = header();
            for l in &new {
                text.push('\n');
                text.push_str(l);
            }
            let _ = std::fs::write(new_file(), text);
        } else {
            let saved = std::fs::read_to_string(new_file()).unwrap_or_default();
            let mut sl = saved.lines();
            if sl.next() == Some(header().as_str()) {
                new = sl.map(str::to_string).filter(|l| labels.contains(l)).collect();
            }
        }
    }
    let mut text = header();
    for l in &body {
        text.push('\n');
        text.push_str(l);
    }
    if old != text {
        let tmp = index_file().with_extension(format!("txt.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, &text).is_ok() && std::fs::rename(&tmp, index_file()).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    let pages = index.iter().filter(|e| new.contains(&fold(e.label.trim()))).map(|e| e.page).collect();
    (new, pages)
}

/// "Yeni" rozeti; `x` sol kenar, `cy` dikey orta. Genişliğini döndürür.
pub fn badge(p: &mut crate::ui::P, x: f32, cy: f32) -> f32 {
    let t = carlui_core::t!("Yeni", "New");
    let w = p.fonts.width(t, 10.5, true) + 12.0;
    let r = R::new(x, cy - 8.5, w, 17.0);
    p.round(r, 8.5, p.accent, 0.9);
    p.text(t, r, 10.5, true, 0xFFFFFF, 1.0, Align::Center);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(s: &str) -> Path {
        s.split('.').map(str::to_string).collect()
    }

    #[test]
    fn reset_restores_only_given_fields() {
        let mut c = Config::default();
        c.dock.icon_size += 7.0;
        c.dock.show_search = !c.dock.show_search;
        let r = reset(&c, &[path("dock.icon_size")]);
        assert_eq!(r.dock.icon_size, Config::default().dock.icon_size);
        assert_eq!(r.dock.show_search, c.dock.show_search);
    }

    #[test]
    fn rows_behind_a_toggle_are_not_new() {
        let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        let now = set(&["imlec", "stil", "yeni ayar"]);
        assert_eq!(fresh(&now, &set(&["imlec"]), Some(&set(&["imlec", "yeni ayar"]))), set(&["yeni ayar"]));
    }

    #[test]
    fn flipped_turns_every_toggle() {
        let c = Config::default();
        let f = flipped(&c);
        assert_eq!(f.cursor.enabled, !c.cursor.enabled);
        assert_eq!(f.dock.icon_size, c.dock.icon_size);
        assert!(flipped(&f) == c);
    }

    #[test]
    fn diff_skips_lists_and_free_text() {
        let a = serde_json::json!({"d": {"n": 1, "list": [1, 2], "name": "bottom", "path": "C:\\x"}});
        let b = serde_json::json!({"d": {"n": 2, "list": [1], "name": "left", "path": "D:\\y"}});
        let mut out = Vec::new();
        diff(&a, &b, &mut Vec::new(), &mut out);
        out.sort();
        assert_eq!(out, vec![path("d.n"), path("d.name")]);
    }
}
