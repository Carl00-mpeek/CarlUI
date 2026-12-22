//! Panelde gezinme: klasör yükleme, ileri/geri/yukarı ve arka plandan gelen
//! sonuçların panele işlenmesi.

use super::*;

impl Ui {
    pub(super) fn load(&mut self, side: usize) {
        let mail = self.mail.clone();
        let p = &mut self.panels[side];
        p.gen += 1;
        let gen = p.gen;
        p.loading = true;
        p.error = None;
        match p.loc.clone() {
            Loc::Drives => work(&mail, move |m| m.send(Msg::Listed { side, gen, res: Ok(fsx::drives()), zip: None, stamp: 0, note: None })),
            Loc::Trash => work(&mail, move |m| m.send(Msg::Listed { side, gen, res: crate::trash::list(), zip: None, stamp: 0, note: None })),
            Loc::Dir(d) => work(&mail, move |m| {
                let stamp = dir_stamp(&d);
                m.send(Msg::Listed { side, gen, res: fsx::list_dir(&d), zip: None, stamp, note: None })
            }),
            Loc::Zip(f, inner) => {
                let stamp = dir_stamp(&f);
                if let Some(items) = p.zip.clone().filter(|_| p.stamp == stamp) {
                    p.set(arc::children(&items, &inner));
                    return;
                }
                work(&mail, move |m| {
                    let (res, zip, note) = match arc::zip_scan(&f) {
                        Ok(l) => {
                            let note = (!l.rejected.is_empty()).then(|| t!(format!("Güvenlik: {} güvensiz öğe gizlendi (yol kaçışı, aygıt adı ya da bağlantı)", l.rejected.len()), format!("Security: {} unsafe entries hidden (path escape, device name or link)", l.rejected.len())));
                            let items = Arc::new(l.items);
                            (Ok(arc::children(&items, &inner)), Some(items), note)
                        }
                        Err(e) => (Err(e), None, None),
                    };
                    m.send(Msg::Listed { side, gen, res, zip, stamp, note })
                });
            }
            Loc::Search(q, _) => {
                self.stops[side].store(true, Ordering::Relaxed);
                let stop = Arc::new(AtomicBool::new(false));
                self.stops[side] = stop.clone();
                let roots = self.roots[side].clone();
                let p = &mut self.panels[side];
                p.all.clear();
                p.view.clear();
                p.sel.clear();
                p.search_done = false;
                work(&mail, move |m| {
                    let query = search::Query::new(&q);
                    let mut sent = false;
                    search::run(roots, &query, 1, stop, |items, done| {
                        sent |= done;
                        m.send(Msg::Found { side, gen, items, done })
                    });
                    if !sent {
                        m.send(Msg::Found { side, gen, items: Vec::new(), done: true });
                    }
                });
            }
        }
    }

    pub fn navigate(&mut self, side: usize, loc: Loc) {
        if !matches!(loc, Loc::Search(..)) {
            self.stops[side].store(true, Ordering::Relaxed);
        }
        let p = &mut self.panels[side];
        p.go(loc);
        self.attach_unpacked(side);
        self.load(side);
    }

    /// Geçici çıkarma klasörüne (geri ile) dönüldüyse salt okunur kalsın.
    pub(super) fn attach_unpacked(&mut self, side: usize) {
        let p = &mut self.panels[side];
        if p.unpacked.is_none() {
            if let Some(d) = p.loc.dir() {
                p.unpacked = self.known.iter().find(|u| fsx::inside(d, &u.root)).cloned();
            }
        }
    }

    pub(super) fn back(&mut self, side: usize) {
        let p = &mut self.panels[side];
        let Some(l) = p.back.pop() else { return };
        let keep = p.loc.clone();
        let mut fwd = std::mem::take(&mut p.fwd);
        p.go(l);
        p.back.pop();
        fwd.push(keep.clone());
        p.fwd = fwd;
        // Geri dönülen yerde az önce çıkılan klasör seçili olsun.
        if let (Loc::Dir(d), Loc::Dir(old)) = (&p.loc, &keep) {
            if let Ok(rel) = old.strip_prefix(d) {
                if let Some(first) = rel.components().next() {
                    p.keep = vec![first.as_os_str().to_string_lossy().into_owned()];
                }
            }
        }
        self.attach_unpacked(side);
        self.load(side);
    }

    pub(super) fn forward(&mut self, side: usize) {
        let p = &mut self.panels[side];
        let Some(l) = p.fwd.pop() else { return };
        let fwd = std::mem::take(&mut p.fwd);
        p.go(l);
        p.fwd = fwd;
        self.attach_unpacked(side);
        self.load(side);
    }

    pub(super) fn up(&mut self, side: usize) {
        if let Some((loc, name)) = self.panels[side].parent() {
            self.navigate(side, loc);
            self.panels[side].keep = vec![name];
        } else if matches!(self.panels[side].loc, Loc::Search(..)) {
            self.back(side);
        }
    }

