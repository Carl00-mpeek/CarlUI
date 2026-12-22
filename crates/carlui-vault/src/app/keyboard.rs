//! Klavye: Tab ile dolaşılan kutular, odaktaki metin kutusu ve yazılan
//! karakterlerin işlenmesi.

use super::*;

impl App {
    /// Bu görünümde Tab ile dolaşılan kutular.
    pub(super) fn order(&self) -> Vec<Focus> {
        match &self.view {
            View::Setup | View::NewPassword => vec![Focus::Form(0), Focus::Form(1)],
            View::Locked | View::Recover => vec![Focus::Form(0)],
            View::Security => vec![Focus::Form(2), Focus::Form(0), Focus::Form(1), Focus::Form(4), Focus::Form(5), Focus::Form(3)],
            View::Restore => vec![Focus::Form(3)],
            View::List => vec![Focus::Search],
            View::Edit(e) => std::iter::once(Focus::Name).chain((0..e.fields.len()).map(Focus::Value)).collect(),
            View::ShowRecovery { .. } | View::ShowBackupPassword { .. } | View::Import(_) => vec![],
        }
    }

    pub fn textbox(&mut self, f: Focus) -> Option<&mut TextBox> {
        match (f, &mut self.view) {
            (Focus::Form(i), _) => self.form.get_mut(i),
            (Focus::Search, _) => Some(&mut self.search),
            (Focus::Name, View::Edit(e)) => Some(&mut e.name),
            (Focus::Label(i), View::Edit(e)) => e.fields.get_mut(i).map(|f| &mut f.label),
            (Focus::Value(i), View::Edit(e)) => e.fields.get_mut(i).map(|f| &mut f.value),
            _ => None,
        }
    }

    /// Odaktaki kutunun yazısı Ctrl+A ile seçili mi?
    pub fn text_selected(&mut self) -> bool {
        self.focus.and_then(|f| self.textbox(f)).is_some_and(|tb| tb.all.on())
    }

    /// Fareyle basmak seçimi bırakır.
    pub fn drop_selection(&mut self) {
        if let Some(tb) = self.focus.and_then(|f| self.textbox(f)) {
            tb.all.clear();
        }
    }

    /// Klavyeden gelen karakter (WM_CHAR).
    pub fn char(&mut self, c: u32) -> bool {
        self.caret_since = Instant::now();
        // Ctrl+L: kilitle.
        if c == 0x0C && self.is_open() {
            self.lock(t!("Ctrl+L", "Ctrl+L"));
            return true;
        }
        // Passkey onay kartı açıkken: Enter onaylar (girişte ilk passkey), Esc tarayıcıya bırakır.
        if self.passkey.is_some() && self.is_open() && (c == 0x0D || c == 0x1B) {
            self.act(if c == 0x0D { Act::PasskeyApprove(0) } else { Act::PasskeyDecline });
            return true;
        }
        let Some(f) = self.focus else {
            if c == 0x1B && matches!(self.view, View::Edit(_)) {
                self.act(Act::Cancel);
            }
            if c == 0x1B && self.app.is_some() && matches!(self.view, View::List) {
                self.act(Act::AppCancel);
            }
            return c == 0x1B;
        };
        let hwnd = self.hwnd;
        let Some(tb) = self.textbox(f) else { return false };
        match tb.char(hwnd, c) {
            TKey::Changed => {
                if f == Focus::Search {
                    self.scroll = 0.0;
                }
                if !matches!(self.view, View::Edit(_)) {
                    self.error = None;
                }
            }
            TKey::Next => self.next_focus(),
            TKey::Submit => match &self.view {
                View::Setup => self.act(Act::Create),
                View::Locked => self.act(Act::Unlock),
                View::Recover => self.act(Act::Recover),
                View::NewPassword => self.act(Act::SetPassword),
                View::Security if matches!(f, Focus::Form(1)) => self.act(Act::ChangePassword),
                View::Security if matches!(f, Focus::Form(3)) => self.act(Act::Export),
                View::Security if matches!(f, Focus::Form(5)) => self.act(Act::MailConnect),
                View::Restore => self.act(Act::Restore),
                View::Edit(_) if crate::ui::ctrl_down() => self.act(Act::Save),
                _ => self.next_focus(),
            },
            TKey::Cancel => match &self.view {
                View::Edit(_) => self.act(Act::Cancel),
                View::Recover => self.act(Act::BackToLock),
                View::Restore => self.act(Act::Cancel),
                View::List if f == Focus::Search => {
                    self.search.clear();
                    self.focus = None;
                }
                _ => self.focus = None,
            },
            TKey::None => return false,
        }
        true
    }

    pub(super) fn next_focus(&mut self) {
        let order = self.order();
        if order.is_empty() {
            return;
        }
        let i = self.focus.and_then(|f| order.iter().position(|o| *o == f)).map(|i| (i + 1) % order.len()).unwrap_or(0);
        self.focus = Some(order[i]);
    }
}
