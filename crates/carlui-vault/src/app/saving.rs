//! Düzenleyicideki kaydı kasaya kaydetme; içe aktarılacak dosyayı seçme ve
//! dışa aktarma dosyası penceresi.

use super::*;

impl App {
    pub(super) fn save(&mut self) {
        let View::Edit(e) = &self.view else { return };
        let name = e.name.as_str().trim().to_string();
        if name.is_empty() {
            self.error = Some(t!("Kayda bir ad verin.", "Give the item a name.").into());
            self.focus = Some(Focus::Name);
            return;
        }
        let meta = Meta { name, category: e.category, updated: now() };
        let mut body = e.body();
        let (id, new_file, drop_file) = (e.id.clone(), e.new_file.as_ref().map(|(n, d)| (n.clone(), d.clone())), e.drop_file);
        let Some(v) = self.vault.as_mut() else { return };
        let r = (|| -> Result<(), Error> {
            let id = match id {
                Some(id) => {
                    v.update(&id, meta.clone(), &body)?;
                    id
                }
                None => v.add(meta.clone(), &body)?,
            };
            if drop_file {
                v.remove_file(&id);
            }
            if let Some((n, d)) = new_file {
                body.file = Some(v.attach(&id, &n, &d)?);
                v.update(&id, meta, &body)?;
            }
            Ok(())
        })();
        match r {
            Ok(()) => {
                self.go(View::List);
                self.toast(t!("Kaydedildi", "Saved"));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(super) fn pick_file(&mut self) {
        let Some(path) = dialog::open(self.hwnd) else { return };
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size > MAX_FILE {
            self.error = Some(t!("Dosya 25 MB'tan büyük.", "File is larger than 25 MB.").into());
            return;
        }
        match std::fs::read(&path) {
            Ok(d) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if let View::Edit(e) = &mut self.view {
                    if e.name.text.is_empty() {
                        e.name = TextBox::new(&name, false);
                    }
                    e.new_file = Some((name, Zeroizing::new(d)));
                    e.drop_file = false;
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(super) fn export_file(&mut self) {
        let View::Edit(e) = &self.view else { return };
        let data = match (&e.new_file, &e.id, &e.file) {
            (Some((n, d)), _, _) => Some((n.clone(), d.clone())),
            (None, Some(id), Some(f)) => match self.vault.as_ref().map(|v| v.read_file(id)) {
                Some(Ok(d)) => Some((f.name.clone(), d)),
                Some(Err(err)) => {
                    self.error = Some(err.to_string());
                    None
                }
                None => None,
            },
            _ => None,
        };
        let Some((name, d)) = data else { return };
        let Some(path) = dialog::save(self.hwnd, &name) else { return };
        match std::fs::write(&path, &d[..]) {
            Ok(()) => self.toast(t!("Dosya dışa aktarıldı (şifresiz)", "File exported (unencrypted)")),
            Err(e) => self.error = Some(e.to_string()),
        }
    }
}