    pub(super) fn receive(&mut self, m: Msg) {
        match m {
            Msg::Listed { side, gen, res, zip, stamp, note } => {
                let p = &mut self.panels[side];
                if gen != p.gen {
                    return;
                }
                p.stamp = stamp;
                if zip.is_some() {
                    p.zip = zip;
                }
                match res {
                    Ok(v) => p.set(v),
                    Err(e) => {
                        p.loading = false;
                        p.set(Vec::new());
                        p.error = Some(e);
                    }
                }
                if let Some(n) = note {
                    self.say(vec![n], true);
                }
            }
            Msg::Found { side, gen, items, done } => {
                let p = &mut self.panels[side];
                if gen != p.gen {
                    return;
                }
                p.loading = false;
                p.all.extend(items);
                p.search_done = done;
                p.refilter_keep(show_hidden());
            }
            Msg::Done(rep, after) => self.finished(rep, after),
            Msg::Drives(d) => self.drives = d,
            Msg::Pins(p) => self.pins = p,
        }
    }

    pub(super) fn finished(&mut self, mut rep: Report, after: After) {
        let title = self.job.take().map(|j| j.title).unwrap_or_default();
        match after {
            After::Enter { side, archive, root } => {
                self.known.retain(|u| u.archive != archive);
                let u = Unpacked { archive, root: root.clone() };
                self.known.push(u.clone());
                self.panels[side].go(Loc::Dir(root));
                self.panels[side].unpacked = Some(u);
                self.load(side);
            }
            After::Launch { zip, inner, temp, notepad } => {
                if !rep.failed.is_empty() {
                    self.report(&title, &rep);
                } else {
                    self.launch_copy(zip, inner, temp, notepad);
                }
                return;
            }
            After::Staged(st) => {
                let to_desktop = std::mem::take(&mut self.drop_desktop);
                let held = self.drag.as_ref().is_some_and(|d| d.moved);
                if rep.cancelled || st.made.is_empty() {
                    self.drag = None;
                    self.report(&title, &rep);
                    return;
                }
                let made = st.made.clone();
                self.staged = Some(st);
                if !rep.failed.is_empty() {
                    self.report(&title, &rep);
                }
                if held {
                    // Fare pencereye geri döndüyse yeniden çıkınca devredilir.
                    if self.outside(self.drag_at) {
                        self.later(Op::DragOut);
                    }
                } else if let (true, Some(to)) = (to_desktop, desktop()) {
                    self.staged = None;
                    let src = made[0].parent().map(Path::to_path_buf).unwrap_or_default();
                    let items = made.into_iter().map(|p| Entry { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), dir: p.is_dir(), path: p, ..Default::default() }).collect();
                    self.later(Op::Transfer { items, src: Loc::Dir(src), ro: false, to: Target::Dir(to), mv: true });
                } else if rep.failed.is_empty() {
                    self.say(vec![t!("Dosyalar hazır; şimdi yeniden sürükleyip bırakın.", "Files are ready; drag them out again.").into()], false);
                }
                return;
            }
            After::Saved { temp, stamp } => {
                if !self.edit_saved(&temp, stamp, &mut rep) {
                    return;
                }
                // Arşivi gösteren paneller yeni boyutu ve tarihi alsın.
                for side in 0..2 {
                    if matches!(self.panels[side].loc, Loc::Zip(..)) {
                        self.panels[side].zip = None;
                        self.load(side);
                    }
                }
            }
            After::Refresh => {
                // Yeni öğeler bulundukları panelde seçili gelsin.
                for side in 0..2 {
                    if let Some(d) = self.panels[side].loc.dir().map(Path::to_path_buf) {
                        let names: Vec<String> = rep.made.iter().filter(|m| m.parent() == Some(d.as_path())).filter_map(|m| m.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
                        if !names.is_empty() {
                            self.panels[side].keep = names;
                        }
                    }
                    self.panels[side].zip = None;
                    if !matches!(self.panels[side].loc, Loc::Search(..)) {
                        self.load(side);
                    }
                }
            }
        }
        self.report(&title, &rep);
    }

    pub(super) fn report(&mut self, title: &str, rep: &Report) {
        if rep.cancelled {
            self.say(vec![t!(format!("{title}: iptal edildi"), format!("{title}: cancelled"))], true);
        } else if !rep.failed.is_empty() {
            let mut lines = vec![t!(format!("{title}: {} tamam, {} sorun", rep.ok, rep.failed.len()), format!("{title}: {} done, {} problems", rep.ok, rep.failed.len()))];
            lines.extend(rep.failed.iter().take(4).cloned());
            if rep.failed.len() > 4 {
                lines.push(t!(format!("… ve {} tane daha", rep.failed.len() - 4), format!("… and {} more", rep.failed.len() - 4)));
            }
            self.say(lines, true);
        } else if rep.ok > 0 && !title.is_empty() {
            self.say(vec![t!(format!("{title}: tamamlandı ({} öğe)", rep.ok), format!("{title}: finished ({} items)", rep.ok))], false);
        }
    }
}
