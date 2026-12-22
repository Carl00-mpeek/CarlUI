//! Öğe açma, dosya seçici kipi ve arşiv çıkarma / oluşturma.

use super::*;

impl Ui {
    pub(super) fn open_current(&mut self, side: usize) {
        let Some(e) = self.panels[side].current().cloned() else { return };
        self.open_entry(side, e);
    }

    pub(super) fn open_entry(&mut self, side: usize, e: Entry) {
        let p = &self.panels[side];
        match p.loc.clone() {
            Loc::Zip(f, _) => {
                if e.dir {
                    self.navigate(side, Loc::Zip(f, e.path.to_string_lossy().into_owned()));
                } else {
                    self.later(Op::Open { side, entry: e });
                }
            }
            // Kutudaki klasörün içi gezilmez (içinde değişiklik yapılabilirdi).
            Loc::Trash if e.dir => self.say(vec![t!("Klasörü açmak için önce geri yükleyin.", "Restore the folder first to open it.").into()], false),
            // Seçici kip: dosya (arşiv de) kutuya verilir.
            Loc::Dir(_) | Loc::Search(..) if !e.dir && self.pick.is_some() => self.pick_paths(vec![e.path]),
            _ => {
                if e.dir {
                    self.navigate(side, Loc::Dir(e.path));
                } else {
                    match arc::kind(&e.path) {
                        Some(arc::Kind::Zip) => self.navigate(side, Loc::Zip(e.path, String::new())),
                        Some(arc::Kind::Other) => self.unpack(side, e.path),
                        None => self.later(Op::Open { side, entry: e }),
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------- seçici kip

    /// Yolları Aç/Kaydet kutusuna yazar ve onaylar; başarılıysa pencere kapanır.
    pub(super) fn pick_paths(&mut self, paths: Vec<PathBuf>) {
        let Some(dlg) = self.pick else { return };
        let list: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        if carlui_core::filedlg::deliver(HWND(dlg as _), &list) {
            info!("seçici: {} öğe kutuya verildi", list.len());
            self.pick = None;
            // Kutu kapanmazsa onu pencere hâlâ öndeyken geri göster (sonra öne getirme izni kalmaz).
            carlui_core::filedlg::finish(HWND(dlg as _), true);
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        } else {
            self.say(vec![t!("Seçim kutuya yazılamadı; kutu kapanmış ya da yanıt vermiyor olabilir.", "Couldn't fill the dialog; it may be closed or not responding.").into()], true);
        }
    }

    /// Bulunulan klasörü kutuya verir. Klasör seçicide o klasör seçilir;
    /// Kaydet'te uygulamanın önerdiği adla oraya kaydedilir; Aç'ta kutu
    /// o klasöre gider.
    pub(super) fn pick_dir(&mut self) {
        let p = &self.panels[self.side];
        let Some(d) = p.loc.dir().filter(|_| p.unpacked.is_none()).map(Path::to_path_buf) else {
            return self.say(vec![t!("Burası bir klasör değil.", "This isn't a folder.").into()], false);
        };
        if self.pick_info.kind == PickKind::Save {
            let name = self.pick.map(|h| carlui_core::filedlg::name_text(HWND(h as _))).unwrap_or_default();
            let name = Path::new(name.trim().trim_matches('"')).file_name().map(|n| n.to_owned());
            if let Some(n) = name {
                return self.pick_paths(vec![d.join(n)]);
            }
        }
        self.pick_paths(vec![d]);
    }

    /// Seç: kutunun türüne göre seçili öğeleri verir; uygun seçim yoksa
    /// imleçteki öğeyi açar (klasörse içine girer).
    pub(super) fn pick_selected(&mut self) {
        let p = &self.panels[self.side];
        if matches!(p.loc, Loc::Dir(_) | Loc::Search(..)) && p.unpacked.is_none() {
            let kind = self.pick_info.kind;
            let want_dir = kind == PickKind::Folder;
            let mut v: Vec<PathBuf> = p.selected().filter(|e| e.dir == want_dir).map(|e| e.path.clone()).collect();
            // Klasör ve kayıt yeri tektir; dosya açmada çoklu seçim olabilir.
            if kind != PickKind::Open {
                v.truncate(1);
            }
            if !v.is_empty() {
                return self.pick_paths(v);
            }
            if want_dir {
                return self.pick_dir();
            }
        }
        self.open_current(self.side);
    }

    /// Seçici kipin süzgecini listelere uygular.
    pub(super) fn apply_pick_rule(&mut self) {
        let rule = self.pick.map(|_| (self.pick_info.kind, self.pick_info.exts.clone(), self.pick_all));
        *PICK_RULE.lock().unwrap_or_else(|e| e.into_inner()) = rule;
        for p in &mut self.panels {
            p.refilter_keep(show_hidden());
        }
    }

    pub(super) fn unpack(&mut self, side: usize, file: PathBuf) {
        if let Some(root) = arc::unpacked(&file) {
            return self.finished(Report::default(), After::Enter { side, archive: file, root });
        }
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.start(t!(format!("“{name}” açılıyor"), format!("Opening “{name}”")), move |prog| match arc::unpack(&file, prog) {
            Ok((root, rep)) => (rep, After::Enter { side, archive: file, root }),
            Err(rep) => (rep, After::Refresh),
        });
    }

    /// Dosyayı açar; arşivden gelen çalıştırılabilir dosyada önce sorar.
    pub(super) fn run_open(&mut self, side: usize, e: Entry) {
        let p = &self.panels[side];
        // Komut satırından verilen arşiv: içine girilir.
        if !matches!(p.loc, Loc::Zip(..)) && arc::kind(&e.path).is_some() {
            return self.open_entry(side, e);
        }
        let from_archive = p.unpacked.is_some() || matches!(p.loc, Loc::Zip(..));
        if from_archive && arc::risky(&e.name) {
            let head = if arc::deceptive(&e.name) {
                t!(format!("DİKKAT: “{}” gerçek türünü gizliyor; bu bir program.", e.name), format!("WARNING: “{}” hides its real type; it is a program.", e.name))
            } else {
                t!(format!("“{}” arşivden gelen bir program ya da betik. Kaynağına güveniyor musunuz?", e.name), format!("“{}” is a program or script from an archive. Do you trust its source?", e.name))
            };
            let rows = vec![Row::Header(head), item(0, t!("Açma", "Don't open"), '\u{E711}'), item(1, t!("Yine de aç", "Open anyway"), '\u{E7BA}')];
            if glassmenu::run_popup(self.hwnd, rows, None, cursor()) != Some(1) {
                return;
            }
        }
        self.launch_entry(side, e, false);
    }

    /// Dosyayı uygulamasında ya da Not Defteri'nde açar; zip içindekini önce
    /// geçici klasöre çıkarır (kaydedilince arşive geri yazılır, bkz. `edits`).
    pub(super) fn launch_entry(&mut self, side: usize, e: Entry, notepad: bool) {
        let p = &self.panels[side];
        if let Loc::Zip(f, _) = &p.loc {
            let (f, inner) = (f.clone(), e.path.to_string_lossy().into_owned());
            if let Some(temp) = self.open_copy(&f, &inner) {
                return self.launch_copy(f, inner, temp, notepad);
            }
            self.start(t!(format!("“{}” açılıyor", e.name), format!("Opening “{}”", e.name)), move |prog| match arc::zip_take(&f, &inner, prog) {
                Ok(temp) => (Report::default(), After::Launch { zip: f, inner, temp, notepad }),
                Err(err) => {
                    let mut r = Report::default();
                    r.failed.push(err);
                    (r, After::Launch { zip: f, inner, temp: PathBuf::new(), notepad })
                }
            });
        } else {
            if p.unpacked.is_some() {
                self.say(vec![t!("Bu arşiv türü salt okunur; dosyada yapacağınız değişiklik arşive kaydedilmez.", "This archive type is read-only; changes to the file won't be saved into it.").into()], false);
            }
            if notepad {
                if let Some(h) = fsx::notepad(&e.path) {
                    unsafe {
                        let _ = CloseHandle(h);
                    }
                }
            } else {
                fsx::open(&e.path);
            }
        }
    }

    pub(super) fn extract_here(&mut self, side: usize, file: PathBuf, other: bool) {
        let base = if other { self.panels[1 - side].writable_dir().map(Path::to_path_buf) } else { file.parent().map(Path::to_path_buf) };
        let Some(base) = base else {
            self.say(vec![t!("Hedef klasöre yazılamaz.", "Can't write to the target folder.").into()], true);
            return;
        };
        let stem = file.file_stem().map(|s| s.to_string_lossy().trim_end_matches(".tar").to_string()).unwrap_or_else(|| "arsiv".into());
        let dest = fsx::unique(&base.join(stem));
        self.start(t!("Çıkarılıyor", "Extracting").into(), move |prog| {
            let mut rep = arc::extract_all(&file, &dest, prog);
            if dest.exists() {
                rep.made = vec![dest];
            }
            (rep, After::Refresh)
        });
    }

    pub(super) fn compress(&mut self, side: usize, ext: &str) {
        let p = &self.panels[side];
        let Some(dir) = p.writable_dir().map(Path::to_path_buf) else { return };
        let paths: Vec<PathBuf> = p.picked().into_iter().map(|e| e.path).collect();
        if paths.is_empty() {
            return;
        }
        if ext == "rar" && carlui_core::folders::rar_exe().is_none() {
            return self.say(vec![arc::no_rar().into()], true);
        }
        let out = arc::new_name(&dir, &paths, ext);
        self.start(t!("Sıkıştırılıyor", "Compressing").into(), move |prog| (arc::create(&out, &paths, prog), After::Refresh));
    }
}
