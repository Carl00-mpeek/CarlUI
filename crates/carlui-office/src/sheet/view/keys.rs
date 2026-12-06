//! Bu modül "tabloda klavye ne yapar" sorununu
//! çözüyor.

use super::*;
use crate::{app::ALT_EQ, sheet::reshape::Paste};

impl SheetView {
    pub(in crate::sheet) fn on_key(&mut self, vk: u16, k: &Keys) -> bool {
        if self.rename.is_some() {
            return self.rename_key(vk, k);
        }
        if self.edit.is_none() && self.ask.is_some() {
            return self.ask_key(vk, k);
        }
        if self.edit.is_none() && self.find.as_ref().is_some_and(|f| f.active) {
            return self.find_key(vk, k);
        }
        if let Some(e) = self.edit.as_ref() {
            let (typed, in_bar, formula) = (e.typed, e.in_bar, e.field.text.starts_with('='));
            match vk {
                0x0D => {
                    if !self.commit() {
                        return true;
                    }
                    let a = self.act;
                    self.go(if k.shift { (a.0.saturating_sub(1), a.1) } else { (a.0 + 1, a.1) }, false);
                }
                0x09 => {
                    if !self.commit() {
                        return true;
                    }
                    let a = self.act;
                    self.go(if k.shift { (a.0, a.1.saturating_sub(1)) } else { (a.0, a.1 + 1) }, false);
                }
                0x1B => self.edit = None,
                0x25..=0x28 if typed && !in_bar && !formula => {
                    if !self.commit() {
                        return true;
                    }
                    return self.key(vk, k);
                }
                0x26 | 0x28 => {}
                0x5A | 0x59 if k.ctrl => {
                    self.edit = None;
                    self.history(vk == 0x59);
                }
                _ => return self.edit.as_mut().is_some_and(|e| e.field.key(vk, k)),
            }
            return true;
        }
        if self.chart_key(vk) {
            return true;
        }
        let a = self.act;
        let from = if k.shift { self.end } else { self.act };
        match vk {
            0x25 => self.go(if k.ctrl { self.jump(from, 0, -1) } else { (from.0, from.1.saturating_sub(1)) }, k.shift),
            0x27 => self.go(if k.ctrl { self.jump(from, 0, 1) } else { (from.0, from.1 + 1) }, k.shift),
            0x26 => self.go(if k.ctrl { self.jump(from, -1, 0) } else { (from.0.saturating_sub(1), from.1) }, k.shift),
            0x28 => self.go(if k.ctrl { self.jump(from, 1, 0) } else { (from.0 + 1, from.1) }, k.shift),
            0x24 => self.go(if k.ctrl { (0, 0) } else { (from.0, 0) }, k.shift),
            0x23 if k.ctrl => {
                let (r, c) = self.book.sheets[self.sh].extent();
                self.go((r.saturating_sub(1), c.saturating_sub(1)), k.shift);
            }
            0x21 => {
                let n = self.page_rows();
                self.top = self.top.saturating_sub(n);
                self.go((from.0.saturating_sub(n), from.1), k.shift);
            }
            0x22 => {
                let n = self.page_rows();
                self.top = (self.top + n).min(MAX_R);
                self.go((from.0 + n, from.1), k.shift);
            }
            0x0D => self.go(if k.shift { (a.0.saturating_sub(1), a.1) } else { (a.0 + 1, a.1) }, false),
            0x09 => self.go(if k.shift { (a.0, a.1.saturating_sub(1)) } else { (a.0, a.1 + 1) }, false),
            0x71 => self.start_edit(None, false),
            0x2E => self.clear(),
            0x08 => self.start_edit(Some(""), false),
            0x41 if k.ctrl => {
                let (r, c) = self.book.sheets[self.sh].extent();
                self.act = (0, 0);
                self.end = (r.max(1) - 1, c.max(1) - 1);
            }
            0x43 if k.ctrl => {
                if self.copy() {
                    app::toast(t!("Kopyalandı", "Copied"));
                }
            }
            0x58 if k.ctrl => self.cut(),
            0x56 if k.ctrl && k.shift => self.special_paste(Paste::Values),
            0x56 if k.ctrl => self.paste(),
            0x46 | 0x48 if k.ctrl => self.open_find(vk == 0x48),
            0x4C if k.ctrl && k.shift => self.toggle_filter(),
            0x44 if k.ctrl => self.fill_sel(true),
            0x52 if k.ctrl => self.fill_sel(false),
            0x1B if self.find.is_some() => self.find = None,
            0x1B if self.clip.is_some() => self.clip = None,
            0x5A if k.ctrl => self.history(false),
            0x59 if k.ctrl => self.history(true),
            0x42 if k.ctrl => self.cmd(Cmd::Bold),
            0x49 if k.ctrl => self.cmd(Cmd::Italic),
            0xBB | 0x6B if k.ctrl => self.cmd(Cmd::Zoom(1)),
            0xBD | 0x6D if k.ctrl => self.cmd(Cmd::Zoom(-1)),
            _ => return false,
        }
        true
    }

    /// Alt ile basılan kısayollar (Ctrl+Alt+V gibi). İşlendiyse true.
    pub(in crate::sheet) fn on_alt(&mut self, vk: u16, ctrl: bool) -> bool {
        if self.edit.is_some() || self.ask.is_some() || self.rename.is_some() || self.find.as_ref().is_some_and(|f| f.active) {
            return false;
        }
        match (vk, ctrl) {
            (0x56, true) => self.special_menu(),
            (0x28, false) if self.drop_rect().is_some() => self.drop_menu(),
            (ALT_EQ, false) => self.auto_sum(),
            _ => return false,
        }
        true
    }

    pub(in crate::sheet) fn on_char(&mut self, ch: char) -> bool {
        if let Some((_, f)) = self.rename.as_mut() {
            f.insert(&ch.to_string());
            return true;
        }
        if self.edit.is_none() && self.ask_char(ch) {
            return true;
        }
        if self.edit.is_none() && self.find_char(ch) {
            return true;
        }
        match self.edit.as_mut() {
            Some(e) => e.field.insert(&ch.to_string()),
            None => {
                self.start_edit(Some(""), false);
                if let Some(e) = self.edit.as_mut() {
                    e.field.insert(&ch.to_string());
                }
            }
        }
        true
    }
}
