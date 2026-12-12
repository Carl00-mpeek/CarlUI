//! Uygulamanın dış olaylara tepkisi: ayar değişikliği, durum dökümü, veriyolu
//! olayları ve medya komutları.

use super::*;

impl App {
    pub(super) fn apply_config(&mut self, cfg: Config) {
        island::set_date_format(&cfg.clock);
        let theme = Theme::from_config(&cfg.theme);
        self.island.apply_theme(&theme);
        self.pop.apply_theme(&theme);
        self.island.set_style(cfg.island.style, cfg.island.top_margin);
        self.island.set_note_scene(island::scene_from(&cfg));
        let monitor_changed = cfg.general.top_monitor != self.cfg.general.top_monitor;
        let banners = cfg.notify.enabled && cfg.notify.hide_windows_banners;
        if banners != (self.cfg.notify.enabled && self.cfg.notify.hide_windows_banners) {
            notify::set_hide_banners(banners);
        }
        let mute = cfg.notify.enabled && cfg.notify.sound != NotifySound::Windows;
        if mute != (self.cfg.notify.enabled && self.cfg.notify.sound != NotifySound::Windows) {
            banners::sync_sound(mute);
        }
        self.cfg = cfg;
        if monitor_changed {
            self.place_window();
        }
        if !self.cfg.launcher.enabled {
            self.close_search(false);
        }
        if !self.cfg.clipboard.enabled {
            self.close_clip(false);
        }
        if let Ok(mut st) = self.clip.store.lock() {
            st.max_items = self.cfg.clipboard.max_items.max(10);
        }
        clipping::apply_cfg(&self.cfg.clipboard);
        bridge::ENABLED.store(self.cfg.launcher.download_manager, Ordering::Relaxed);
        bridge::VAULT_FILL.store(self.cfg.vault.browser_fill, Ordering::Relaxed);
        appfill::ENABLED.store(self.cfg.vault.app_fill, Ordering::Relaxed);
        self.shots.set_combo(&self.cfg);
        self.set_hotkey();
        self.check_foreground();
        self.refresh(true);
    }

    pub(super) fn dump(&self) {
        let left = self.mon.left + ((self.mon.right - self.mon.left) - self.island.win_w as i32) / 2;
        let r = self.island.pill_rect();
        let pop_pill = {
            let r = self.pop.pill_rect();
            let mut w = RECT::default();
            let _ = unsafe { GetWindowRect(self.pop.hwnd, &mut w) };
            serde_json::json!({"l": w.left + r.left, "t": w.top + r.top, "r": w.left + r.right, "b": w.top + r.bottom})
        };
        let state = serde_json::json!({
            "view": format!("{:?}", self.island.view),
            "pill": { "l": left + r.left, "t": self.mon.top + r.top, "r": left + r.right, "b": self.mon.top + r.bottom },
            "slid_up": self.island.slid_up,
            "covered": self.covered,
            "desktop": self.desktop_fg,
            "clock_mode": format!("{:?}", self.cfg.clock.mode),
            "timer": self.clock.pill(),
            "ringing": self.clock.ringing(),
            "download": dlman::pill(&self.cfg.download),
            "peek": self.peek,
            "fullscreen": self.fullscreen,
            "game": self.game,
            "memory_mb": (carlui_core::power::working_set_mb() * 10.0).round() / 10.0,
            "missed": self.missed.len(),
            "hub": self.hub.level,
            "kept": self.hub.notes.iter().map(|n| serde_json::json!({"title": n.title, "app": n.app, "shot": n.shot, "at": n.at})).collect::<Vec<_>>(),
            "shots": self.shots.debug(),
            "expanded": self.expanded,
            "note": self.note.as_ref().map(|n| format!("{} — {}", n.title, n.body)),
            "pending": self.pending.len(),
            "media": self.media.as_ref().map(|m| serde_json::json!({
                "app": m.app, "title": m.title, "artist": m.artist, "playing": m.playing,
                "pos": m.position(), "end": m.end, "art": m.art.as_ref().map(|a| a.len()),
                "can_seek": m.can_seek,
            })),
            "app_volume": audio::get(&self.vols),
            "vol_sessions": self.vols.len(),
            "search": self.spot.debug(),
            "foreground_is_island": unsafe { GetForegroundWindow() } == self.island.hwnd,
            "hotkey": self.hotkey_on,
            "clip": self.clip.debug(),
            "clip_items": self.clip.store.lock().map(|s| s.items.len()).unwrap_or(0),
            "clip_top": self.clip.store.lock().ok().and_then(|s| s.items.first().map(|c| serde_json::json!({"kind": format!("{:?}", c.kind), "text": c.text.chars().take(80).collect::<String>(), "w": c.w, "h": c.h, "pinned": c.pinned}))),
            "preview": self.pop.preview_debug(),
            "viewer": self.viewer.debug(),
            "pop_view": format!("{:?}", self.pop.view),
            "pop_pill": pop_pill,
            "foreground_is_pop": unsafe { GetForegroundWindow() } == self.pop.hwnd,
            "clip_hotkey": self.clip_hotkey_on,
            "game": self.game,
            "editor_open": editor::is_open(),
        });
        let path = paths::log_dir().join("..").join("island-state.json");
        let _ = std::fs::write(path, serde_json::to_vec_pretty(&state).unwrap_or_default());
    }

