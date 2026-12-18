//! Arka plan dosya işleri: kopyalama, taşıma, silme ve çöp kutusu.

use super::*;

impl Ui {
    pub(super) fn start(&mut self, title: String, f: impl FnOnce(&Progress) -> (Report, After) + Send + 'static) {
        if self.job.is_some() {
            self.say(vec![t!("Önce süren işin bitmesini bekleyin.", "Wait for the running job to finish first.").into()], true);
            return;
        }
        let prog = Arc::new(Progress::default());
        self.job = Some(Job { title, prog: prog.clone(), started: Instant::now() });
        work(&self.mail, move |m| {
            let (rep, after) = f(&prog);
            m.send(Msg::Done(rep, after));
        });
    }

    pub(super) fn later(&mut self, op: Op) {
        self.pending = Some(op);
        self.mail.poke();
    }

    /// Paneldeki yerin aktarım hedefi olarak karşılığı.
    pub(super) fn target_of(&self, side: usize, row: Option<usize>) -> Option<Target> {
        let p = &self.panels[side];
        if let Some(e) = row.and_then(|r| p.view.get(r)).map(|&i| &p.all[i]).filter(|e| e.dir) {
            return match &p.loc {
                Loc::Zip(f, _) => Some(Target::Zip(f.clone(), e.path.to_string_lossy().into_owned())),
                Loc::Drives => Some(Target::Dir(e.path.clone())),
                Loc::Trash => None,
                _ if p.unpacked.is_some() => None,
                _ => Some(Target::Dir(e.path.clone())),
            };
        }
        match &p.loc {
            Loc::Zip(f, inner) => Some(Target::Zip(f.clone(), inner.clone())),
            _ => p.writable_dir().map(|d| Target::Dir(d.to_path_buf())),
        }
    }

    pub(super) fn transfer_to_other(&mut self, mv: bool) {
        let other = 1 - self.side;
        let Some(to) = self.target_of(other, None) else {
            self.say(vec![t!("Karşı panele yazılamaz (salt okunur ya da arama sonucu).", "Can't write to the other panel (read-only or search results).").into()], true);
            return;
        };
        let p = &self.panels[self.side];
        let items = p.picked();
        if items.is_empty() || matches!(p.loc, Loc::Drives | Loc::Trash) {
            return;
        }
        self.later(Op::Transfer { items, src: p.loc.clone(), ro: p.unpacked.is_some(), to, mv });
    }

