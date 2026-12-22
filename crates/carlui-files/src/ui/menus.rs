//! Sağ tık menüleri: öğe, adres çubuğu ve kenar çubuğu.

use super::*;

impl Ui {
    pub(super) fn run_menu(&mut self, side: usize, row: Option<usize>) {
        if matches!(self.panels[side].loc, Loc::Trash) {
            return self.trash_menu(side, row);
        }
        let p = &self.panels[side];
        let ro = p.read_only();
        let zip = matches!(p.loc, Loc::Zip(..));
        let picked = p.picked();
        let other_ok = self.target_of(1 - side, None).is_some();
        let mut rows = Vec::new();
        let one = picked.first().filter(|_| row.is_some()).cloned();
        if let Some(e) = &one {
            rows.push(item(1, t!("Aç", "Open"), '\u{E8E5}'));
            let akind = if zip { None } else { arc::kind(&e.path) };
            if !e.dir && akind.is_none() {
                rows.push(item(16, t!("Not Defteri'nde aç", "Open in Notepad"), '\u{E70F}'));
            }
            if e.dir {
                rows.push(item(15, if self.split { t!("Karşı panelde aç", "Open in other panel") } else { t!("Yan yana aç   Alt+sürükle", "Open side by side   Alt+drag") }, '\u{E8A0}'));
            }
            if akind.is_some() {
                rows.push(item(2, t!("Buraya çıkar", "Extract here"), '\u{E7B8}'));
                if self.panels[1 - side].writable_dir().is_some() {
                    rows.push(item(3, t!("Karşı panele çıkar", "Extract to other panel"), '\u{E7B8}'));
                }
            }
            rows.push(Row::Sep);
            if other_ok && !matches!(p.loc, Loc::Drives) {
                rows.push(item(4, t!("Karşı panele kopyala   F5", "Copy to other panel   F5"), '\u{E8C8}'));
                if !ro && !zip {
                    rows.push(item(5, t!("Karşı panele taşı   F6", "Move to other panel   F6"), '\u{E8DE}'));
                }
            }
            if !ro && !zip {
                let kinds = vec![item(6, "ZIP", '\u{E7B8}'), item(7, "7z", '\u{E7B8}'), item(17, "RAR", '\u{E7B8}')];
                rows.push(Row::Sub { text: t!("Sıkıştır", "Compress").into(), icon: Icon::Glyph('\u{E7B8}', None), rows: kinds });
                rows.push(item(8, t!("Yeniden adlandır   F2", "Rename   F2"), '\u{E8AC}'));
                rows.push(item(11, t!("Sil   Del", "Delete   Del"), '\u{E74D}'));
            }
            if !zip {
                rows.push(Row::Sep);
                rows.push(item(9, t!("Yolu kopyala", "Copy path"), '\u{E71B}'));
                rows.push(item(10, t!("Gezgin'de göster", "Show in Explorer"), '\u{EC50}'));
                if e.dir && p.unpacked.is_none() && !matches!(p.loc, Loc::Drives) {
                    if self.pinned(&e.path) {
                        rows.push(item(14, t!("Hızlı erişimden kaldır", "Unpin from Quick access"), '\u{E77A}'));
                    } else {
                        rows.push(item(13, t!("Hızlı erişime sabitle", "Pin to Quick access"), '\u{E718}'));
                    }
                }
                rows.push(item(12, t!("Özellikler", "Properties"), '\u{E946}'));
            }
        } else {
            if p.writable_dir().is_some() {
                let kinds = vec![
                    item(20, t!("Klasör   F7", "Folder   F7"), '\u{E8F4}'),
                    item(30, t!("Metin belgesi", "Text document"), '\u{E8A5}'),
                    item(31, t!("Zengin metin belgesi", "Rich text document"), '\u{E8D2}'),
                    item(32, t!("Bit eşlem resmi", "Bitmap image"), '\u{E91B}'),
                ];
                rows.push(Row::Sub { text: t!("Yeni", "New").into(), icon: Icon::Glyph('\u{E710}', None), rows: kinds });
            }
            if self.clip.is_some() && self.target_of(side, None).is_some() {
                rows.push(item(23, t!("Yapıştır   Ctrl+V", "Paste   Ctrl+V"), '\u{E77F}'));
            }
            rows.push(item(21, t!("Yenile   Ctrl+R", "Refresh   Ctrl+R"), '\u{E72C}'));
            if p.loc.dir().is_some() {
                rows.push(item(22, t!("Gezgin'de aç", "Open in Explorer"), '\u{EC50}'));
                if p.unpacked.is_none() {
                    let here = p.loc.dir().is_some_and(|d| self.pinned(d));
                    rows.push(if here { item(25, t!("Bu klasörü hızlı erişimden kaldır", "Unpin this folder"), '\u{E77A}') } else { item(24, t!("Bu klasörü hızlı erişime sabitle", "Pin this folder to Quick access"), '\u{E718}') });
                }
                rows.push(item(9, t!("Yolu kopyala", "Copy path"), '\u{E71B}'));
            }
        }
        while matches!(rows.last(), Some(Row::Sep)) {
            rows.pop();
        }
        let Some(id) = glassmenu::run_context(self.hwnd, rows, cursor()) else { return };
        let path_of = |e: &Entry| e.path.clone();
        match id {
            1 => {
                if let Some(e) = one {
                    self.open_entry(side, e);
                }
            }
            2 | 3 => {
                if let Some(e) = one {
                    self.extract_here(side, e.path, id == 3);
                }
            }
            4 | 5 => {
                self.side = side;
                self.transfer_to_other(id == 5);
            }
            6 => self.compress(side, "zip"),
            7 => self.compress(side, "7z"),
            17 => self.compress(side, "rar"),
            16 => {
                if let Some(e) = one {
                    self.launch_entry(side, e, true);
                }
            }
            8 => self.rename(),
            9 => {
                let text = if one.is_some() { picked.iter().map(path_of).map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n") } else { self.panels[side].loc.dir().map(|d| d.display().to_string()).unwrap_or_default() };
                carlui_ui::textarea::set_clipboard(&text);
            }
            10 => {
                if let Some(e) = one {
                    fsx::reveal(&e.path);
                }
            }
            11 => self.delete(view::shift()),
            12 => {
                if let Some(e) = one {
                    fsx::properties(&e.path);
                }
            }
            20 => {
                self.side = side;
                self.new_dir();
            }
            30 => self.new_file(side, t!("Yeni metin belgesi.txt", "New text document.txt"), b""),
            // Boş .rtf'yi WordPad bozuk sayar; en küçük geçerli belge yazılır.
            31 => self.new_file(side, t!("Yeni zengin metin belgesi.rtf", "New rich text document.rtf"), b"{\\rtf1}"),
            32 => self.new_file(side, t!("Yeni bit eşlem resmi.bmp", "New bitmap image.bmp"), b""),
            21 => self.refresh(side),
            13 | 14 => {
                if let Some(e) = one {
                    self.pin(e.path, id == 13);
                }
            }
            15 => {
                if let Some(e) = one {
                    let loc = match &self.panels[side].loc {
                        Loc::Zip(f, _) => Loc::Zip(f.clone(), e.path.to_string_lossy().into_owned()),
                        _ => Loc::Dir(e.path),
                    };
                    self.open_beside(side, loc);
                }
            }
            24 | 25 => {
                if let Some(d) = self.panels[side].loc.dir().map(Path::to_path_buf) {
                    self.pin(d, id == 24);
                }
            }
            22 => {
                if let Some(d) = self.panels[side].loc.dir() {
                    fsx::explore(d);
                }
            }
            23 => self.paste(),
            _ => {}
        }
    }

    /// Adres çubuğunda sağ tık; `crumb` = üstüne tıklanan yol parçası.
    pub(super) fn address_menu(&mut self, side: usize, crumb: Option<Loc>) {
        self.side = side;
        let here = self.panels[side].loc.clone();
        let cur = self.loc_path(side, &here);
        let part = crumb.as_ref().and_then(|l| self.loc_path(side, l)).filter(|p| cur.as_ref().is_none_or(|c| !fsx::same(c, p)));
        let mut rows = Vec::new();
        if cur.is_some() {
            rows.push(item(1, t!("Adresi kopyala", "Copy address"), '\u{E8C8}'));
            rows.push(item(2, t!("Adresi metin olarak kopyala (tırnaklı)", "Copy address as text (quoted)"), '\u{E8C8}'));
        }
        if let Some(p) = &part {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
            rows.push(item(3, &t!(format!("“{name}” konumunu kopyala"), format!("Copy “{name}” location")), '\u{E8C8}'));
        }
        rows.push(Row::Sep);
        rows.push(item(4, t!("Adresi düzenle   Ctrl+L", "Edit address   Ctrl+L"), '\u{E70F}'));
        let open = part.clone().or(cur.clone()).filter(|p| p.is_dir());
        if open.is_some() {
            rows.push(item(5, t!("Gezgin'de aç", "Open in Explorer"), '\u{EC50}'));
        }
        let Some(id) = glassmenu::run_context(self.hwnd, rows, cursor()) else { return };
        match id {
            1 => self.copy_text(cur.map(|p| p.display().to_string()).unwrap_or_default()),
            2 => self.copy_text(cur.map(|p| format!("\"{}\"", p.display())).unwrap_or_default()),
            3 => self.copy_text(part.map(|p| p.display().to_string()).unwrap_or_default()),
            4 => self.edit_address(side),
            5 => {
                if let Some(d) = open {
                    fsx::explore(&d);
                }
            }
            _ => {}
        }
    }

    /// Sol menüde sağ tık.
    pub(super) fn nav_menu(&mut self, loc: Loc) {
        let dir = loc.dir().map(Path::to_path_buf);
        let mut rows = vec![item(1, t!("Aç", "Open"), '\u{E8E5}')];
        if self.split {
            rows.push(item(2, t!("Karşı panelde aç", "Open in other panel"), '\u{E8A0}'));
        } else {
            rows.push(item(2, t!("Yan yana aç", "Open side by side"), '\u{E8A0}'));
        }
        if let Some(d) = &dir {
            rows.push(Row::Sep);
            if self.pinned(d) {
                rows.push(item(3, t!("Hızlı erişimden kaldır", "Unpin from Quick access"), '\u{E77A}'));
            } else {
                rows.push(item(4, t!("Hızlı erişime sabitle", "Pin to Quick access"), '\u{E718}'));
            }
            rows.push(item(5, t!("Gezgin'de aç", "Open in Explorer"), '\u{EC50}'));
        }
        let Some(id) = glassmenu::run_context(self.hwnd, rows, cursor()) else { return };
        match id {
            1 => self.click(A::Nav(loc), &mut Ctx { hwnd: self.hwnd, close: false }),
            2 => {
                let s = self.side;
                self.open_beside(s, loc);
            }
            3 | 4 => {
                if let Some(d) = dir {
                    self.pin(d, id == 4);
                }
            }
            5 => {
                if let Some(d) = dir {
                    fsx::explore(&d);
                }
            }
            _ => {}
        }
    }
}