    pub(super) fn handle_event(&mut self, ev: Event) {
        match ev {
            Event::Shutdown => unsafe {
                let _ = DestroyWindow(self.island.hwnd);
            },
            Event::Fullscreen { active, exclusive, monitor } => {
                self.exclusive = active && exclusive;
                self.game_monitor = if self.exclusive { monitor.clone() } else { String::new() };
                if !self.exclusive && self.osd.is_none() {
                    self.restore_monitor();
                }
                // Alarm çalarken oyun açıldı: kart oyunun ekranından çekilsin.
                if self.exclusive && self.clock.ringing() {
                    self.ring_changed();
                }
                // Başka monitördeki tam ekran video adayı gizlemesin (Windows görev
                // çubuğu gibi); özel tam ekran oyun ise her yerde oyun modudur.
                let active = active && (exclusive || carlui_core::win::fullscreen_here(self.island.hwnd, &monitor));
                // Kısayollar oyunda her zaman kalkar (gizleme ayarından bağımsız):
                // Ctrl+Space gibi bir kısayol kayıtlıyken Windows tuşu oyuna vermez.
                // Tarayıcı/oynatıcıdaki tam ekran video oyun sayılmaz: arama açık kalır.
                let game = active && (exclusive || !searching::game_free_front());
                if self.game != game {
                    self.game = game;
                    self.set_hotkey();
                }
                if self.cfg.game.hide_on_fullscreen || !active {
                    if game {
                        self.close_search(false);
                        self.close_clip(false);
                    }
                    let was = std::mem::replace(&mut self.fullscreen, active);
                    if active {
                        // Sırada bekleyen bildirimler de oyun sonrasına kalsın.
                        if self.cfg.game.hold_notes {
                            self.missed.extend(self.pending.drain(..));
                        }
                        self.pending.clear();
                        self.note = None;
                        self.expanded = false;
                        self.timer_open = false;
                        self.date = false;
                    } else if was && !self.missed.is_empty() {
                        unsafe {
                            SetTimer(self.island.hwnd, TIMER_MISSED, 1200, None);
                        }
                    }
                    self.set_hotkey();
                    self.refresh(false);
                }
            }
            Event::ShowDesktop | Event::ExplorerRestarted => unsafe {
                let _ = SetWindowPos(self.island.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            },
            Event::Custom { name, data } => {
                let g = |k: &str| data.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
                match name.as_str() {
                    // Eski tip tepsi balonları (Windows'un kendi bildirimi yoksa).
                    "tray-balloon" | "island-note" => {
                        let body = if name == "island-note" { g("body") } else { g("text") };
                        // Tıklanınca açılacak dosya: yalnızca CarlUI'nin günlük klasöründen
                        // (çökme raporu); başka bir yol kabul edilmez.
                        let file = Some(g("file")).filter(|f| name == "island-note" && !f.is_empty() && !f.contains("..") && std::path::Path::new(f).starts_with(carlui_core::paths::log_dir()));
                        self.push_note(Note { app: g("app"), aumid: g("aumid"), title: g("title"), body, file, ..Default::default() });
                    }
                    "island-dump" => self.dump(),
                    "assist" => self.assist_event(&data),
                    // {"secs": 300, "label": "çay"} · secs 0 = kronometre · {"stop": true}
                    "timer" => {
                        let secs = data.get("secs").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                        let label = data.get("label").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let cmd = if data.get("stop").is_some() {
                            timing::Cmd::Stop
                        } else if secs == 0 {
                            timing::Cmd::Stopwatch
                        } else {
                            timing::Cmd::Start(secs, label)
                        };
                        self.timer_cmd(cmd);
                    }
                    // {"url": "https://…"} · {"cancel": true}
                    "download" => {
                        if data.get("cancel").is_some() {
                            self.dl_cancel();
                        } else if !g("url").is_empty() {
                            self.dl_start(g("url"));
                        }
                    }
                    // İndirmeler uygulamasının komutları.
                    carlui_dl::cmd::EVENT => self.dl_command(&data),
                    carlui_core::sched::EVENT => {
                        if let Ok(c) = serde_json::from_value::<carlui_core::sched::Cmd>(data.clone()) {
                            self.clock_cmd(c);
                        }
                    }
                    n if n.starts_with("search-") => self.search_event(n, &data),
                    n if n.starts_with("clip-") => self.clip_event(n, &data),
                    n if n.starts_with("hub-") => self.hub_event(n, &data),
                    n if n.starts_with("shot-") => self.shot_event(n, &data),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn command(&mut self, cmd: Cmd) {
        if let Some(m) = &self.media {
            media::command(m, cmd);
        }
    }
}
