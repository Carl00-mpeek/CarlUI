//! Sol menüdeki klasör ağacı: açık klasör, onu içeren köke (sabitlenen klasör, bilinen klasör
//! ya da sürücü) kadar satır satır gösterilir, altına alt klasörleri dizilir.

use super::{fsx, panel, Entry};
use std::path::{Path, PathBuf};

/// Kökün altındaki bir satır.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub path: PathBuf,
    /// Kökten kaç basamak içeride (ilk basamak 1).
    pub depth: usize,
}

#[derive(Default)]
pub struct Tree {
    /// Satırların altına dizildiği kök.
    pub root: Option<PathBuf>,
    pub rows: Vec<Row>,
    /// Ağacın kurulduğu klasör ve listenin kimliği; değişmedikçe yeniden kurulmaz.
    cur: Option<PathBuf>,
    key: (usize, u64, usize, bool, usize),
}

impl Tree {
    /// Çizimden önce çağrılır; açık klasörün yeri değiştiyse `true` döner.
    /// `kids` panelin listesidir, yüklenirken `None`: o sürede eski ağaç durur ki satırlar
    /// kapanıp yeniden açılmasın. Eski ağaçta olmayan klasörde alt klasörler beklenmez.
    pub fn sync(&mut self, roots: &[&Path], cur: Option<&Path>, kids: Option<&[Entry]>, side: usize, gen: u64, hidden: bool) -> bool {
        let moved = match (&self.cur, cur) {
            (Some(a), Some(b)) => !fsx::same(a, b),
            (a, b) => a.is_some() != b.is_some(),
        };
        let Some(d) = cur else {
            *self = Self::default();
            return false;
        };
        let shown = || self.rows.iter().map(|r| r.path.as_path()).chain(roots.iter().copied()).any(|p| fsx::same(p, d));
        if kids.is_none() && (!moved || shown()) {
            return false;
        }
        let key = (side, gen, kids.map_or(usize::MAX, <[Entry]>::len), hidden, roots.len());
        if !moved && key == self.key {
            return false;
        }
        self.key = key;
        self.cur = Some(d.to_path_buf());
        self.root = root_of(roots, d).map(Path::to_path_buf);
        self.rows = self.root.as_deref().map(|r| rows(r, d, kids.unwrap_or(&[]), hidden)).unwrap_or_default();
        moved
    }
}

/// `cur` klasörünü içeren en derin kök.
fn root_of<'a>(roots: &[&'a Path], cur: &Path) -> Option<&'a Path> {
    let mut best: Option<&Path> = None;
    for &r in roots {
        if fsx::inside(cur, r) && best.is_none_or(|b| fsx::inside(r, b) && !fsx::same(r, b)) {
            best = Some(r);
        }
    }
    best
}

fn rows(root: &Path, cur: &Path, kids: &[Entry], hidden: bool) -> Vec<Row> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut chain: Vec<&Path> = cur.ancestors().take_while(|a| !fsx::same(a, root)).collect();
    chain.reverse();
    let mut v: Vec<Row> = chain.iter().enumerate().map(|(i, p)| Row { name: name(p), path: p.to_path_buf(), depth: i + 1 }).collect();
    let mut sub: Vec<&Entry> = kids.iter().filter(|e| e.dir && (hidden || !e.hidden)).collect();
    sub.sort_by(|a, b| panel::natural(&a.name, &b.name));
    v.extend(sub.into_iter().map(|e| Row { name: e.name.clone(), path: e.path.clone(), depth: chain.len() + 1 }));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(p: &str, dir: bool, hidden: bool) -> Entry {
        let path = PathBuf::from(p);
        Entry { name: path.file_name().unwrap().to_string_lossy().into_owned(), path, dir, hidden, size: 0, mtime: 0, free: 0, drive: 0, inside: false, orig: None }
    }

    fn names(t: &Tree) -> Vec<(&str, usize)> {
        t.rows.iter().map(|r| (r.name.as_str(), r.depth)).collect()
    }

    #[test]
    fn deepest_root_wins() {
        let roots = [Path::new("C:\\"), Path::new("C:\\Users\\a"), Path::new("C:\\Users\\a\\Desktop")];
        assert_eq!(root_of(&roots, Path::new("c:\\users\\A\\desktop\\x")), Some(roots[2]));
        assert_eq!(root_of(&roots, Path::new("C:\\Users\\a\\Desktop2")), Some(roots[1]));
        assert_eq!(root_of(&roots, Path::new("C:\\Windows")), Some(roots[0]));
        assert_eq!(root_of(&roots, Path::new("\\\\server\\share\\x")), None);
    }

    #[test]
    fn chain_then_subfolders() {
        let roots = [Path::new("C:\\"), Path::new("C:\\a\\Desktop")];
        let d = Path::new("C:\\a\\Desktop\\projects");
        let kids = [dir("C:\\a\\Desktop\\projects\\k10", true, false), dir("C:\\a\\Desktop\\projects\\k2", true, false), dir("C:\\a\\Desktop\\projects\\.g", true, true), dir("C:\\a\\Desktop\\projects\\n.txt", false, false)];
        let mut t = Tree::default();
        assert!(t.sync(&roots, Some(d), Some(&kids), 0, 1, false));
        assert_eq!(t.root.as_deref(), Some(roots[1]));
        assert_eq!(names(&t), [("projects", 1), ("k2", 2), ("k10", 2)]);
        assert!(!t.sync(&roots, Some(d), Some(&kids), 0, 1, true));
        assert_eq!(t.rows.len(), 4);
        // Kökün kendisi açıksa yalnız alt klasörler.
        assert!(t.sync(&roots, Some(roots[0]), Some(&[dir("C:\\Windows", true, false)]), 0, 2, false));
        assert_eq!(names(&t), [("Windows", 1)]);
    }

    #[test]
    fn old_rows_stay_while_loading() {
        let roots = [Path::new("C:\\")];
        let mut t = Tree::default();
        t.sync(&roots, Some(roots[0]), Some(&[dir("C:\\a", true, false), dir("C:\\b", true, false)]), 0, 1, false);
        assert!(!t.sync(&roots, Some(Path::new("C:\\a")), None, 0, 2, false));
        assert_eq!(names(&t), [("a", 1), ("b", 1)]);
        assert!(t.sync(&roots, Some(Path::new("C:\\a")), Some(&[]), 0, 2, false));
        assert_eq!(names(&t), [("a", 1)]);
        // Ağaçta olmayan yer beklemeden gösterilir.
        assert!(t.sync(&roots, Some(Path::new("C:\\x\\y")), None, 0, 3, false));
        assert_eq!(names(&t), [("x", 1), ("y", 2)]);
        t.sync(&roots, None, None, 0, 4, false);
        assert!(t.rows.is_empty() && t.root.is_none());
    }
}
