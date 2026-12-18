//! Fare dock üstündeyken önizleme ve ipuçları.

use super::*;

impl App {
    pub(super) fn preview_items(&self, i: usize) -> Vec<(HWND, String)> {
        self.dock.entries[i].windows.iter().map(|&h| (h, tracker::title(h))).collect()
    }

    pub(super) fn show_preview(&mut self, i: usize) {
        let items = self.preview_items(i);
        let e = &self.dock.entries[i];
        let key = e.key.clone();
        let session = media::find(&e.app);
        let anchor = self.dock.anchor(i);
        let _ = self.popup.show_preview(&self.gfx, &key, &items, session, anchor);
        media::refresh(self.hwnd);
    }

    /// Medya oturumları değişti: açık önizleme güncellensin.
    pub(super) fn media_changed(&mut self) {
        if self.popup.mode != Mode::Preview {
            return;
        }
        let Some(i) = self.dock.entries.iter().position(|e| e.key == self.popup.key) else { return };
        if !self.popup.update_media(media::find(&self.dock.entries[i].app)) {
            self.show_preview(i);
        }
    }

    /// Fare dock üzerinde dolaştıkça etiket/önizleme durumunu günceller.
    pub(super) fn update_hover(&mut self) {
        let hwnd = self.hwnd;
        match self.dock.hovered() {
            Some(i) => unsafe {
                let _ = KillTimer(hwnd, TIMER_GRACE);
                let e = &self.dock.entries[i];
                let key = e.key.clone();
                if self.popup.key == key && self.popup.mode != Mode::Hidden {
                    return;
                }
                let has_windows = e.kind == Kind::App && !e.windows.is_empty();
                // Önizleme açıkken başka bir uygulamaya geçince bekletmeden onunkini göster.
                if self.popup.mode == Mode::Preview && has_windows {
                    self.show_preview(i);
                    return;
                }
                let _ = KillTimer(hwnd, TIMER_PREVIEW);
                if self.dock.cfg.dock.show_labels {
                    let name = e.name.clone();
                    let anchor = self.dock.anchor(i);
                    let _ = self.popup.show_label(&self.gfx, &key, &name, anchor);
                } else {
                    self.popup.hide();
                    self.popup.key = key;
                }
                if has_windows && self.dock.cfg.dock.show_previews {
                    SetTimer(hwnd, TIMER_PREVIEW, 450, None);
                    // Önizleme açılana dek oturum listesi hazır olsun.
                    media::refresh(hwnd);
                }
            },
            None => unsafe {
                let _ = KillTimer(hwnd, TIMER_PREVIEW);
                if self.popup.mode != Mode::Hidden {
                    SetTimer(hwnd, TIMER_GRACE, 200, None);
                }
            },
        }
    }
}
