//! Sürükle-bırak: imlecin altındaki hedef, dışarı sürükleme ve yan panelde açma.

use super::*;

impl Ui {
    pub(super) fn panel_at(&self, at: (f32, f32)) -> Option<usize> {
        (0..1 + self.split as usize).find(|&s| self.geo[s].card.contains(at))
    }

    pub(super) fn row_at(&self, side: usize, at: (f32, f32)) -> Option<usize> {
        let g = self.geo[side];
        if !g.list.contains(at) || g.row_h <= 0.0 {
            return None;
        }
        let pos = self.panels[side].scroll + ((at.1 - g.list.y) / g.row_h) as usize;
        (pos < self.panels[side].view.len()).then_some(pos)
    }

    /// Sürükleme şu an bırakılsa nereye gider (çizim de kullanır).
    pub fn drop_target(&self) -> Option<(usize, Option<usize>)> {
        if let Some(h) = &self.ext_hl {
            return match h {
                Hl::Panel(s, r) => Some((*s, *r)),
                Hl::Side(_) => None,
            };
        }
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        let side = self.panel_at(self.drag_at)?;
        let row = self.row_at(side, self.drag_at).filter(|&r| {
            let p = &self.panels[side];
            let i = p.view[r];
            p.all[i].dir && !(side == d.side && p.is_selected(i))
        });
        if side == d.side && row.is_none() {
            return None;
        }
        self.target_of(side, row).map(|_| (side, row))
    }

    /// Dışarıdan sürüklenenler `at`'ta bırakılsa: vurgulanacak yer ve hedef.
    /// Sol menüde klasör; panelde imlecin altındaki klasör satırı, yoksa
    /// panelin kendisi. Zaten orada duranlar ya da klasörü kendi içine
    /// bırakmak hedef sayılmaz.
    pub(super) fn ext_pick(&self, paths: &[PathBuf], at: (f32, f32)) -> Option<(Hl, Target)> {
        let here = |d: &Path| paths.iter().all(|p| p.parent().is_some_and(|q| fsx::same(q, d)));
        let inside = |d: &Path| paths.iter().any(|p| fsx::same(p, d) || fsx::inside(d, p));
        if self.side_rect.contains(at) {
            let (_, dir) = self.side_hits.iter().find(|(r, _)| r.contains(at))?;
            return (!here(dir) && !inside(dir)).then(|| (Hl::Side(dir.clone()), Target::Dir(dir.clone())));
        }
        let side = self.panel_at(at)?;
        let p = &self.panels[side];
        let row = self.row_at(side, at).filter(|&r| {
            let e = &p.all[p.view[r]];
            e.dir && !inside(&e.path)
        });
        let to = self.target_of(side, row)?;
        if let Target::Dir(d) = &to {
            if here(d) || inside(d) {
                return None;
            }
        }
        Some((Hl::Panel(side, row), to))
    }

    pub fn dragging(&self) -> Option<usize> {
        self.drag.as_ref().filter(|d| d.moved).map(|_| self.panels[self.drag.as_ref().unwrap().side].picked().len())
    }

    /// Sürükleme şu an sol menüdeki bir klasörün (Masaüstü, İndirilenler,
    /// sabitlenen, sürücü) üstünde bırakılsa gideceği yer.
    pub fn side_target(&self) -> Option<PathBuf> {
        if let Some(h) = &self.ext_hl {
            return match h {
                Hl::Side(d) => Some(d.clone()),
                Hl::Panel(..) => None,
            };
        }
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        if !self.side_rect.contains(self.drag_at) {
            return None;
        }
        let (_, dir) = self.side_hits.iter().find(|(r, _)| r.contains(self.drag_at))?;
        let src = &self.panels[d.side];
        // Zaten orada duranlar ya da klasörü kendi içine bırakmak: yok sayılır.
        if src.unpacked.is_none() && src.loc.dir().is_some_and(|s| fsx::same(s, dir)) {
            return None;
        }
        if !matches!(src.loc, Loc::Zip(..)) && src.selected().any(|e| fsx::same(&e.path, dir) || (e.dir && dir.starts_with(&e.path))) {
            return None;
        }
        Some(dir.clone())
    }

