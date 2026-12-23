//! Adaya tıklamalar: saat, bildirim, medya paneli düğmeleri, ses kaydırıcıları
//! ve diğer görünümlerdeki dokunmalar.

use super::*;

impl App {
    pub(super) fn mouse_up(&mut self, x: i32, y: i32) {
        let pressed = std::mem::replace(&mut self.pressed, Hit::None);
        if pressed == Hit::Pill {
            self.island.press(false);
        }
        if matches!(pressed, Hit::Shuffle | Hit::Repeat | Hit::Like | Hit::Play | Hit::Prev | Hit::Next) {
            self.island.press_extra(pressed, false);
        }
        if let Some((x0, y0)) = self.swipe.take() {
            unsafe {
                let _ = ReleaseCapture();
            }
            let (dx, dy) = (x - x0, y - y0);
            let min = (24 * unsafe { GetDpiForWindow(self.island.hwnd) } as i32 / 96).max(16);
            let moved = dx.abs().max(dy.abs());
            if moved >= min {
                // Sağa ya da aşağı: sonraki kaynak; sola ya da yukarı: önceki.
                let dir = if dx.abs() >= dy.abs() { dx.signum() } else { dy.signum() };
                if media::sources().0 >= 2 {
                    // Kart çekildiği eksende gider; yeni kart aynı taraftan gelir.
                    let axis = if dx.abs() >= dy.abs() { (dir as f32, 0.0) } else { (0.0, dir as f32) };
                    self.island.swipe_out(axis);
                    media::cycle(dir);
                } else {
                    // Tek kaynak: kart esneyip yerine döner.
                    self.island.swipe_back();
                }
                return;
            }
            if moved > 0 {
                self.island.swipe_back();
            }
        }
        if self.dragging != Hit::None {
            let which = std::mem::replace(&mut self.dragging, Hit::None);
            unsafe {
                let _ = ReleaseCapture();
            }
            if which == Hit::Volume {
                if let Some(v) = self.island.drag_bar(Hit::Volume, x) {
                    self.set_app_volume(v, true);
                }
            }
            if which == Hit::Seek {
                if let (Some(v), Some(m)) = (self.island.drag_bar(Hit::Seek, x), self.media.as_mut()) {
                    let target = v as f64 * m.end;
                    m.pos = target;
                    m.at = Some(Instant::now());
                    media::command(m, Cmd::Seek(target));
                    let snap = m.clone();
                    self.island.run_progress(&snap);
                    self.island.tick_elapsed(&self.gfx, &snap);
                }
            }
            return;
        }
        let h = self.island.hit(x, y);
        if h != pressed || h == Hit::None {
            return;
        }
        let view = self.island.view;
        match view {
            View::Note => {
                // Ekran görüntüsü: ilk tıklama düğmeleri açar; bildirim yalnızca Sil ile silinir.
                if let Some(path) = self.note.as_ref().and_then(|n| n.shot.clone()) {
                    let Hit::BannerAct(act) = h else {
                        if !self.note_open {
                            self.note_open = true;
                            self.refresh(true);
                        }
                        return;
                    };
                    let Some(n) = self.note.take() else { return };
                    match act {
                        0 => {
                            shots::open(&path);
                            self.archive(n);
                        }
                        1 => {
                            self.shot_edit(&path);
                            self.archive(n);
                        }
                        _ => self.delete_shot(&path, n.clip_id.as_deref()),
                    }
                    self.show_next_note();
                    return;
                }
                if let Some(n) = self.note.take() {
                    if n.update.is_some() && h == Hit::BannerAct(1) {
                        // Sonra: adada saklanır, oradan tıklayınca da güncellenir.
                        self.archive(n);
                    } else if let Some(r) = &n.update {
                        update::apply(self.island.hwnd.0 as isize, WM_APP_NOTE, self.notes_in.clone(), r.clone());
                    } else {
                        if let Some(p) = &n.settings {
                            crate::sensorwatch::open_settings(p);
                        } else if let Some(f) = &n.file {
                            dlman::open(f);
                        } else if !activate::open_app(&n.aumid) && !n.app.is_empty() {
                            activate::open_app(&n.app);
                        }
                        // Açılan bildirim kaybolmasın, adada saklansın.
                        self.archive(n);
                    }
                }
                self.show_next_note();
            }
            View::Offer => {
                match h {
                    Hit::OfferBtn(b) => self.offer_choice(b),
                    Hit::OfferGear => self.offer_gear(),
                    Hit::OfferFold => {
                        self.offer_folded = true;
                        self.refresh(false);
                    }
                    _ => {}
                }
            }
            View::Alarm => {
                if let Hit::AlarmBtn(b) = h {
                    self.ring_stop(b == 0);
                }
            }
            View::Clock | View::Media if h == Hit::TimerBadge => {
                self.timer_open = true;
                self.refresh(false);
            }
            View::Timer => match h {
                Hit::TimerBtn(w, 0) => self.clock_cmd(carlui_core::sched::Cmd::Toggle(w)),
                Hit::TimerBtn(w, _) => self.clock_cmd(carlui_core::sched::Cmd::Reset(w)),
                _ => {
                    self.timer_open = false;
                    if !self.hub_click() {
                        self.refresh(false);
                    }
                }
            },
            View::Clock | View::Media if h == Hit::DlBadge => {
                // Küçülmüş kart varsa önce o açılır; yoksa indirme paneli.
                if self.offer_waiting() {
                    self.offer_unfold();
                } else {
                    self.dl_open = true;
                }
                self.refresh(false);
            }
            View::Download => match h {
                Hit::DlToggle(_) | Hit::DlCancel(_) => self.hub_hit(h),
                _ => {
                    self.dl_open = false;
                    self.refresh(false);
                }
            },
            View::Clock if self.hub_click() => {}
            View::Osd if h == Hit::Play => self.play_pause(),
            View::Osd if matches!(h, Hit::Prev | Hit::Next) => self.skip(h),
            View::Media | View::Osd if self.hub_click() => {}
            View::Hub => match h {
                Hit::HubClear | Hit::NoteRow(_) | Hit::NoteDel(_) | Hit::NoteExpand(_) | Hit::NoteAct(..) | Hit::GroupToggle(_) | Hit::GroupClear(_) | Hit::DlToggle(_) | Hit::DlCancel(_) => self.hub_hit(h),
                Hit::Prev => self.skip(Hit::Prev),
                Hit::Next => self.skip(Hit::Next),
                Hit::Play => self.play_pause(),
                Hit::Shuffle | Hit::Repeat => self.toggle_extra(h == Hit::Shuffle),
                Hit::Like => self.toggle_like(),
                Hit::Source => {
                    if let Some(m) = &self.media {
                        activate::open_app(&m.app);
                    }
                }
                _ => self.hub_close(),
            },
            View::Clock if island::date_hidden() => {}
            View::Clock => {
                self.date = true;
                unsafe {
                    SetTimer(self.island.hwnd, TIMER_DATE, 4000, None);
                }
                self.refresh(false);
            }
            View::Date => {
                self.date = false;
                self.refresh(false);
            }
            View::Media | View::Osd => {
                self.expanded = self.media_active();
                self.vols.clear();
                self.refresh(false);
            }
            View::MediaFull => match h {
                Hit::Prev => self.skip(Hit::Prev),
                Hit::Next => self.skip(Hit::Next),
                Hit::Play => self.play_pause(),
                Hit::Shuffle | Hit::Repeat => self.toggle_extra(h == Hit::Shuffle),
                Hit::Like => self.toggle_like(),
                Hit::Source => {
                    if let Some(m) = &self.media {
                        activate::open_app(&m.app);
                    }
                }
                _ => {
                    self.expanded = false;
                    self.refresh(false);
                }
            },
            View::Search if self.spot.listen.is_some() => self.listen_click(h),
            View::Search => {
                if let Hit::Row(i) | Hit::Tile(i) | Hit::Chip(i) = h {
                    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                    let o = self.spot.activate(&self.cfg, i, ctrl, shift);
                    self.spot_outcome(o);
                }
            }
            View::Hidden | View::Clip => {}
        }
    }
}
