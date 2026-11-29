//! Sağ tık menüleri: kutucuk, klasör ve boş alan menüleri ile güç menüsü.

use super::*;

impl App {
    pub(super) fn menu(&mut self, rows: Vec<Row>) -> Option<usize> {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let r = glassmenu::run(self.hwnd, rows, Some(carlui_ui::tone::accent(self.accent)), (pt.x, pt.y));
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
        r
    }

    pub(super) fn item(id: usize, text: &str, g: char) -> Row {
        Row::Item { id, text: text.into(), icon: Icon::Glyph(g, None) }
    }

    pub(super) fn context(&mut self, a: Option<Act>) {
        self.finish_rename();
        match a {
            Some(Act::Tile(None, i)) if matches!(self.store.items.get(i), Some(Item::Folder { .. })) => {
                let rows = vec![Self::item(0, t!("Aç", "Open"), '\u{E8DA}'), Self::item(1, t!("Yeniden adlandır", "Rename"), '\u{E8AC}'), Row::Sep, Self::item(2, t!("Klasörü dağıt", "Ungroup folder"), '\u{E7A7}')];
                match self.menu(rows) {
                    Some(0) => self.go(View::Folder(i)),
                    Some(1) => {
                        self.go(View::Folder(i));
                        self.rename = self.store.items.get(i).map(|x| x.name().to_string());
                    }
                    Some(2) => {
                        self.store.dissolve(i);
                        self.save();
                    }
                    _ => {}
                }
            }
            Some(Act::Tile(None, i)) => {
                let rows = vec![Self::item(0, t!("Aç", "Open"), '\u{E8A7}'), Self::item(1, t!("Yeni klasöre koy", "Put in new folder"), '\u{E8F4}'), Row::Sep, Self::item(2, t!("Sabitlemeyi kaldır", "Unpin"), '\u{E77A}')];
                match self.menu(rows) {
                    Some(0) => self.open_tile(None, i),
                    Some(1) => {
                        if let Some(Item::App(t)) = self.store.items.get(i).cloned() {
                            self.store.items[i] = Item::Folder { name: t!("Yeni klasör", "New folder").into(), apps: vec![t] };
                            self.save();
                            self.go(View::Folder(i));
                            self.rename = Some(t!("Yeni klasör", "New folder").into());
                        }
                    }
                    Some(2) => {
                        self.store.remove(None, i);
                        self.save();
                    }
                    _ => {}
                }
            }
            Some(Act::Tile(Some(f), i)) => {
                let rows = vec![Self::item(0, t!("Aç", "Open"), '\u{E8A7}'), Self::item(1, t!("Klasörden çıkar", "Remove from folder"), '\u{E8DE}'), Row::Sep, Self::item(2, t!("Sabitlemeyi kaldır", "Unpin"), '\u{E77A}')];
                match self.menu(rows) {
                    Some(0) => self.open_tile(Some(f), i),
                    Some(1) => {
                        self.store.move_out(f, i);
                        self.save();
                    }
                    Some(2) => {
                        self.store.remove(Some(f), i);
                        self.save();
                    }
                    _ => {}
                }
            }
            Some(Act::Scroll) if !matches!(self.view, View::Add(_)) => {
                let mut rows = vec![Self::item(0, t!("Uygulama ekle", "Add app"), '\u{E710}')];
                if self.view == View::Home {
                    rows.push(Self::item(1, t!("Yeni klasör", "New folder"), '\u{E8F4}'));
                }
                match self.menu(rows) {
                    Some(0) => self.act(Act::Add),
                    Some(1) => self.act(Act::NewFolder),
                    _ => {}
                }
            }
            _ => {}
        }
        self.invalidate();
    }

    pub(super) fn power_menu(&mut self) {
        let rows = vec![
            Self::item(0, t!("Kilitle", "Lock"), '\u{E72E}'),
            Self::item(1, t!("Oturumu kapat", "Sign out"), '\u{F3B1}'),
            Row::Sep,
            Self::item(2, t!("Uyku", "Sleep"), '\u{E708}'),
            Self::item(3, t!("Yeniden başlat", "Restart"), '\u{E777}'),
            Self::item(4, t!("Kapat", "Shut down"), '\u{E7E8}'),
        ];
        let p = match self.menu(rows) {
            Some(0) => Power::Lock,
            Some(1) => Power::SignOut,
            Some(2) => Power::Sleep,
            Some(3) => Power::Restart,
            Some(4) => Power::Shutdown,
            _ => return,
        };
        self.hide();
        system::power(p);
    }
}
