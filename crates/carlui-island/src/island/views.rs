//! Adanın görünümlerini kurar: saat, tarih, bildirim, medya paneli, ses ve
//! parlaklık göstergesi, indirme, dinleme ve diğer görünümlerin görsel ağacı.

use super::*;

impl Island {
    pub(super) fn build(&mut self, gfx: &Gfx, view: View, m: &Model) -> Result<(ContainerVisual, f32, f32)> {
        let s = self.s;
        let c = self.comp.CreateContainerVisual()?;
        let kids = c.Children()?;
        self.hits.clear();
        self.progress = None;
        self.volume = None;
        self.elapsed = None;
        self.shift_want = 0.0;
        let compact_h = (30.0 * s).round();
        let (_, _, time, date) = now_hm();
        let time = m.timer.clone().unwrap_or(time);
        let (w, h) = match view {
            View::Hidden => (80.0 * s, compact_h),
            View::Clock => {
                // İndirme hapı uzun olabilir (ad, boyut, hız, kalan süre).
                let (t, tw, th) = self.label(gfx, &time, 13.5, true, 560.0 * s, 0.95)?;
                let badge = if m.badge > 0 { Some(self.badge(gfx, &m.badge_apps, m.badge, compact_h)?) } else { None };
                let extra = badge.as_ref().map_or(0.0, |b| b.1 + 8.0 * s);
                let w = (tw + 40.0 * s + extra).max(84.0 * s).round();
                let tx = (w - tw - extra) / 2.0;
                Self::place(&t, tx, self.mid_top(&time, 13.5, true, 560.0 * s, th, compact_h))?;
                kids.InsertAtTop(&t)?;
                if m.timer.is_some() {
                    self.hits.push((Hit::TimerBadge, RECT { left: (tx - 10.0 * s) as i32, top: 0, right: (tx + tw + 4.0 * s) as i32, bottom: compact_h as i32 }));
                }
                if let Some((b, _)) = badge {
                    Self::place(&b, (tx + tw + 8.0 * s).round(), 0.0)?;
                    kids.InsertAtTop(&b)?;
                }
                // İndirme: hap sağa doğru uzar, saat yerinde kalır.
                match &m.dl {
                    Some(d) => {
                        let more = (dlview::CHIP_EXTRA * s).round();
                        self.dl_chip(gfx, &kids, w - 10.0 * s, compact_h, d)?;
                        self.shift_want = more / 2.0;
                        (w + more, compact_h)
                    }
                    None => (w, compact_h),
                }
            }
            View::Date => {
                let (d, dw, _) = self.label(gfx, &date, 13.0, false, 260.0 * s, 0.7)?;
                let (t, tw, th) = self.label(gfx, &time, 13.5, true, 200.0 * s, 0.95)?;
                let gap = 12.0 * s;
                let w = (dw + gap + tw + 40.0 * s).round();
                let x = (w - dw - gap - tw) / 2.0;
                let ty = self.mid_top(&time, 13.5, true, 200.0 * s, th, compact_h);
                Self::place(&d, x, ty + self.baseline_shift((&time, 13.5, true), (&date, 13.0, false)))?;
                Self::place(&t, x + dw + gap, ty)?;
                kids.InsertAtTop(&d)?;
                kids.InsertAtTop(&t)?;
                (w, compact_h)
            }
            View::Media => {
                let Some(snap) = m.media else { return self.build(gfx, View::Clock, m) };
                let (t, tw, th) = self.label(gfx, &time, 13.5, true, 200.0 * s, 0.95)?;
                let badge = if m.badge > 0 { Some(self.badge(gfx, &m.badge_apps, m.badge, compact_h)?) } else { None };
                // Logolar çoğaldıkça hap biraz uzar.
                let grow = badge.as_ref().map_or(0.0, |b| (b.1 - 18.0 * s).max(0.0) * 2.0);
                let w = ((tw + 130.0 * s).max(196.0 * s) + grow).round();
                let apx = (20.0 * s).round();
                let a = self.art_or_glyph(gfx, snap, apx, 6.0 * s)?;
                Self::place(&a, (6.0 * s).round(), ((compact_h - apx) / 2.0).round())?;
                kids.InsertAtTop(&a)?;
                Self::place(&t, (w - tw) / 2.0, self.mid_top(&time, 13.5, true, 200.0 * s, th, compact_h))?;
                kids.InsertAtTop(&t)?;
                if m.timer.is_some() {
                    self.hits.push((Hit::TimerBadge, RECT { left: ((w - tw) / 2.0 - 10.0 * s) as i32, top: 0, right: ((w + tw) / 2.0 + 4.0 * s) as i32, bottom: compact_h as i32 }));
                }
                if let Some((b, _)) = badge {
                    Self::place(&b, ((w + tw) / 2.0 + 8.0 * s).round(), 0.0)?;
                    kids.InsertAtTop(&b)?;
                }
                self.equalizer(&kids, w - 12.0 * s - 13.0 * s, ((compact_h - 13.0 * s) / 2.0).round(), snap.playing)?;
                // İndirme: ekolayzırın sağına simge; hap sağa doğru uzar.
                match &m.dl {
                    Some(d) => {
                        let more = (dlview::CHIP_EXTRA * s).round();
                        self.dl_chip(gfx, &kids, w - 4.0 * s, compact_h, d)?;
                        self.shift_want = more / 2.0;
                        (w + more, compact_h)
                    }
                    None => (w, compact_h),
                }
            }
            View::Osd => match (m.osd, m.media) {
                (Some(Osd::Volume { level, muted }), _) => {
                    let w = (250.0 * s).round();
                    let pad = (14.0 * s).round();
                    let g = self.text.glyph(gfx, if muted { '\u{E74F}' } else { '\u{E767}' }, (15.0 * s).round(), 0.9)?;
                    kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad, ((compact_h - g.height) / 2.0).round())?)?;
                    let text = if muted { t!("Sessiz", "Muted").to_string() } else { level.to_string() };
                    let (t, tw, th) = self.label(gfx, &text, 13.0, true, 56.0 * s, 0.95)?;
                    Self::place(&t, w - pad - tw, self.mid_top(&text, 13.0, true, 56.0 * s, th, compact_h))?;
                    kids.InsertAtTop(&t)?;
                    let bx = pad + 26.0 * s;
                    let value = if muted { 0.0 } else { level as f32 / 100.0 };
                    self.bar(&kids, bx, ((compact_h - 4.0 * s) / 2.0).round(), w - bx - pad - 62.0 * s, value, false)?;
                    (w, compact_h)
                }
                (Some(Osd::Track), Some(snap)) => {
                    let h = (56.0 * s).round();
                    let pad = (8.0 * s).round();
                    let apx = (40.0 * s).round();
                    let a = self.art_or_glyph(gfx, snap, apx, 9.0 * s)?;
                    Self::place(&a, pad, pad)?;
                    kids.InsertAtTop(&a)?;
                    let tx = pad + apx + 12.0 * s;
                    let tmax = 300.0 * s;
                    let (t, tw, th) = self.label(gfx, &snap.title, 13.5, true, tmax, 0.96)?;
                    let artist = if snap.artist.is_empty() { t!("Bilinmeyen sanatçı", "Unknown artist") } else { &snap.artist };
                    let (ar, aw, ah) = self.label(gfx, artist, 12.0, false, tmax, 0.62)?;
                    let y = ((h - th - ah - 2.0 * s) / 2.0).round();
                    Self::place(&t, tx, y)?;
                    Self::place(&ar, tx, y + th + 2.0 * s)?;
                    kids.InsertAtTop(&t)?;
                    kids.InsertAtTop(&ar)?;
                    ((tx + tw.max(aw) + 20.0 * s).max(200.0 * s).round(), h)
                }
                _ => return self.build(gfx, View::Clock, m),
            },
            View::MediaFull => {
                let Some(snap) = m.media else { return self.build(gfx, View::Clock, m) };
                let w = (380.0 * s).round();
                let pad = (16.0 * s).round();
                let apx = (60.0 * s).round();
                let a = self.art_or_glyph(gfx, snap, apx, 12.0 * s)?;
                Self::place(&a, pad, pad)?;
                kids.InsertAtTop(&a)?;
                let tx = pad + apx + 14.0 * s;
                let tmax = w - tx - pad - 26.0 * s;
                let (t, _, th) = self.label(gfx, &snap.title, 14.5, true, tmax, 0.96)?;
                Self::place(&t, tx, pad + 6.0 * s)?;
                kids.InsertAtTop(&t)?;
                let artist = if snap.artist.is_empty() { t!("Bilinmeyen sanatçı", "Unknown artist") } else { &snap.artist };
                let (ar, _, _) = self.label(gfx, artist, 12.5, false, tmax, 0.62)?;
                Self::place(&ar, tx, pad + 6.0 * s + th + 2.0 * s)?;
                kids.InsertAtTop(&ar)?;
                self.equalizer(&kids, w - pad - 13.0 * s, pad + 8.0 * s, snap.playing)?;
                self.hits.push((Hit::Source, RECT { left: pad as i32, top: pad as i32, right: (w - pad) as i32, bottom: (pad + apx) as i32 }));

                // İlerleme: geçen süre | çubuk | toplam süre
                let py = pad + apx + 16.0 * s;
                let lw = 42.0 * s;
                if snap.end > 0.0 {
                    let pos = snap.position();
                    let (el, ew, eh) = self.label(gfx, &fmt_time(pos), 11.0, false, lw, 0.6)?;
                    Self::place(&el, pad, py)?;
                    kids.InsertAtTop(&el)?;
                    let (tot, tw2, _) = self.label(gfx, &fmt_time(snap.end), 11.0, false, lw, 0.6)?;
                    Self::place(&tot, w - pad - tw2, py)?;
                    kids.InsertAtTop(&tot)?;
                    let bx = pad + lw;
                    let bw = w - 2.0 * pad - 2.0 * lw;
                    let by = (py + eh / 2.0 - 2.0 * s).round();
                    let b = self.bar(&kids, bx, by, bw, (pos / snap.end) as f32, false)?;
                    self.wave(gfx, &kids, &b, by, snap.playing)?;
                    if snap.can_seek {
                        self.hits.push((Hit::Seek, RECT { left: bx as i32, top: (by - 9.0 * s) as i32, right: (bx + bw) as i32, bottom: (by + 13.0 * s) as i32 }));
                    }
                    self.progress = Some(b);
                    self.elapsed = Some((el, ew));
                    self.prog_duration = snap.end;
                    self.run_progress(snap);
                }

                // Düğmeler
                let by = py + 20.0 * s;
                let bh = (40.0 * s).round();
                let cx = w / 2.0;
                let buttons = [
                    (Hit::Prev, '\u{E892}', 18.0, snap.can_prev, cx - 64.0 * s),
                    (Hit::Play, if snap.playing { '\u{E769}' } else { '\u{E768}' }, 24.0, true, cx),
                    (Hit::Next, '\u{E893}', 18.0, snap.can_next, cx + 64.0 * s),
                ];
                for (hit, glyph, size, enabled, bx) in buttons {
                    let g = self.text.glyph(gfx, glyph, (size * s).round(), if enabled { 0.95 } else { 0.3 })?;
                    let v = self.sprite(&g.surface, g.width, g.height, bx - g.width / 2.0, by + (bh - g.height) / 2.0)?;
                    kids.InsertAtTop(&v)?;
                    if enabled {
                        let hw = 24.0 * s;
                        self.hits.push((hit, RECT { left: (bx - hw) as i32, top: by as i32, right: (bx + hw) as i32, bottom: (by + bh) as i32 }));
                    }
                }

                // Uygulamanın kendi ses seviyesi
                let vy = by + bh + 4.0 * s;
                let vh = (28.0 * s).round();
                let mut h = vy + 6.0 * s;
                if let Some(vol) = m.app_volume {
                    let g = self.text.glyph(gfx, '\u{E767}', (15.0 * s).round(), 0.85)?;
                    kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad, vy + (vh - g.height) / 2.0)?)?;
                    let vx = pad + 30.0 * s;
                    let vw = w - vx - pad - 6.0 * s;
                    let b = self.bar(&kids, vx, (vy + vh / 2.0 - 2.0 * s).round(), vw, vol, true)?;
                    self.hits.push((Hit::Volume, RECT { left: (vx - 8.0 * s) as i32, top: vy as i32, right: (vx + vw + 8.0 * s) as i32, bottom: (vy + vh) as i32 }));
                    self.volume = Some(b);
                    h = vy + vh + 10.0 * s;
                }
                (w, h.round())
            }
            View::Note => {
                let Some(n) = m.note else { return self.build(gfx, View::Clock, m) };
                let w = (380.0 * s).round();
                let pad = (14.0 * s).round();
                let ipx = (40.0 * s).round();
                let has_body = !n.body.is_empty();
                let head = if has_body { (74.0 * s).round() } else { (62.0 * s).round() };
                // Güncelleme bildiriminin düğmeleri hep açık; ekran görüntüsününkiler tıklayınca.
                let open = (m.note_open && n.shot.is_some()) || n.update.is_some();
                let h = if open { head + (34.0 * s).round() } else { head };
                let icon: Visual = match n.logo.as_ref().map(|b| self.art(gfx, b, ipx, 10.0 * s, true)) {
                    Some(Ok(Some(v))) => v.cast()?,
                    _ => {
                        let c = self.comp.CreateContainerVisual()?;
                        let (bg, _) = self.rrect(ipx, ipx, 10.0 * s, &self.accent_brush()?)?;
                        c.Children()?.InsertAtTop(&bg)?;
                        let g = carlui_ui::tone::literal(|| self.text.glyph(gfx, '\u{EA8F}', (ipx * 0.5).round(), 0.95))?;
                        c.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, (ipx - g.width) / 2.0, (ipx - g.height) / 2.0)?)?;
                        c.cast()?
                    }
                };
                Self::place(&icon, pad, ((head - ipx) / 2.0).round())?;
                kids.InsertAtTop(&icon)?;
                let tx = pad + ipx + 12.0 * s;
                let tmax = w - tx - pad;
                let (an, _, ah) = self.label(gfx, &n.app, 11.0, false, tmax - 50.0 * s, 0.55)?;
                let (nowl, nw, _) = self.label(gfx, t!("şimdi", "now"), 11.0, false, 60.0 * s, 0.45)?;
                let (t, _, th) = self.label(gfx, &n.title, 13.5, true, tmax, 0.96)?;
                let mut y = if has_body { 10.0 * s } else { 12.0 * s };
                Self::place(&an, tx, y)?;
                Self::place(&nowl, w - pad - nw, y)?;
                y += ah + 1.0 * s;
                Self::place(&t, tx, y)?;
                kids.InsertAtTop(&an)?;
                kids.InsertAtTop(&nowl)?;
                kids.InsertAtTop(&t)?;
                if has_body {
                    let (b, _, _) = self.label(gfx, &n.body, 12.5, false, tmax, 0.7)?;
                    Self::place(&b, tx, y + th + 1.0 * s)?;
                    kids.InsertAtTop(&b)?;
                }
                if open {
                    let py = head - 4.0 * s;
                    let mut px = tx;
                    let buttons: &[(&str, bool)] = if n.update.is_some() {
                        &[(t!("Güncelle", "Update"), false), (t!("Sonra", "Later"), false)]
                    } else {
                        &[(t!("Aç", "Open"), false), (t!("Düzenle", "Edit"), false), (t!("Sil", "Delete"), true)]
                    };
                    for (k, &(label, danger)) in buttons.iter().enumerate() {
                        let pw = self.hub_pill(gfx, &kids, label, px, py, danger)?;
                        self.hits.push((Hit::BannerAct(k as u8), RECT { left: px as i32, top: py as i32, right: (px + pw) as i32, bottom: (py + 24.0 * s) as i32 }));
                        px += pw + 6.0 * s;
                    }
                }
                self.fx_attach(gfx, &c, w, h);
                (w, h)
            }
            View::Search => self.build_search(gfx, &kids, m)?,
            View::Clip => self.build_clip(gfx, &kids, m)?,
            View::Hub => self.build_hub(gfx, &kids, m)?,
            View::Offer => self.build_offer(gfx, &kids, m)?,
            View::Timer if !m.timers.is_empty() => self.build_timer(gfx, &kids, m)?,
            View::Alarm if m.alarm.is_some() => self.build_alarm(gfx, &kids, m)?,
            View::Timer | View::Alarm => return self.build(gfx, View::Clock, m),
            View::Download => match &m.dl {
                Some(d) => self.build_dl(gfx, &kids, d)?,
                None => return self.build(gfx, View::Clock, m),
            },
        };
        Ok((c, w, h))
    }
}