    pub(super) fn run_transfer(&mut self, items: Vec<Entry>, src: Loc, ro: bool, to: Target, mv: bool) {
        // Salt okunur kaynaktan (açılmış arşiv, zip) taşınamaz: kopyalanır.
        let mv = mv && !ro && !matches!(src, Loc::Zip(..));
        let n = items.len();
        match (&src, to) {
            (Loc::Zip(..), Target::Zip(..)) => {
                self.say(vec![t!("Arşivden arşive doğrudan aktarılamaz; önce bir klasöre çıkarın.", "Can't move between archives directly; extract to a folder first.").into()], true);
            }
            (Loc::Zip(f, base), Target::Dir(dest)) => {
                let clash = match self.ask_clash(&dest, items.iter().map(|e| e.name.clone())) {
                    Some(c) => c,
                    None => return,
                };
                let (f, base) = (f.clone(), base.clone());
                let picks: Vec<String> = items.iter().map(|e| e.path.to_string_lossy().into_owned()).collect();
                self.start(t!("Çıkarılıyor", "Extracting").into(), move |prog| (arc::zip_extract(&f, &picks, &base, &dest, clash, prog), After::Refresh));
            }
            (_, Target::Zip(f, inner)) => {
                if mv {
                    self.say(vec![t!("Arşive yalnızca kopyalanır; kaynak dosyalar yerinde kaldı.", "Archives only take copies; the source files stay put.").into()], false);
                }
                let paths: Vec<PathBuf> = items.iter().map(|e| e.path.clone()).collect();
                self.start(t!("Arşive ekleniyor", "Adding to archive").into(), move |prog| (arc::zip_add(&f, &paths, &inner, prog), After::Refresh));
            }
            (_, Target::Dir(dest)) => {
                let paths: Vec<PathBuf> = items.iter().map(|e| e.path.clone()).collect();
                if paths.iter().all(|p| p.parent() == Some(dest.as_path())) {
                    return;
                }
                if let Some(p) = paths.iter().find(|p| p.is_dir() && fsx::inside(&dest, p)) {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.say(vec![t!(format!("“{name}” kendi içine aktarılamaz."), format!("“{name}” can't go inside itself."))], true);
                    return;
                }
                let clash = match self.ask_clash(&dest, paths.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned())) {
                    Some(c) => c,
                    None => return,
                };
                let title = if mv { t!(format!("{n} öğe taşınıyor"), format!("Moving {n} items")) } else { t!(format!("{n} öğe kopyalanıyor"), format!("Copying {n} items")) };
                self.start(title, move |prog| (fsx::transfer(&paths, &dest, mv, clash, prog), After::Refresh));
            }
        }
    }

    /// Hedefte aynı adlı öğe varsa ne yapılacağını sorar; None = vazgeç.
    pub(super) fn ask_clash(&self, dest: &Path, names: impl Iterator<Item = String>) -> Option<Clash> {
        let same: Vec<String> = names.filter(|n| dest.join(n).exists()).collect();
        if same.is_empty() {
            return Some(Clash::KeepBoth);
        }
        let head = if same.len() == 1 { t!(format!("“{}” hedefte zaten var", same[0]), format!("“{}” already exists there", same[0])) } else { t!(format!("{} öğe hedefte zaten var", same.len()), format!("{} items already exist there", same.len())) };
        let rows = vec![
            Row::Header(head),
            item(1, t!("Üzerine yaz", "Replace"), '\u{E7A7}'),
            item(2, t!("Atla", "Skip"), '\u{E893}'),
            item(3, t!("İkisini de tut", "Keep both"), '\u{E8C8}'),
            Row::Sep,
            item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
        ];
        match glassmenu::run_popup(self.hwnd, rows, None, cursor()) {
            Some(1) => Some(Clash::Overwrite),
            Some(2) => Some(Clash::Skip),
            Some(3) => Some(Clash::KeepBoth),
            _ => None,
        }
    }

    pub(super) fn delete(&mut self, permanent: bool) {
        let p = &self.panels[self.side];
        if matches!(p.loc, Loc::Trash) {
            let items = p.picked();
            if !items.is_empty() {
                self.later(Op::Purge(items));
            }
            return;
        }
        if p.unpacked.is_some() || matches!(p.loc, Loc::Zip(..) | Loc::Drives) {
            self.say(vec![t!("Burada silinemez (salt okunur).", "Can't delete here (read-only).").into()], true);
            return;
        }
        let paths: Vec<PathBuf> = p.picked().into_iter().map(|e| e.path).collect();
        if !paths.is_empty() {
            self.later(Op::Delete { paths, permanent });
        }
    }

    pub(super) fn run_delete(&mut self, paths: Vec<PathBuf>, permanent: bool) {
        if permanent {
            let n = paths.len();
            let rows = vec![
                Row::Header(t!(format!("{n} öğe kalıcı olarak silinsin mi? Geri alınamaz."), format!("Permanently delete {n} items? This can't be undone."))),
                item(1, t!("Kalıcı olarak sil", "Delete permanently"), '\u{E74D}'),
                item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
            ];
            // Enter onaylar (Shift+Delete → Enter), Esc vazgeçer.
            if glassmenu::run_popup_default(self.hwnd, rows, None, cursor(), 1) != Some(1) {
                return;
            }
        }
        let title = if permanent { t!("Siliniyor", "Deleting") } else { t!("Geri dönüşüm kutusuna", "To Recycle Bin") };
        self.start(title.into(), move |_| (fsx::delete(&paths, permanent), After::Refresh));
    }

    /// Kutudaki öğeleri geri yükler ya da (onayla) kalıcı siler.
    pub(super) fn run_trash(&mut self, items: Vec<Entry>, purge: bool) {
        if purge {
            let n = items.len();
            let rows = vec![
                Row::Header(t!(format!("{n} öğe kalıcı olarak silinsin mi? Geri alınamaz."), format!("Permanently delete {n} items? This can't be undone."))),
                item(1, t!("Kalıcı olarak sil", "Delete permanently"), '\u{E74D}'),
                item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
            ];
            if glassmenu::run_popup_default(self.hwnd, rows, None, cursor(), 1) != Some(1) {
                return;
            }
            self.start(t!("Siliniyor", "Deleting").into(), move |_| (crate::trash::purge(&items), After::Refresh));
        } else {
            self.start(t!("Geri yükleniyor", "Restoring").into(), move |_| (crate::trash::restore(&items), After::Refresh));
        }
    }

    pub(super) fn run_empty(&mut self) {
        let rows = vec![
            Row::Header(t!("Geri Dönüşüm Kutusu boşaltılsın mı? İçindekiler kalıcı olarak silinir.", "Empty the Recycle Bin? Everything in it is deleted permanently.").into()),
            item(1, t!("Kutuyu boşalt", "Empty Recycle Bin"), '\u{E74D}'),
            item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
        ];
        if glassmenu::run_popup_default(self.hwnd, rows, None, cursor(), 1) != Some(1) {
            return;
        }
        self.start(t!("Kutu boşaltılıyor", "Emptying Recycle Bin").into(), move |_| (crate::trash::empty(), After::Refresh));
    }

    /// Kutudaki öğenin sağ tık menüsü.
    pub(super) fn trash_menu(&mut self, side: usize, row: Option<usize>) {
        let p = &self.panels[side];
        let picked = p.picked();
        let mut rows = Vec::new();
        let one = picked.first().filter(|_| row.is_some()).cloned();
        if let Some(e) = &one {
            if !e.dir {
                rows.push(item(1, t!("Aç", "Open"), '\u{E8E5}'));
            }
            rows.push(item(2, t!("Geri yükle", "Restore"), '\u{E7A7}'));
            rows.push(Row::Sep);
            rows.push(item(3, t!("Kalıcı olarak sil   Del", "Delete permanently   Del"), '\u{E74D}'));
        } else {
            rows.push(item(4, t!("Yenile   Ctrl+R", "Refresh   Ctrl+R"), '\u{E72C}'));
            if !p.all.is_empty() {
                rows.push(item(5, t!("Tümünü geri yükle", "Restore all items"), '\u{E7A7}'));
                rows.push(Row::Sep);
                rows.push(item(6, t!("Kutuyu boşalt", "Empty Recycle Bin"), '\u{E74D}'));
            }
        }
        let Some(id) = glassmenu::run_popup(self.hwnd, rows, None, cursor()) else { return };
        match id {
            1 => {
                if let Some(e) = one {
                    self.open_entry(side, e);
                }
            }
            2 => self.run_trash(picked, false),
            3 => self.run_trash(picked, true),
            4 => self.refresh(side),
            5 => {
                let all = self.panels[side].all.clone();
                self.run_trash(all, false);
            }
            6 => self.run_empty(),
            _ => {}
        }
    }
}