    /// Seçilenleri pencerenin dışına (masaüstü, Gezgin, başka uygulama)
    /// Windows'un kendi sürükle-bırakıyla taşır. Gezgin gibi: aynı sürücüde
    /// taşır, başka sürücüye kopyalar; Ctrl kopyalar, Shift taşır.
    pub(super) fn drag_out(&mut self, hwnd: HWND) {
        let Some(d) = self.drag.as_ref() else { return };
        let src = &self.panels[d.side];
        if matches!(src.loc, Loc::Drives | Loc::Trash) {
            return;
        }
        let mut ro = src.read_only() && !matches!(src.loc, Loc::Search(..));
        let mut paths: Vec<PathBuf> = src.selected().map(|e| e.path.clone()).collect();
        // Zip içindekiler diskte yok: önce arka planda geçici klasöre çıkarılır,
        // bitince (`After::Staged`) sürükleme buradan sürer.
        if let Loc::Zip(f, base) = &src.loc {
            let picks: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let stamp = dir_stamp(f);
            match self.staged.as_ref().filter(|s| s.zip == *f && s.stamp == stamp && s.picks == picks && s.made.iter().all(|m| m.exists())) {
                Some(s) => paths = s.made.clone(),
                None => {
                    // Fare her kıpırdadığında buraya gelinir; iş bir kez başlar.
                    if self.job.is_none() && !picks.is_empty() {
                        let (zip, base) = (f.clone(), base.clone());
                        self.drop_desktop = false;
                        self.start(t!("Çıkarılıyor", "Extracting").into(), move |prog| {
                            let rep = arc::zip_extract(&zip, &picks, &base, &arc::drag_stage(), Clash::Overwrite, prog);
                            let made = rep.made.clone();
                            (rep, After::Staged(Staged { zip, stamp, picks, made }))
                        });
                    }
                    return;
                }
            }
            ro = true;
        }
        self.drag = None;
        if paths.is_empty() {
            return;
        }
        unsafe {
            let _ = ReleaseCapture();
            let pidls: Vec<*mut ITEMIDLIST> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str()))).filter(|p| !p.is_null()).collect();
            let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p as *const _).collect();
            let res = SHCreateShellItemArrayFromIDLists(&list).and_then(|arr| arr.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)).and_then(|data| {
                let allow = if ro { DROPEFFECT_COPY } else { DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK };
                SHDoDragDrop(hwnd, &data, None::<&IDropSource>, allow)
            });
            for p in pidls {
                ILFree(Some(p));
            }
            if let Err(e) = res {
                warn!("files: dışarı sürükleme: {e}");
            }
        }
        // Taşındıysa kaynakta artık yok; panelleri tazele.
        for side in 0..1 + self.split as usize {
            if matches!(self.panels[side].loc, Loc::Dir(_) | Loc::Search(..)) {
                self.refresh(side);
            }
        }
    }

    pub(super) fn outside(&self, at: (f32, f32)) -> bool {
        at.0 < 0.0 || at.1 < 0.0 || at.0 >= self.win_w || at.1 >= self.win_h
    }

    /// Alt ile sürüklenen klasör: yan panelde açılacak yer.
    pub fn drag_folder(&self) -> Option<Loc> {
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        let p = &self.panels[d.side];
        let under = p.view.get(d.pos).map(|&i| &p.all[i]).filter(|e| e.dir);
        let e = under.cloned().or_else(|| p.picked().into_iter().find(|e| e.dir))?;
        Some(match &p.loc {
            Loc::Zip(f, _) => Loc::Zip(f.clone(), e.path.to_string_lossy().into_owned()),
            _ => Loc::Dir(e.path),
        })
    }

    pub(super) fn set_split(&mut self, on: bool) {
        if on == self.split {
            return;
        }
        if !on && self.side == 1 {
            // Kapanırken etkin panel tek panel olarak kalsın.
            self.swap();
        }
        self.split = on;
        if !on {
            self.side = 0;
            self.geo[1] = Geo::default();
        }
        self.save();
    }

    /// Klasörü karşı panelde açar (gerekirse bölerek).
    pub(super) fn open_beside(&mut self, side: usize, loc: Loc) {
        self.set_split(true);
        let other = 1 - side;
        self.navigate(other, loc);
        self.side = other;
        self.focus = Focus::Panel;
    }

    /// Alt ile dışarıdan bırakılanlar yan yana açılır: klasör içine girilir,
    /// arşiv (zip, rar, 7z…) açılır, dosyanın klasörü açılır. İki öğe
    /// bırakılırsa biri sola, biri sağa; tek öğe imlecin altındaki panele
    /// (tek paneldeyken yeni açılan sağ panele).
    pub(super) fn open_dropped_beside(&mut self, paths: Vec<PathBuf>, at: (f32, f32)) {
        let was_split = self.split;
        self.set_split(true);
        let sides: Vec<usize> = if paths.len() >= 2 {
            vec![0, 1]
        } else if !was_split {
            vec![1]
        } else {
            vec![match self.ext_pick(&paths, at) {
                Some((Hl::Panel(s, _), _)) => s,
                _ => self.side,
            }]
        };
        for (&side, p) in sides.iter().zip(paths) {
            if p.is_dir() {
                self.navigate(side, Loc::Dir(p));
            } else {
                match arc::kind(&p) {
                    Some(arc::Kind::Zip) => self.navigate(side, Loc::Zip(p, String::new())),
                    Some(arc::Kind::Other) => self.unpack(side, p),
                    None => match p.parent() {
                        Some(d) => self.navigate(side, Loc::Dir(d.to_path_buf())),
                        None => continue,
                    },
                }
            }
            self.side = side;
        }
        self.focus = Focus::Panel;
    }
}
