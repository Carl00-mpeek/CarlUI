//! Adres çubuğu: düzenleme, öneriler ve yazılan yola gitme.

use super::*;

impl Ui {
    /// Bir yerin kopyalanabilir / yazılabilir yolu (Bu bilgisayar, arama ve
    /// çöp kutusunun yolu yok).
    pub(super) fn loc_path(&self, side: usize, loc: &Loc) -> Option<PathBuf> {
        match loc {
            Loc::Dir(d) => {
                // Açılmış arşivin geçici klasörü yerine arşivin kendi yolu.
                if let Some(u) = self.panels[side].unpacked.as_ref() {
                    if let Ok(rel) = d.strip_prefix(&u.root) {
                        return Some(u.archive.join(rel));
                    }
                }
                Some(d.clone())
            }
            Loc::Zip(f, inner) => Some(if inner.is_empty() { f.clone() } else { f.join(inner.replace('/', "\\")) }),
            _ => None,
        }
    }

    pub(super) fn copy_text(&mut self, text: String) {
        carlui_ui::textarea::set_clipboard(&text);
        self.say(vec![t!("Kopyalandı", "Copied").into(), text], false);
    }

    /// Adres çubuğunu yazı kipine alır; yol tümüyle seçili gelir.
    pub(super) fn edit_address(&mut self, side: usize) {
        self.side = side;
        let loc = self.panels[side].loc.clone();
        let text = self.loc_path(side, &loc).map(|p| p.display().to_string()).unwrap_or_default();
        let mut field = Field::new(&text);
        field.key(0x41, true);
        self.addr = Some(Addr { field, side, sugg: Vec::new(), pick: None, bad: false });
        self.focus = Focus::Address;
    }

    /// Yazılanın son parçasıyla başlayan alt klasörleri bulur.
    pub(super) fn suggest(&mut self) {
        let Some(a) = self.addr.as_mut() else { return };
        a.bad = false;
        a.pick = None;
        a.sugg.clear();
        let full = expand(&a.field.text);
        let s = full.to_string_lossy().into_owned();
        let Some(cut) = s.rfind('\\') else { return };
        let (dir, prefix) = (PathBuf::from(&s[..=cut]), s[cut + 1..].to_lowercase());
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        let hidden = show_hidden();
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n.starts_with(&prefix) && (hidden || !prefix.is_empty() || !n.starts_with('.')) && n != prefix
            })
            .map(|e| e.path())
            .collect();
        v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        v.truncate(8);
        a.sugg = v;
    }

    /// Öneriyi kutuya yazar (Tab): sonuna `\` eklenir, alt klasörleri gelir.
    pub(super) fn complete(&mut self) {
        let Some(a) = self.addr.as_mut() else { return };
        let Some(p) = a.sugg.get(a.pick.unwrap_or(0)) else { return };
        a.field.text = format!("{}\\", p.display());
        self.suggest();
    }

    /// Enter: yazılan yere (ya da seçili öneriye) git.
    pub(super) fn address_go(&mut self) {
        let Some(a) = self.addr.as_ref() else { return };
        let side = a.side;
        let raw = a.field.text.trim().to_string();
        let target = match a.pick.and_then(|i| a.sugg.get(i)) {
            Some(p) => p.clone(),
            None => expand(&raw),
        };
        let lower = raw.to_lowercase();
        let loc = if raw.is_empty() || lower == "this pc" || lower == "bu bilgisayar" {
            Some((Loc::Drives, None))
        } else if target.is_dir() {
            Some((Loc::Dir(target), None))
        } else if target.is_file() {
            // Dosya yazıldıysa bulunduğu klasör açılır, dosya seçili gelir.
            let name = target.file_name().map(|n| n.to_string_lossy().into_owned());
            target.parent().map(|d| (Loc::Dir(d.to_path_buf()), name))
        } else {
            None
        };
        let Some((loc, keep)) = loc else {
            if let Some(a) = self.addr.as_mut() {
                a.bad = true;
            }
            self.say(vec![t!(format!("“{raw}” bulunamadı."), format!("Can't find “{raw}”."))], true);
            return;
        };
        self.addr = None;
        self.focus = Focus::Panel;
        self.side = side;
        self.navigate(side, loc);
        if let Some(k) = keep {
            self.panels[side].keep = vec![k];
        }
    }
}
