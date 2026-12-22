//! Ad değiştirme / yeni klasör pencereleri, pano (kes, kopyala, yapıştır) ve arama.

use super::*;

impl Ui {
    pub(super) fn rename(&mut self) {
        let p = &self.panels[self.side];
        if p.read_only() && !matches!(p.loc, Loc::Search(..)) || matches!(p.loc, Loc::Zip(..)) {
            return;
        }
        let Some(e) = p.current().cloned() else { return };
        self.modal = Some(Modal { kind: ModalKind::Rename, side: self.side, field: Field::rename(&e.name, e.dir), old: Some(e.path), error: None });
        self.focus = Focus::Modal;
    }

    pub(super) fn new_dir(&mut self) {
        if self.panels[self.side].writable_dir().is_none() {
            return;
        }
        self.modal = Some(Modal { kind: ModalKind::NewDir, side: self.side, field: Field::default(), old: None, error: None });
        self.focus = Focus::Modal;
    }

    /// Klasörde boş bir belge oluşturur ve adını sorar (Gezgin'in "Yeni"
    /// menüsü gibi: vazgeçilirse dosya bu adla kalır).
    pub(super) fn new_file(&mut self, side: usize, name: &str, body: &[u8]) {
        use std::io::Write;
        let Some(d) = self.panels[side].writable_dir() else { return };
        let path = fsx::unique(&d.join(name));
        // `create_new`: araya giren aynı adlı dosyanın üstüne yazılmaz.
        let made = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).and_then(|mut f| f.write_all(body));
        if let Err(e) = made {
            return self.say(vec![t!("Dosya oluşturulamadı.", "The file could not be created.").to_string(), e.to_string()], true);
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for s in 0..2 {
            if self.panels[s].loc.dir() == path.parent() {
                self.panels[s].keep = vec![name.clone()];
                self.load(s);
            }
        }
        self.side = side;
        self.modal = Some(Modal { kind: ModalKind::Rename, side, field: Field::rename(&name, false), old: Some(path), error: None });
        self.focus = Focus::Modal;
    }

    pub(super) fn modal_ok(&mut self) {
        let Some(m) = self.modal.as_ref() else { return };
        let (kind, side, old) = (m.kind, m.side, m.old.clone());
        let mut name = m.field.text.trim().to_string();
        // Boş bırakılan yeni klasör: "Yeni klasör", varsa "Yeni klasör (2)".
        if kind == ModalKind::NewDir && name.is_empty() {
            if let Some(d) = self.panels[side].writable_dir() {
                name = fsx::unique(&d.join(t!("Yeni klasör", "New folder"))).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            }
        }
        let res = if fsx::bad_name(&name) || !arc::safe(&name) {
            Err(t!("Bu ad kullanılamaz.", "This name can't be used.").to_string())
        } else {
            match kind {
                ModalKind::Rename => match old.clone() {
                    None => return,
                    Some(old) => {
                        let new = old.with_file_name(&name);
                        if new == old {
                            Ok(old)
                        } else if new.exists() && !new.to_string_lossy().eq_ignore_ascii_case(&old.to_string_lossy()) {
                            Err(t!("Bu adda bir öğe zaten var.", "An item with this name already exists.").to_string())
                        } else {
                            std::fs::rename(&old, &new).map(|_| new).map_err(|e| e.to_string())
                        }
                    }
                },
                ModalKind::NewDir => {
                    let Some(d) = self.panels[side].writable_dir() else { return };
                    let new = d.join(&name);
                    if new.exists() {
                        Err(t!("Bu adda bir öğe zaten var.", "An item with this name already exists.").to_string())
                    } else {
                        std::fs::create_dir(&new).map(|_| new).map_err(|e| e.to_string())
                    }
                }
            }
        };
        match res {
            Ok(p) => {
                self.modal = None;
                self.focus = Focus::Panel;
                for s in 0..2 {
                    if self.panels[s].loc.dir() == p.parent() {
                        self.panels[s].keep = vec![name.clone()];
                        self.load(s);
                    }
                }
                // Arama sonucundaki öğe yerinde güncellenir.
                if let (Loc::Search(..), Some(old)) = (&self.panels[side].loc, old) {
                    let hidden = show_hidden();
                    let panel = &mut self.panels[side];
                    if let Some(e) = panel.all.iter_mut().find(|e| e.path == old) {
                        e.path = p;
                        e.name = name;
                    }
                    panel.refilter_keep(hidden);
                }
            }
            Err(e) => {
                if let Some(m) = self.modal.as_mut() {
                    m.error = Some(e);
                }
            }
        }
    }

    pub(super) fn refresh(&mut self, side: usize) {
        self.panels[side].zip = None;
        self.load(side);
    }

    pub(super) fn copy_clip(&mut self, cut: bool) {
        let p = &self.panels[self.side];
        let items = p.picked();
        if items.is_empty() || matches!(p.loc, Loc::Drives | Loc::Trash) {
            return;
        }
        let n = items.len();
        self.clip = Some(Clip { items, src: p.loc.clone(), ro: p.unpacked.is_some(), cut });
        self.say(vec![if cut { t!(format!("{n} öğe kesildi; yapıştırmak için Ctrl+V"), format!("{n} items cut; Ctrl+V to paste")) } else { t!(format!("{n} öğe kopyalandı; yapıştırmak için Ctrl+V"), format!("{n} items copied; Ctrl+V to paste")) }], false);
    }

    pub(super) fn paste(&mut self) {
        let Some(to) = self.target_of(self.side, None) else { return };
        let Some(c) = self.clip.take() else { return };
        let (items, src, ro, cut) = (c.items.clone(), c.src.clone(), c.ro, c.cut);
        if !cut {
            self.clip = Some(c);
        }
        self.later(Op::Transfer { items, src, ro, to, mv: cut });
    }

    pub(super) fn run_search(&mut self) {
        let q = self.search.text.trim().to_string();
        if q.is_empty() {
            return;
        }
        // Yol yazıldıysa oraya git.
        let as_path = PathBuf::from(q.trim_matches('"'));
        if as_path.is_absolute() && as_path.exists() {
            let loc = if as_path.is_dir() { Loc::Dir(as_path) } else { Loc::Dir(as_path.parent().map(Path::to_path_buf).unwrap_or(as_path)) };
            self.navigate(self.side, loc);
            self.search.text.clear();
            self.focus = Focus::Panel;
            return;
        }
        let side = self.side;
        let here = self.panels[side].loc.dir().map(Path::to_path_buf).filter(|_| self.panels[side].unpacked.is_none());
        let (roots, place) = match (self.scope, here) {
            (0, Some(d)) => {
                let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.display().to_string());
                (vec![d], name)
            }
            _ => (search::everywhere(), t!("her yerde", "everywhere").to_string()),
        };
        self.roots[side] = roots;
        self.navigate(side, Loc::Search(q, place));
        self.focus = Focus::Panel;
    }
}
