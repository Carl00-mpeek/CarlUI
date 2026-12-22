//! Kullanıcı eylemlerinin (`Act`) işlenmesi: düğmeler, liste, düzenleyici,
//! kilit, ayarlar ve diğer görünümlerdeki tüm tıklamalar.

use super::*;

impl App {
    pub fn act(&mut self, a: Act) {
        if !matches!(a, Act::Delete) {
            if let View::Edit(e) = &mut self.view {
                e.confirm_delete = false;
            }
        }
        if !matches!(a, Act::RemoveRecovery) {
            self.confirm_remove_recovery = false;
        }
        if !matches!(a, Act::MailRemove(_)) {
            self.confirm_mail_remove = None;
        }
        match a {
            Act::Focus(f) => self.focus = Some(f),
            Act::Scroll => {}
            Act::ToggleRecovery => self.want_recovery ^= true,
            Act::Create => {
                if let Err(e) = check_new(self.form[0].as_str(), self.form[1].as_str()) {
                    self.error = Some(e);
                    return;
                }
                let made = KdfParams::new().and_then(|k| Vault::create(&self.dir, self.form[0].as_str(), k));
                match made {
                    Ok(mut v) => {
                        info!("yeni kasa oluşturuldu");
                        self.clear_forms();
                        let key = if self.want_recovery { v.new_recovery().ok() } else { None };
                        self.vault = Some(v);
                        match key {
                            Some(key) => self.go(View::ShowRecovery { key, security: false }),
                            None => self.go(View::List),
                        }
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            Act::Unlock => {
                if self.wait_left().is_some() {
                    return;
                }
                let Some(v) = self.vault.as_mut() else { return };
                match v.unlock(self.form[0].as_str()) {
                    Ok(()) => self.unlocked(),
                    Err(e) => {
                        self.form[0].clear();
                        self.fail(e);
                    }
                }
            }
            Act::HelloUnlock => self.hello_start(false),
            Act::HelloToggle => self.hello_toggle(),
            Act::LeakCheck => self.leak_start(),
            Act::MailConnect => self.mail_connect(),
            Act::MailCancel => self.mail_cancel(),
            Act::MailStep(i) => self.mail_open_step(i),
            Act::MailPickJson => self.mail_pick_json(),
            Act::MailAudience => self.mail_open_audience(),
            Act::MailRemove(email) => {
                if self.confirm_mail_remove.as_deref() == Some(email.as_str()) {
                    self.confirm_mail_remove = None;
                    self.mail_remove(&email);
                } else {
                    self.confirm_mail_remove = Some(email);
                }
            }
            Act::GoRecover => {
                self.clear_forms();
                self.go(View::Recover);
            }
            Act::BackToLock => {
                self.clear_forms();
                self.go(View::Locked);
            }
            Act::Recover => {
                if self.wait_left().is_some() {
                    return;
                }
                let Some(v) = self.vault.as_mut() else { return };
                match v.unlock_recovery(self.form[0].as_str()) {
                    Ok(()) => {
                        self.throttle.reset(&self.dir);
                        self.clear_forms();
                        info!("kasa kurtarma anahtarıyla açıldı");
                        self.go(View::NewPassword);
                    }
                    Err(e) => {
                        self.fail(e);
                        if self.error.is_some() {
                            self.error = Some(t!("Kurtarma anahtarı yanlış.", "Wrong recovery key.").into());
                        }
                    }
                }
            }
            Act::SetPassword => {
                if let Err(e) = check_new(self.form[0].as_str(), self.form[1].as_str()) {
                    self.error = Some(e);
                    return;
                }
                let r = self.vault.as_mut().map(|v| v.change_password(self.form[0].as_str()));
                match r {
                    Some(Ok(())) => {
                        self.clear_forms();
                        self.go(View::List);
                        self.toast(t!("Yeni parola kaydedildi", "New password saved"));
                    }
                    Some(Err(e)) => self.error = Some(e.to_string()),
                    None => {}
                }
            }
            Act::CopyRecovery => {
                if let View::ShowRecovery { key, .. } = &self.view {
                    let k = key.clone();
                    self.copy(&k, t!("Kurtarma anahtarı", "Recovery key"));
                }
            }
            Act::RecoveryDone => {
                let back = matches!(self.view, View::ShowRecovery { security: true, .. });
                self.clear_clipboard();
                self.go(if back { View::Security } else { View::List });
            }
            Act::Filter(c) => {
                // Soldaki kategoriler her sayfadan listeye döner. Düzenleyicide
                // kaydedilmemiş değişiklik varsa sessizce atılmaz.
                match &self.view {
                    View::List => {}
                    View::Edit(e) if e.dirty() => {
                        return self.toast(t!("Önce Kaydet ya da Vazgeç'e bas.", "Press Save or Cancel first."));
                    }
                    View::Security => {
                        self.clear_forms();
                        self.go(View::List);
                    }
                    _ => self.go(View::List),
                }
                self.filter = c;
                self.scroll = 0.0;
            }
            Act::Edit(id) => {
                let Some(v) = self.vault.as_ref() else { return };
                let Some(item) = v.items().iter().find(|i| i.id == id) else { return };
                match v.decrypt(&id) {
                    Ok(body) => {
                        let e = Editor::open(&id, &item.meta, &body);
                        self.go(View::Edit(Box::new(e)));
                    }
                    Err(e) => self.toast(e.to_string()),
                }
            }
            Act::New => {
                let c = self.filter.unwrap_or(Category::Password);
                self.go(View::Edit(Box::new(Editor::new(c))));
            }
            Act::Lock => self.lock(t!("elle", "manual")),
            Act::AppPick(id) => self.app_pick(&id),
            Act::AppCancel => self.app_cancel(),
            Act::Security => {
                self.clear_forms();
                self.go(View::Security);
            }
            Act::SetCategory(c) => {
                if let View::Edit(e) = &mut self.view {
                    if e.untouched() {
                        e.fields = Editor::fields_of(&c.template());
                    }
                    e.category = c;
                }
            }
            Act::Generate(i) => {
                if let View::Edit(e) = &mut self.view {
                    if let Some(f) = e.fields.get_mut(i) {
                        let pw = carlui_vault::gen::generate(Default::default());
                        f.value = TextBox::new(&pw, false);
                        f.shown = true;
                    }
                }
                self.toast(t!("Güçlü parola üretildi; Kaydet'e basmayı unutma.", "Strong password generated; remember to press Save."));
            }
            Act::Reveal(i) => {
                if let View::Edit(e) = &mut self.view {
                    if let Some(f) = e.fields.get_mut(i) {
                        f.shown ^= true;
                    }
                }
            }
            Act::Copy(i) => self.copy_field(i),
            Act::RemoveField(i) => {
                if let View::Edit(e) = &mut self.view {
                    if i < e.fields.len() {
                        e.fields.remove(i);
                        self.focus = None;
                    }
                }
            }
            Act::AddField(kind) => {
                if let View::Edit(e) = &mut self.view {
                    let label = match kind {
                        FieldKind::Totp => t!("2FA anahtarı", "2FA key"),
                        k if k.masked() => t!("Gizli alan", "Secret field"),
                        _ => t!("Alan", "Field"),
                    };
                    e.fields.push(EdField { label: TextBox::new(label, false), value: TextBox::new("", false), kind, shown: false });
                    self.focus = Some(Focus::Value(e.fields.len() - 1));
                }
            }
            Act::CopyPart(p) => self.copy_part(p),
            Act::CopyCode(id) => self.copy_code(&id),
            Act::PasskeyApprove(i) => self.passkey_approve(i),
            Act::PasskeyDecline => self.passkey_decline(),
            Act::RemovePasskey(i) => {
                if let View::Edit(e) = &mut self.view {
                    if i < e.passkeys.len() {
                        e.passkeys.remove(i);
                    }
                }
            }
            Act::Import => {
                self.import_error = None;
                self.pick_import();
            }
            Act::ImportConfirm => self.confirm_import(),
            Act::ExportKind(k) => {
                self.export_kind = k;
                self.export_error = None;
            }
            Act::ToggleExportGenerated => self.export_generated ^= true,
            Act::Export => self.export(),
            Act::Restore => self.restore(),
            Act::CopyBackupPassword => {
                if let View::ShowBackupPassword { password } = &self.view {
                    let pw = password.clone();
                    self.copy(&pw, t!("Yedek parolası", "Backup password"));
                }
            }
            Act::BackupPasswordDone => {
                self.clear_clipboard();
                self.go(View::Security);
            }
            Act::PickFile => self.pick_file(),
            Act::ExportFile => self.export_file(),
            Act::RemoveFile => {
                if let View::Edit(e) = &mut self.view {
                    e.new_file = None;
                    e.drop_file = e.file.is_some();
                }
            }
            Act::Save => self.save(),
            Act::Cancel if matches!(self.view, View::Restore) => {
                self.restore = None;
                self.go(View::Security);
            }
            Act::Cancel => self.go(View::List),
            Act::Delete => {
                let View::Edit(e) = &mut self.view else { return };
                let Some(id) = e.id.clone() else {
                    self.go(View::List);
                    return;
                };
                if !e.confirm_delete {
                    e.confirm_delete = true;
                    return;
                }
                match self.vault.as_mut().map(|v| v.delete(&id)) {
                    Some(Ok(())) => {
                        self.go(View::List);
                        self.toast(t!("Kayıt silindi", "Item deleted"));
                    }
                    Some(Err(e)) => self.error = Some(e.to_string()),
                    None => {}
                }
            }
            Act::ChangePassword => {
                let Some(v) = self.vault.as_ref() else { return };
                if self.wait_left().is_some() {
                    return;
                }
                if !v.verify_password(self.form[2].as_str()) {
                    self.form[2].clear();
                    self.fail(Error::WrongKey);
                    self.error = Some(t!("Mevcut parola yanlış.", "Current password is wrong.").into());
                    return;
                }
                if let Err(e) = check_new(self.form[0].as_str(), self.form[1].as_str()) {
                    self.error = Some(e);
                    return;
                }
                match self.vault.as_mut().map(|v| v.change_password(self.form[0].as_str())) {
                    Some(Ok(())) => {
                        self.throttle.reset(&self.dir);
                        self.clear_forms();
                        self.error = None;
                        self.toast(t!("Parola değiştirildi", "Password changed"));
                    }
                    Some(Err(e)) => self.error = Some(e.to_string()),
                    None => {}
                }
            }
            Act::NewRecovery => match self.vault.as_mut().map(|v| v.new_recovery()) {
                Some(Ok(key)) => self.go(View::ShowRecovery { key, security: true }),
                Some(Err(e)) => self.error = Some(e.to_string()),
                None => {}
            },
            Act::RemoveRecovery => {
                if !self.confirm_remove_recovery {
                    self.confirm_remove_recovery = true;
                    return;
                }
                self.confirm_remove_recovery = false;
                if let Some(Err(e)) = self.vault.as_mut().map(|v| v.remove_recovery()) {
                    self.error = Some(e.to_string());
                } else {
                    self.toast(t!("Kurtarma anahtarı kaldırıldı", "Recovery key removed"));
                }
            }
            Act::OpenSettings => {
                let exe = carlui_core::paths::sibling_exe("carlui-settings.exe");
                let _ = std::process::Command::new(exe).args(["--jump", "tools", t!("Boşta kalınca kilitle", "Lock when idle")]).spawn();
            }
        }
    }
}
