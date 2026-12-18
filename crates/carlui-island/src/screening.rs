//! Öndeki pencere, tam ekran ve monitör takibi.

use super::*;

impl App {
    pub(super) fn check_foreground(&mut self) {
        unsafe {
            let fg = GetForegroundWindow();
            let class = carlui_core::win::class_name(fg);
            let desktop = fg.is_invalid() || matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd");
            let mut covered = false;
            if !desktop && !fg.is_invalid() && IsZoomed(fg).as_bool() {
                let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
                let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                covered = GetMonitorInfoW(mon, &mut info).as_bool() && info.rcMonitor == self.mon;
            }
            // Maksimize takibi için yalnızca öndeki uygulamanın konum olaylarını dinle.
            if self.cfg.island.hide_over_maximized {
                let mut pid = 0;
                GetWindowThreadProcessId(fg, Some(&mut pid));
                if pid != self.loc_pid {
                    if !self.loc_hook.is_invalid() {
                        let _ = UnhookWinEvent(self.loc_hook);
                    }
                    self.loc_hook = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(win_event), pid, 0, WINEVENT_OUTOFCONTEXT);
                    self.loc_pid = pid;
                }
            } else if !self.loc_hook.is_invalid() {
                let _ = UnhookWinEvent(self.loc_hook);
                self.loc_hook = HWINEVENTHOOK::default();
                self.loc_pid = 0;
            }
            if desktop != self.desktop_fg || covered != self.covered {
                self.desktop_fg = desktop;
                self.covered = covered;
                self.refresh(false);
            }
        }
    }

    /// Tam ekran bu monitörde başladı: ada gizlenir ve arkada hiçbir şey
    /// dönmez (söz yoklaması, süre sayacı, ekolayzır ölçümü, kare efektleri).
    pub(super) fn sleep_for_fullscreen(&mut self) {
        let hwnd = self.island.hwnd;
        unsafe {
            let _ = KillTimer(hwnd, TIMER_RESUME);
            let _ = KillTimer(hwnd, TIMER_TICK);
        }
        self.island.lyric_stop();
        meter::want(None);
    }

    /// Tam ekrandan çıkıldı, bekleme bitti: konum, medya, sözler ve görünüm
    /// baştan eşitlenip ada geri gelir.
    pub(super) fn wake_from_fullscreen(&mut self) {
        unsafe {
            let _ = KillTimer(self.island.hwnd, TIMER_RESUME);
        }
        if !self.fullscreen {
            return;
        }
        self.fullscreen = false;
        // Oyun çözünürlüğü değiştirdiyse pencere eski ölçüde kalmasın.
        if self.osd.is_none() {
            self.place_window();
        }
        self.check_foreground();
        // Medya durumu oyunda da izlendi (`on_media`); yalnızca ölçüm durmuştu.
        // Kart her durumda yeniden kurulur: sözler yeni alanla, şarkıyla eşit.
        meter::want(self.media.as_ref().filter(|m| m.playing).map(|m| m.app.clone()));
        self.set_hotkey();
        self.refresh(true);
        if !self.missed.is_empty() {
            unsafe {
                SetTimer(self.island.hwnd, TIMER_MISSED, 1200, None);
            }
        }
    }

    pub(super) fn place_window(&mut self) {
        self.move_to(pick_monitor(&self.cfg));
    }

    /// Ada gösterge için başka monitöre taşındıysa yerine döner.
    pub(super) fn restore_monitor(&mut self) {
        if self.mon != pick_monitor(&self.cfg) {
            self.place_window();
        }
    }

    pub(super) fn move_to(&mut self, mon: RECT) {
        self.mon = mon;
        let (w, h) = self.island.window_size();
        let x = self.mon.left + ((self.mon.right - self.mon.left) - w) / 2;
        unsafe {
            let _ = SetWindowPos(self.island.hwnd, HWND_TOPMOST, x, self.mon.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}
