//! Dock'un gizlenmesi: tam ekran, akıllı gizleme ve otomatik gizleme.

use super::*;

impl App {
    /// Tam ekran (kenarlıksız oyun/video) sürerken dock'u gizle; kullanılıyorsa ertele.
    pub(super) fn hide_for_fullscreen(&mut self) {
        if !self.fullscreen {
            return;
        }
        if self.dock_busy() {
            unsafe {
                SetTimer(self.hwnd, TIMER_FS_HIDE, FS_HIDE_RECHECK_MS, None);
            }
            return;
        }
        self.popup.hide();
        self.dock.set_suppressed(true);
    }

    /// Tam ekrandan çıkıştan hemen sonra (FS_RESUME_MS): dock'u geri getir, kancaları aç,
    /// ekran değiştiyse yeniden kur, canlı sahneyi sürdür.
    pub(super) fn wake_from_fullscreen(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_FS_RESUME);
            let _ = KillTimer(self.hwnd, TIMER_FS_HIDE);
        }
        if !self.fullscreen {
            return;
        }
        info!("tam ekran bitti: dock uyanıyor");
        self.fullscreen = false;
        input::set_fullscreen(false);
        self.watch_locations();
        // Tam ekranda kaçan pencere değişiklikleri alınsın (örtüşme denetimi de buna bakar).
        self.refresh_windows();
        if self.dock.behavior() == DockBehavior::Intellihide && !self.dock.mouse_inside && self.dock.overlapped(&self.tracker) {
            // Tam ekrandan büyütülmüş pencereye dönüş: dock bir an belirip kaybolmasın.
            self.dock.park();
        }
        self.dock.set_suppressed(false);
        // Oyun pencere sırasını değiştirmiş olabilir: dock yeniden en üste.
        self.dock.reassert();
        if self.display_dirty {
            unsafe {
                SetTimer(self.hwnd, TIMER_DISPLAY, DISPLAY_SETTLE_MS, None);
            }
        }
        self.intellihide_check();
    }

    /// Elde kar topu var: dock gizlenmesin.
    pub(super) fn snow_held(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.snow_held())
    }

    /// `mouse_inside` WM_MOUSELEAVE ile söner; o mesaj kaybolursa (modal menü,
    /// fare yakalama, pencere gizlenip açılması) bayrak açık kalır ve dock bir
    /// daha gizlenmez. İmleç gerçekte dışarıdaysa bayrağı ve hover'ı söndür.
    pub(super) fn clear_stale_inside(&mut self) {
        let trace = std::env::var_os("CARLUI_TRACE").is_some();
        if self.dock.mouse_inside && !self.dock.is_interacting() && !self.dock.cursor_in_region() {
            if trace {
                info!("dock: eski kalmış mouse_inside temizlendi");
            }
            self.dock.mouse_leave();
            self.update_hover();
        }
        if self.popup.mouse_inside && !dock::cursor_in_window(self.popup.hwnd) {
            if trace {
                info!("önizleme: eski kalmış mouse_inside temizlendi");
            }
            self.popup.mouse_leave();
        }
        if let Some(b) = self.battery.as_mut().filter(|b| b.mouse_inside && !dock::cursor_in_window(b.hwnd)) {
            if trace {
                info!("pil: eski kalmış mouse_inside temizlendi");
            }
            b.leave();
        }
    }

    pub(super) fn intellihide_check(&mut self) {
        self.clear_stale_inside();
        // Tray paneli açıkken dock yerinde kalır (panel dock'a bağlı açılır).
        if self.dock.behavior() != DockBehavior::Intellihide || self.dock.mouse_inside || self.dock.menu_open || self.tray_open || self.start_open || self.snow_held() {
            return;
        }
        let covered = self.dock.overlapped(&self.tracker);
        // Kenardan çağrılmış dock, imleç ona doğru giderken gizlenmesin: tarayıcı
        // başlık/konum değiştirdikçe bu denetim sık çalışır, dock gelip giderdi.
        if covered && !self.dock.slid_away && self.dock.cursor_near() {
            self.arm_autohide(500);
            return;
        }
        if covered && !self.popup.mouse_inside {
            self.popup.hide();
        }
        self.dock.slide(covered);
    }

    pub(super) fn arm_autohide(&self, ms: u32) {
        if self.dock.behavior() != DockBehavior::AlwaysVisible {
            unsafe {
                SetTimer(self.hwnd, dock::TIMER_AUTOHIDE, ms, None);
            }
        }
    }

    pub(super) fn autohide_tick(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, dock::TIMER_AUTOHIDE);
        }
        self.clear_stale_inside();
        if self.dock.mouse_inside || self.popup.mouse_inside || self.battery.as_ref().is_some_and(|b| b.mouse_inside) || self.dock.menu_open || self.tray_open || self.start_open || self.snow_held() {
            return;
        }
        if cfg!(debug_assertions) || std::env::var_os("CARLUI_TRACE").is_some() {
            info!("otomatik gizleme zamanlayıcısı (dock_in={}, pop_in={})", self.dock.mouse_inside, self.popup.mouse_inside);
        }
        match self.dock.behavior() {
            DockBehavior::AutoHide if self.dock.cursor_near() => self.arm_autohide(500),
            DockBehavior::AutoHide => {
                self.popup.hide();
                self.dock.slide(true);
            }
            DockBehavior::Intellihide => self.intellihide_check(),
            DockBehavior::AlwaysVisible => {}
        }
    }
}
