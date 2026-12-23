//! Düzenleyicide fare, klavye ve düğmeler.

use super::*;

impl Overlay {
    pub fn down(&mut self, x: f32, y: f32) -> Out {
        if self.text.is_some() {
            let (ix, iy) = self.to_img(x, y);
            if let Some(tm) = self.text.as_mut() {
                tm.down(ix, iy);
            }
            self.redraw();
            return Out::None;
        }
        if let Some(b) = self.buttons.iter().find(|(_, r)| inside(r, x, y)).map(|b| b.0) {
            return self.press(b);
        }
        self.finish_typing();
        let (ix, iy) = self.to_img(x, y);
        let in_sel = self.sel_norm().is_some_and(|(a, b, c, d)| ix >= a && ix <= c && iy >= b && iy <= d);
        match self.tool {
            Tool::Pen if in_sel => self.marks.push(Mark::Stroke { pts: vec![(ix, iy)], color: self.color, width: 4.0 / self.k.max(0.5) }),
            Tool::Text if in_sel => {
                self.marks.push(Mark::Text { x: ix, y: iy - 14.0, s: String::new(), color: self.color, size: 28.0 });
                self.typing = Some(self.marks.len() - 1);
            }
            Tool::Eraser => self.erase_at(ix, iy),
            _ => {
                // Yeni seçim (çizim yoksa ya da seçim aracındaysa). Düzenlenen
                // resimde yalnızca Kırp aracıyla: seçilen alan kaydedilir.
                if (self.editing.is_none() || self.tool == Tool::Select) && (self.tool == Tool::Select || !in_sel) {
                    self.tool = Tool::Select;
                    self.sel = Some((ix, iy, ix, iy));
                    self.drag = Some((ix, iy));
                    self.qr.clear();
                }
            }
        }
        self.redraw();
        Out::None
    }

    pub fn moved(&mut self, x: f32, y: f32, button: bool) {
        let (ix, iy) = self.to_img(x, y);
        if let Some(tm) = self.text.as_mut() {
            if button && tm.drag(ix, iy) {
                self.redraw();
            }
            return;
        }
        let mut dirty = false;
        if let (Some((sx, sy)), true) = (self.drag, button) {
            self.sel = Some((sx, sy, ix, iy));
            dirty = true;
        } else if button && self.tool == Tool::Pen {
            if let Some(Mark::Stroke { pts, .. }) = self.marks.last_mut() {
                if let Some((a, b, c, d)) = self.sel.map(|(a, b, c, d)| (a.min(c), b.min(d), a.max(c), b.max(d))) {
                    pts.push((ix.clamp(a, c), iy.clamp(b, d)));
                    dirty = true;
                }
            }
        }
        let hover = self.buttons.iter().find(|(_, r)| inside(r, x, y)).map(|b| b.0);
        if hover != self.hover {
            self.hover = hover;
            dirty = true;
        }
        if dirty {
            self.redraw();
        }
    }

    pub fn up(&mut self, _x: f32, _y: f32) -> Out {
        if let Some(tm) = self.text.as_mut() {
            tm.up();
            self.redraw();
            return Out::None;
        }
        if self.drag.take().is_some() {
            if let Some((a, b, c, d)) = self.sel_norm() {
                // Sürüklemeden tıklandı: tıklanan monitörün tamamı.
                if c - a < 4.0 || d - b < 4.0 {
                    let m = self.mon_at(a, b);
                    self.sel = Some((m.left, m.top, m.right, m.bottom));
                }
            }
            // "Seçince kopyala": araç çubuğu beklenmeden panoya.
            if self.auto_copy && self.editing.is_none() && self.has_selection() {
                return Out::Copy;
            }
            self.scan_qr();
            self.redraw();
        }
        Out::None
    }

