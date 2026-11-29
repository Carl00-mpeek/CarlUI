//! Menünün içeriği: sabitlenmiş uygulamalar ve klasörler. Kullanıcının kendi
//! düzeni olduğu için ayarların yanında, `%APPDATA%\CarlUI\start.json`'da
//! tutulur. Dosya ilk kez oluşturulurken Dosya Gezgini, Windows Ayarları ve
//! dock'ta sabitlenmiş uygulamalarla doldurulur.

use carlui_core::{config, paths, warn};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tile {
    pub name: String,
    /// Exe, .lnk ya da `shell:AppsFolder\<kimlik>`; ortam değişkeni içerebilir.
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
}

impl Tile {
    pub fn same(&self, o: &Tile) -> bool {
        self.path.eq_ignore_ascii_case(&o.path) || self.name.to_lowercase() == o.name.to_lowercase()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Item {
    App(Tile),
    Folder { name: String, apps: Vec<Tile> },
}

impl Item {
    pub fn name(&self) -> &str {
        match self {
            Item::App(t) => &t.name,
            Item::Folder { name, .. } => name,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub items: Vec<Item>,
    /// Tam Kaldırıcı kısayolu bir kez eklendi. Kullanıcı sonradan menüden
    /// çıkarırsa geri gelmesin diye ayrıca tutulur.
    #[serde(default)]
    pub remover: bool,
}

fn file() -> PathBuf {
    paths::config_file().with_file_name("start.json")
}

fn tile(name: &str, path: &str) -> Tile {
    Tile { name: name.into(), path: path.into(), args: String::new() }
}

fn remover() -> Tile {
    tile(t!("Tam Kaldırıcı", "Uninstaller"), &paths::sibling_exe("carlui-remover.exe").to_string_lossy())
}

impl Store {
    pub fn load() -> Self {
        match std::fs::read(file()) {
            Ok(b) => match serde_json::from_slice::<Self>(&b) {
                Ok(mut s) => {
                    if s.adopt(remover()) {
                        s.save();
                    }
                    s
                }
                Err(e) => {
                    warn!("start.json okunamadı ({e}); boş menüyle devam");
                    Self::default()
                }
            },
            Err(_) => {
                let s = Self::seed();
                s.save();
                s
            }
        }
    }

    /// Eski menülere kaldırıcı kısayolunu bir kereliğine ekler; değiştiyse doğru.
    fn adopt(&mut self, t: Tile) -> bool {
        if self.remover {
            return false;
        }
        self.remover = true;
        // İlk derlemenin kutucuğu, adı çakıştığı için CarlUI'nin kendi kaldırıcısını açıyordu.
        self.items.retain(|i| !matches!(i, Item::App(x) if x.path.to_lowercase().ends_with("carlui-uninstall.exe")));
        if !self.contains(None, &t) {
            self.items.push(Item::App(t));
        }
        true
    }

    fn seed() -> Self {
        let mut items = vec![
            Item::App(tile(t!("Dosya Gezgini", "File Explorer"), r"shell:AppsFolder\Microsoft.Windows.Explorer")),
            Item::App(tile(t!("Ayarlar", "Settings"), r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel")),
        ];
        for p in config::load().dock.pinned {
            if !p.path.to_lowercase().ends_with("explorer.exe") {
                items.push(Item::App(Tile { name: p.name, path: p.path, args: p.args }));
            }
        }
        items.push(Item::App(remover()));
        Self { items, remover: true }
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            if let Err(e) = std::fs::write(file(), json) {
                warn!("start.json yazılamadı: {e}");
            }
        }
    }

    /// Ana listede ya da `folder` içinde bu uygulama sabitli mi? Dock'tan gelen
    /// sabitlemeler exe yolu tuttuğu için ad da eşleşme sayılır.
    pub fn contains(&self, folder: Option<usize>, t: &Tile) -> bool {
        let same = |x: &Tile| x.same(t);
        match folder.and_then(|f| self.items.get(f)) {
            Some(Item::Folder { apps, .. }) => apps.iter().any(same),
            _ => self.items.iter().any(|i| matches!(i, Item::App(t) if same(t))),
        }
    }

    /// Ekle/çıkar (uygulama ekleme listesindeki onay işareti).
    pub fn toggle(&mut self, folder: Option<usize>, t: Tile) {
        let key = t.clone();
        let same = |x: &Tile| x.same(&key);
        match folder.and_then(|f| self.items.get_mut(f)) {
            Some(Item::Folder { apps, .. }) => match apps.iter().position(same) {
                Some(i) => {
                    apps.remove(i);
                }
                None => apps.push(t),
            },
            _ => match self.items.iter().position(|i| matches!(i, Item::App(x) if same(x))) {
                Some(i) => {
                    self.items.remove(i);
                }
                None => self.items.push(Item::App(t)),
            },
        }
    }

    /// Yeni boş klasör; konumu döner.
    pub fn new_folder(&mut self) -> usize {
        let n = self.items.iter().filter(|i| matches!(i, Item::Folder { .. })).count();
        let base = t!("Yeni klasör", "New folder");
        let name = if n == 0 { base.to_string() } else { format!("{base} {}", n + 1) };
        self.items.push(Item::Folder { name, apps: Vec::new() });
        self.items.len() - 1
    }

    /// Klasörü dağıt: içindekiler klasörün yerine ana listeye geçer.
    pub fn dissolve(&mut self, f: usize) {
        if let Some(Item::Folder { apps, .. }) = self.items.get(f).cloned() {
            self.items.splice(f..=f, apps.into_iter().map(Item::App));
        }
    }

    /// Klasördeki uygulamayı ana listeye, klasörün hemen arkasına taşır.
    pub fn move_out(&mut self, f: usize, i: usize) {
        if let Some(Item::Folder { apps, .. }) = self.items.get_mut(f) {
            if i < apps.len() {
                let t = apps.remove(i);
                self.items.insert(f + 1, Item::App(t));
            }
        }
    }

    pub fn remove(&mut self, folder: Option<usize>, i: usize) {
        match folder {
            Some(f) => {
                if let Some(Item::Folder { apps, .. }) = self.items.get_mut(f) {
                    if i < apps.len() {
                        apps.remove(i);
                    }
                }
            }
            None if i < self.items.len() => {
                self.items.remove(i);
            }
            None => {}
        }
    }

    /// Sürükle-bırak: `from` öğesini `to` konumuna taşır.
    pub fn reorder(&mut self, folder: Option<usize>, from: usize, to: usize) {
        fn mv<T>(v: &mut Vec<T>, from: usize, to: usize) {
            if from < v.len() {
                let x = v.remove(from);
                v.insert(to.min(v.len()), x);
            }
        }
        match folder {
            Some(f) => {
                if let Some(Item::Folder { apps, .. }) = self.items.get_mut(f) {
                    mv(apps, from, to);
                }
            }
            None => mv(&mut self.items, from, to),
        }
    }

    /// Ana listede bir uygulamayı başka bir öğenin üstüne bırakmak: hedef
    /// uygulamaysa ikisinden yeni klasör olur, klasörse içine girer.
    /// Yeni klasör oluştuysa konumu döner.
    pub fn merge(&mut self, from: usize, onto: usize) -> Option<usize> {
        if from == onto || from >= self.items.len() || onto >= self.items.len() {
            return None;
        }
        let Item::App(src) = self.items[from].clone() else { return None };
        let made = match &mut self.items[onto] {
            Item::Folder { apps, .. } => {
                apps.push(src);
                false
            }
            Item::App(dst) => {
                let dst = dst.clone();
                self.items[onto] = Item::Folder { name: t!("Klasör", "Folder").into(), apps: vec![dst, src] };
                true
            }
        };
        self.items.remove(from);
        let at = if from < onto { onto - 1 } else { onto };
        made.then_some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kaldirici_bir_kez_eklenir_ve_geri_gelmez() {
        let t = tile("Tam Kaldırıcı", "C:/x/carlui-remover.exe");
        let mut s: Store = serde_json::from_str(r#"{"items":[]}"#).unwrap();
        assert!(s.adopt(t.clone()));
        assert_eq!(s.items.len(), 1);
        s.remove(None, 0);
        assert!(!s.adopt(t));
        assert!(s.items.is_empty());
    }

    #[test]
    fn zaten_sabitliyse_cift_eklenmez() {
        let t = tile("Tam Kaldırıcı", "C:/x/carlui-remover.exe");
        let mut s = Store { items: vec![Item::App(t.clone())], remover: false };
        assert!(s.adopt(t));
        assert_eq!(s.items.len(), 1);
    }

    #[test]
    fn adopt_replaces_clashing_tile() {
        let old = tile("Tam Kaldırıcı", "C:/x/CarlUI-Uninstall.exe");
        let mut s = Store { items: vec![Item::App(old)], remover: false };
        assert!(s.adopt(tile("Tam Kaldırıcı", "C:/x/carlui-remover.exe")));
        assert!(matches!(&s.items[..], [Item::App(t)] if t.path.ends_with("carlui-remover.exe")));
    }
}

#[cfg(test)]
mod ops {
    use super::*;

    fn app(n: &str) -> Item {
        Item::App(tile(n, &format!("C:/{n}.exe")))
    }

    fn names(s: &Store) -> Vec<String> {
        s.items
            .iter()
            .map(|i| match i {
                Item::App(t) => t.name.clone(),
                Item::Folder { apps, .. } => format!("[{}]", apps.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(",")),
            })
            .collect()
    }

    fn store(n: &[&str]) -> Store {
        Store { items: n.iter().map(|n| app(n)).collect(), remover: true }
    }

    #[test]
    fn same_matches_path_or_name_ignoring_case() {
        assert!(tile("A", "C:/X.exe").same(&tile("b", "c:/x.EXE")));
        assert!(tile("Steam", "C:/a.lnk").same(&tile("steam", "D:/b.exe")));
        assert!(!tile("A", "C:/a.exe").same(&tile("B", "C:/b.exe")));
    }

    #[test]
    fn toggle_and_contains() {
        let mut s = store(&["a"]);
        assert!(s.contains(None, &tile("A", "elsewhere")));
        s.toggle(None, tile("b", "C:/b.exe"));
        assert_eq!(names(&s), ["a", "b"]);
        s.toggle(None, tile("x", "c:/A.EXE"));
        assert_eq!(names(&s), ["b"]);
        let f = s.new_folder();
        s.toggle(Some(f), tile("c", "C:/c.exe"));
        assert!(s.contains(Some(f), &tile("c", "")));
        assert!(!s.contains(None, &tile("c", "")));
        s.toggle(Some(f), tile("c", "C:/c.exe"));
        assert!(!s.contains(Some(f), &tile("c", "")));
    }

    #[test]
    fn merge_makes_folder_then_fills_it() {
        let mut s = store(&["a", "b", "c"]);
        assert_eq!(s.merge(0, 2), Some(1));
        assert_eq!(names(&s), ["b", "[c,a]"]);
        assert_eq!(s.merge(0, 1), None); // klasöre girdi, yeni klasör yok
        assert_eq!(names(&s), ["[c,a,b]"]);
        assert_eq!(s.merge(0, 0), None);
        assert_eq!(s.merge(5, 0), None);
        assert_eq!(s.merge(0, 9), None);
    }

    #[test]
    fn folder_cannot_be_merged_onto_something() {
        let mut s = store(&["a"]);
        s.new_folder();
        assert_eq!(s.merge(1, 0), None);
        assert_eq!(s.items.len(), 2);
    }

    #[test]
    fn dissolve_and_move_out() {
        let mut s = store(&["a", "b", "c", "d"]);
        s.merge(1, 2); // a [c,b] d
        assert_eq!(names(&s), ["a", "[c,b]", "d"]);
        s.move_out(1, 0);
        assert_eq!(names(&s), ["a", "[b]", "c", "d"]);
        s.move_out(1, 7); // geçersiz: değişmez
        s.move_out(0, 0); // klasör değil: değişmez
        assert_eq!(names(&s), ["a", "[b]", "c", "d"]);
        s.dissolve(1);
        assert_eq!(names(&s), ["a", "b", "c", "d"]);
        s.dissolve(0);
        s.dissolve(99);
        assert_eq!(s.items.len(), 4);
    }

    #[test]
    fn reorder_and_remove_clamp() {
        let mut s = store(&["a", "b", "c"]);
        s.reorder(None, 0, 99);
        assert_eq!(names(&s), ["b", "c", "a"]);
        s.reorder(None, 2, 0);
        assert_eq!(names(&s), ["a", "b", "c"]);
        s.reorder(None, 9, 0);
        s.remove(None, 9);
        s.remove(Some(9), 0);
        assert_eq!(names(&s), ["a", "b", "c"]);
        s.merge(0, 1); // [b,a] c
        s.reorder(Some(0), 1, 0);
        assert_eq!(names(&s), ["[a,b]", "c"]);
        s.remove(Some(0), 0);
        s.remove(None, 1);
        assert_eq!(names(&s), ["[b]"]);
    }

    #[test]
    fn new_folder_names_count_up() {
        let mut s = store(&[]);
        s.new_folder();
        s.new_folder();
        let n: Vec<&str> = s.items.iter().map(Item::name).collect();
        assert_ne!(n[0], n[1]);
        assert!(n[1].ends_with(" 2"));
    }

    #[test]
    fn json_roundtrip() {
        let mut s = store(&["a", "b"]);
        s.merge(0, 1);
        let back: Store = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }
}
