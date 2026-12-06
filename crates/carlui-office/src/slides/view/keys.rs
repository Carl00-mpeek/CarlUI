//! Bu modül "sunumda klavye ve tekerlek ne yapar" sorununu
//! çözüyor.

use super::*;

impl SlideView {
    pub(in crate::slides) fn edit_key(&mut self, vk: u16, k: &Keys) -> Out {
        let Some(si) = self.sel else { return Out::No };
        let Some(nav) = self.nav(si) else { return Out::No };
        let editing = matches!(vk, 0x08 | 0x2E | 0x0D) || (vk == 0x09 && !k.ctrl) || (k.ctrl && matches!(vk, 0x58 | 0x56));
        let kind = if matches!(vk, 0x08 | 0x2E) && !k.ctrl { Last::Deleting } else { Last::Other };
        let snap = editing.then(|| self.snapshot());
        let paras = &mut self.d.slides[self.cur].shapes[si].paras;
        let out = richedit::key(paras, &mut self.ed, vk, k, &nav);
        match out {
            Out::Changed => {
                if let Some(s) = snap {
                    if kind == Last::Other || self.last != kind {
                        self.push(s);
                    }
                }
                self.last = kind;
                self.text_changed(si);
            }
            Out::Moved => self.last = Last::Other,
            Out::No => {}
        }
        out
    }

    pub(in crate::slides) fn on_key(&mut self, vk: u16, k: &Keys) -> bool {
        if self.present.is_some() {
            return self.present_key(vk);
        }
        if vk == 0x74 {
            // F5 baştan, Shift+F5 bu slayttan.
            self.present_from(if k.shift { self.cur } else { 0 });
            return true;
        }
        if self.shortcut(vk, k) {
            return true;
        }
        if self.edit {
            match vk {
                0x1B => {
                    self.edit = false;
                    return true;
                }
                0x09 if !k.ctrl && self.indent_at_start(k.shift) => return true,
                _ => {}
            }
            return self.edit_key(vk, k) != Out::No;
        }
        let step = if k.ctrl { 0.5 } else if k.shift { 10.0 } else { 2.0 };
        match (vk, self.sel) {
            (0x1B, Some(_)) => self.sel = None,
            (0x2E | 0x08, Some(_)) => self.command(Cmd::Remove),
            (0x2E, None) => self.command(Cmd::Remove),
            (0x25, Some(_)) => self.nudge(-step, 0.0),
            (0x27, Some(_)) => self.nudge(step, 0.0),
            (0x26, Some(_)) => self.nudge(0.0, -step),
            (0x28, Some(_)) => self.nudge(0.0, step),
            (0x0D, Some(si)) => self.start_edit(si, true),
            (0x71, Some(si)) => self.start_edit(si, false),
            (0x25 | 0x26 | 0x21, _) => self.go(self.cur.saturating_sub(1)),
            (0x27 | 0x28 | 0x22, _) => self.go(self.cur + 1),
            (0x24, _) => self.go(0),
            (0x23, _) => self.go(usize::MAX),
            (0x09, _) => {
                // Tab: şekiller arasında gez.
                let n = self.d.slides[self.cur].shapes.len();
                if n > 0 {
                    self.sel = Some(match self.sel {
                        Some(i) if k.shift => (i + n - 1) % n,
                        Some(i) => (i + 1) % n,
                        None => 0,
                    });
                }
            }
            _ => return false,
        }
        true
    }

    pub(in crate::slides) fn on_char(&mut self, ch: char) -> bool {
        if ch.is_control() || self.present.is_some() {
            return false;
        }
        if !self.edit {
            // Seçili şekle yazmaya başlamak metnini değiştirir (PowerPoint gibi).
            let Some(si) = self.sel else { return false };
            if !self.d.slides[self.cur].shapes.get(si).is_some_and(|s| s.has_text()) {
                return false;
            }
            self.start_edit(si, true);
        }
        let Some(si) = self.sel else { return false };
        if self.last != Last::Typing || self.ed.cur.has_sel() {
            self.push(self.snapshot());
        }
        let paras = &mut self.d.slides[self.cur].shapes[si].paras;
        if richedit::typed(paras, &mut self.ed, ch) == Out::Changed {
            self.last = Last::Typing;
            self.text_changed(si);
            return true;
        }
        false
    }

    pub(in crate::slides) fn on_wheel(&mut self, d: f32, k: &Keys) {
        if self.present.is_some() {
            self.present_step(d < 0.0);
            return;
        }
        if self.mouse.0 >= 0.0 && self.mouse.0 < self.area.x + RAIL {
            self.rail_scroll -= d * 90.0;
            return;
        }
        if k.ctrl {
            self.command(Cmd::Zoom(if d > 0.0 { 1 } else { -1 }));
        } else if d < 0.0 {
            self.go(self.cur + 1);
        } else {
            self.go(self.cur.saturating_sub(1));
        }
    }
}