    pub fn key(&mut self, vk: u16, ctrl: bool) -> Out {
        if let Some(tm) = self.text.as_mut() {
            match (vk, ctrl) {
                // Esc: metin seçmeden çık, alan ve araç çubuğu geri gelsin.
                (0x1B, _) => {
                    self.text = None;
                    crate::shots::TEXT_MODE.store(false, std::sync::atomic::Ordering::SeqCst);
                    self.redraw();
                }
                (0x43, true) | (0x0D, _) if !tm.chosen.is_empty() => return Out::Text,
                (0x41, true) => {
                    tm.chosen = (0..tm.words.len()).collect();
                    self.redraw();
                }
                _ => {}
            }
            return Out::None;
        }
        if self.typing.is_some() {
            match vk {
                0x1B | 0x0D => self.finish_typing(),
                0x08 => {
                    if let Some(Mark::Text { s, .. }) = self.typing.and_then(|i| self.marks.get_mut(i)) {
                        s.pop();
                    }
                }
                _ => return Out::None,
            }
            self.redraw();
            return Out::None;
        }
        match (vk, ctrl) {
            (0x1B, _) => return Out::Cancel,
            (0x0D, _) if self.has_selection() => return Out::Enter,
            (0x43, true) if self.has_selection() => return Out::Copy,
            (0x53, true) if self.has_selection() => return Out::Save,
            (0x52, true) if self.has_selection() && self.editing.is_none() => return Out::Record,
            (0x54, true) if self.has_selection() => {
                let shift = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x10) } < 0;
                return if shift { Out::Translate } else { Out::Ocr };
            }
            (0x5A, true) | (0x2E, false) => {
                self.marks.pop();
            }
            (0x58, false) if self.has_selection() => return self.begin_text(),
            (0x43, false) => self.set_tool(Tool::Select),
            (0x50, false) => self.set_tool(Tool::Pen),
            (0x54, false) => self.set_tool(Tool::Text),
            (0x45, false) => self.set_tool(Tool::Eraser),
            _ => return Out::None,
        }
        self.redraw();
        Out::None
    }

    pub fn char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        if let Some(Mark::Text { s, .. }) = self.typing.and_then(|i| self.marks.get_mut(i)) {
            s.push(c);
            self.redraw();
        }
    }

    pub fn typing(&self) -> bool {
        self.typing.is_some()
    }

    pub(super) fn finish_typing(&mut self) {
        if let Some(i) = self.typing.take() {
            if matches!(self.marks.get(i), Some(Mark::Text { s, .. }) if s.trim().is_empty()) {
                self.marks.remove(i);
            }
        }
    }

    /// Seçili alanda metin seçmeyi başlat; okuma adada (Out::TextSel).
    pub(super) fn begin_text(&mut self) -> Out {
        self.finish_typing();
        let Some(area) = self.sel_norm().filter(|_| self.has_selection()) else { return Out::None };
        self.text = Some(TextMode::new(area));
        self.hover = None;
        crate::shots::TEXT_MODE.store(true, std::sync::atomic::Ordering::SeqCst);
        self.redraw();
        Out::TextSel
    }

    pub(super) fn set_tool(&mut self, t: Tool) {
        self.finish_typing();
        if self.has_selection() {
            self.tool = t;
        }
    }

    pub(super) fn press(&mut self, b: Btn) -> Out {
        match b {
            Btn::Tool(t) => self.set_tool(if self.tool == t { Tool::Select } else { t }),
            Btn::Color(_) => {
                let i = (self.color + 1) % COLORS.len();
                self.color = i;
                if let Some(Mark::Text { color, .. }) = self.typing.and_then(|i| self.marks.get_mut(i)) {
                    *color = i;
                }
            }
            Btn::Undo => {
                self.finish_typing();
                self.marks.pop();
            }
            Btn::Copy => {
                self.finish_typing();
                return Out::Copy;
            }
            Btn::Ocr => {
                self.finish_typing();
                return Out::Ocr;
            }
            Btn::Translate => {
                self.finish_typing();
                return Out::Translate;
            }
            Btn::TextSel => return self.begin_text(),
            Btn::Record => {
                self.finish_typing();
                return Out::Record;
            }
            Btn::Save => {
                self.finish_typing();
                return Out::Save;
            }
            Btn::More => {
                self.more ^= true;
                self.more_from = self.more_p;
                self.more_at = Some(std::time::Instant::now());
                unsafe {
                    SetTimer(self.hwnd, MORE_TIMER, 15, None);
                }
            }
            Btn::Close => return Out::Cancel,
            Btn::Qr(i, a) => {
                self.finish_typing();
                return Out::Qr(i, a);
            }
        }
        self.redraw();
        Out::None
    }

    pub(super) fn text_box(&self, x: f32, y: f32, s: &str, size: f32) -> (f32, f32) {
        unsafe {
            let w = wide(if s.is_empty() { " " } else { s });
            let Ok(fmt) = self.dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr")) else { return (x + 10.0, y + size) };
            let Ok(l) = self.dw.CreateTextLayout(&w, &fmt, 10_000.0, 10_000.0) else { return (x + 10.0, y + size) };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            (x + m.widthIncludingTrailingWhitespace, y + m.height)
        }
    }

    pub(super) fn erase_at(&mut self, x: f32, y: f32) {
        let tol = 12.0 / self.k;
        let hit = self.marks.iter().rposition(|m| match m {
            Mark::Stroke { pts, width, .. } => pts.iter().any(|p| (p.0 - x).hypot(p.1 - y) <= tol + width),
            Mark::Text { x: tx, y: ty, s, size, .. } => {
                let (r, b) = self.text_box(*tx, *ty, s, *size);
                x >= tx - tol && x <= r + tol && y >= ty - tol && y <= b + tol
            }
        });
        if let Some(i) = hit {
            self.marks.remove(i);
        }
    }
}
