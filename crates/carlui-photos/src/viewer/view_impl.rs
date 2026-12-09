//! Görüntüleyicinin `View` uygulaması: her karede çizim, tıklama, sürükleme,
//! tekerlek ve klavye olayları.

use super::*;

impl Viewer {
    /// Kamera: yeni resim → doğrudan sığdır; sığdır kipinde alan değişince izle.
    pub(super) fn follow_cam(&mut self, resized: bool) {
        if self.dims().is_none() {
            return;
        }
        if self.fresh {
            self.fresh = false;
            self.fit_now();
            self.tgt.a = 0.0;
            self.cur = self.tgt;
        } else if self.fit && self.drag.is_none() {
            let fz = self.fit_zoom();
            self.tgt.z = fz;
            self.tgt.ox = 0.0;
            self.tgt.oy = 0.0;
            if resized && (self.cur.a - self.tgt.a).abs() < 0.01 {
                self.cur = self.tgt;
            }
        } else if self.drag.is_none() {
            let t = self.clamp(self.tgt);
            self.tgt = t;
            if resized {
                self.cur = self.clamp(self.cur);
            }
        }
    }
}

impl View for Viewer {
    type A = A;

    fn opened(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        self.loader.hwnd.store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
        self.set_title();
        // Pencere açılmadan önce biten işler haber verememiş olabilir.
        unsafe {
            let _ = PostMessageW(hwnd, carlui_ui::view::WM_APP_TICK, WPARAM(0), LPARAM(0));
        }
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.ed_tick();
        for d in self.loader.take() {
            match d {
                Done::Full(p, r) if self.items.contains(&p) => {
                    self.full.insert(p, r.map(Slot::Pending).unwrap_or(Slot::Failed));
                }
                Done::Thumb(p, r) if self.items.contains(&p) => {
                    self.thumbs.insert(p, r.map(Slot::Pending).unwrap_or(Slot::Failed));
                }
                _ => {}
            }
        }
    }

    fn animating(&self) -> bool {
        if let Some(ed) = &self.ed {
            return self.cur != self.tgt || ed.animating();
        }
        self.cur != self.tgt
            || (self.appear.is_some() && self.fade() < 1.0)
            || self.full.values().chain(self.thumbs.values()).any(|s| matches!(s, Slot::Pending(_)))
            || self.shown_gpu().is_some_and(|g| !g.more.is_empty())
            || self.video.as_ref().is_some_and(|v| v.playing() || self.vgpu.is_none() && !self.is_song() && !v.failed())
            || self.seek_drag
    }

    fn paint(&mut self, p: &mut Painter<A>, w: f32, h: f32) {
        let mut base = Matrix3x2::default();
        unsafe { p.rt.GetTransform(&mut base) };
        self.s = base.M11.max(0.1);
        self.mouse = p.mouse;
        if self.want_edit && self.can_edit() {
            self.want_edit = false;
            self.enter_edit();
        }
        if self.editing() {
            self.paint_editor(p, w, h, &base);
            return;
        }
        self.uploads(p.rt);
        self.pump_video(p.rt);
        self.advance();

        let full = self.fullscreen.is_some();
        let many = self.items.len() > 1;
        let strip_h = if self.strip_on && many { STRIP } else { 0.0 };
        // Tam ekranda çubuklar resmin üstünde durur ve fare yaklaşınca belirir.
        let near = p.mouse.1 >= 0.0 && (p.mouse.1 < TOP + 12.0 || p.mouse.1 > h - BOTTOM - strip_h - 12.0);
        let chrome = if full { tween::to(tween::key("chrome-full"), if near && self.drag.is_none() { 1.0 } else { 0.0 }, 10.0) } else { 1.0 };
        let info_w = tween::to(tween::key("info"), if self.info_on { INFO_W } else { 0.0 }, 14.0);
        let (top, bottom) = if full { (0.0, 0.0) } else { (TOP, BOTTOM + strip_h) };
        let vp = R::new(0.0, top, (w - info_w).max(1.0), (h - top - bottom).max(1.0));
        let resized = (w, h) != self.win;
        self.win = (w, h);
        self.vp = vp;

        self.follow_cam(resized);

        p.fill(R::new(0.0, 0.0, w, h), 0x000000, if full { 0.92 } else { 0.10 });
        p.hit(vp, A::Canvas);
        self.draw_image(p, &base);

        // Durum metinleri.
        if self.items.is_empty() {
            let cy = vp.y + vp.h / 2.0;
            p.glyph('\u{E91B}', R::new(vp.x, cy - 90.0, vp.w, 60.0), 44.0, TEXT, 0.5);
            p.text(t!("Görüntülenecek fotoğraf yok", "No photo to show"), R::new(vp.x, cy - 20.0, vp.w, 28.0), 16.0, true, TEXT, 0.85, Align::Center);
            p.button(R::new(vp.x + vp.w / 2.0 - 80.0, cy + 22.0, 160.0, 34.0), Some('\u{E8E5}'), t!("Dosya aç", "Open file"), A::Open, true, false);
        } else if self.failed() && !self.is_song() && self.shown_gpu().is_none() {
            let cy = vp.y + vp.h / 2.0;
            p.glyph('\u{E7BA}', R::new(vp.x, cy - 60.0, vp.w, 40.0), 32.0, TEXT, 0.6);
            p.text(t!("Bu dosya açılamadı", "Couldn't open this file"), R::new(vp.x, cy - 10.0, vp.w, 26.0), 15.0, true, TEXT, 0.85, Align::Center);
            p.text(t!("Biçim desteklenmiyor ya da dosya bozuk olabilir.", "The format may be unsupported or the file damaged."), R::new(vp.x, cy + 16.0, vp.w, 22.0), 12.5, false, TEXT, 0.55, Align::Center);
        } else if self.is_song() && self.shown_gpu().is_none() && self.path().is_some_and(|p| matches!(self.full.get(p), Some(Slot::Failed))) {
            // Kapağı olmayan şarkı: nota simgesi ve adı.
            let cy = vp.y + vp.h / 2.0;
            let d = 132.0;
            p.round(R::new(vp.x + vp.w / 2.0 - d / 2.0, cy - d / 2.0 - 30.0, d, d), 18.0, 0xFFFFFF, 0.07);
            p.glyph('\u{E8D6}', R::new(vp.x, cy - d / 2.0 - 30.0, vp.w, d), 52.0, TEXT, 0.7);
            let name = self.path().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            p.text(&name, R::new(vp.x + 24.0, cy + d / 2.0 - 14.0, (vp.w - 48.0).max(1.0), 26.0), 15.0, true, TEXT, 0.85, Align::Center);
        } else if self.shown_gpu().is_none() && self.leaving.is_none() {
            p.text(t!("Yükleniyor…", "Loading…"), R::new(vp.x, vp.y + vp.h / 2.0 - 12.0, vp.w, 24.0), 13.0, false, TEXT, 0.5, Align::Center);
        }
        if self.is_vid() && self.video_err && (self.shown_gpu().is_some() || self.is_song()) {
            let r = R::new(vp.x + vp.w / 2.0 - 170.0, vp.bottom() - 64.0, 340.0, 40.0);
            p.round(r, 8.0, 0x202024, 0.85);
            let msg = if self.video.as_ref().is_some_and(|v| v.no_audio()) {
                t!("Ses çıkışı bulunamadı (hoparlör ya da ses kartı yok)", "No audio output found (no speakers or sound card)")
            } else if self.is_song() { t!("Bu şarkı çalınamadı (codec eksik olabilir)", "Couldn't play this song (codec may be missing)") } else { t!("Bu video oynatılamadı (codec eksik olabilir)", "Couldn't play this video (codec may be missing)") };
            p.text(msg, r, 12.5, false, TEXT, 0.9, Align::Center);
        }
        // Duraklatılmış videoda ortada büyük oynat düğmesi.
        if let Some(v) = &self.video {
            let show = !v.playing() && !self.video_err && (self.vgpu.is_some() || self.is_song()) && self.drag.is_none();
            let a = tween::to(tween::key("play-overlay"), if show { 1.0 } else { 0.0 }, 12.0);
            if a > 0.01 {
                let d = 64.0 + 8.0 * a;
                let r = R::new(vp.x + vp.w / 2.0 - d / 2.0, vp.y + vp.h / 2.0 - d / 2.0, d, d);
                let hv = p.hover(r);
                p.round(r, d / 2.0, 0x101012, (0.62 + if hv { 0.2 } else { 0.0 }) * a);
                p.outline(r, d / 2.0, 0xFFFFFF, 0.18 * a);
                p.glyph(if v.ended() { '\u{E72C}' } else { '\u{E768}' }, r, 26.0, TEXT, 0.95 * a);
                if a > 0.5 {
                    p.hit(r, A::Play);
                }
            }
        }

        // Yan oklar: fare o kenara yaklaşınca belirir.
        if many {
            for (left, act, g) in [(true, A::Prev, '\u{E76B}'), (false, A::Next, '\u{E76C}')] {
                let zone = if left { R::new(vp.x, vp.y, 140.0, vp.h) } else { R::new(vp.right() - 140.0, vp.y, 140.0, vp.h) };
                let a = tween::to(tween::key(("arrow", left)), if zone.contains(p.mouse) && self.drag.is_none() { 1.0 } else { 0.0 }, 14.0);
                if a > 0.01 {
                    let r = R::new(if left { vp.x + 14.0 } else { vp.right() - 14.0 - 40.0 }, vp.y + vp.h / 2.0 - 30.0, 40.0, 60.0);
                    let hv = p.hover(r);
                    p.round(r, 8.0, 0x202024, (0.72 + if hv { 0.2 } else { 0.0 }) * a);
                    p.outline(r, 8.0, 0xFFFFFF, 0.10 * a);
                    p.glyph(g, r, 16.0, TEXT, 0.95 * a);
                    if a > 0.3 {
                        p.hit(r, act);
                    }
                }
            }
        }

        // Bilgi paneli.
        if info_w > 0.5 {
            let r = R::new(w - info_w, top, INFO_W, (h - top - bottom).max(1.0));
            unsafe { p.rt.PushAxisAlignedClip(&R::new(w - info_w, top, info_w, r.h).d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
            self.paint_info(p, r);
            unsafe { p.rt.PopAxisAlignedClip() };
        }

        if chrome < 0.01 {
            return;
        }
        let ca = chrome;
        // Üst çubuk.
        let tb = R::new(0.0, 0.0, w, TOP);
        if full {
            p.fill(tb, 0x101012, 0.82 * ca);
        }
        if let Some(path) = self.path() {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            let nw = p.fonts.width(&name, 14.0, true).min(w * 0.45);
            p.text(&name, R::new(16.0, 0.0, nw + 4.0, TOP), 14.0, true, TEXT, 0.95 * ca, Align::Left);
            if let Some((dw, dh)) = self.dims() {
                let (dw, dh) = if self.quarter % 2 != 0 { (dh, dw) } else { (dw, dh) };
                p.text(&format!("{} × {}", dw as u32, dh as u32), R::new(28.0 + nw, 0.0, 160.0, TOP), 12.0, false, TEXT, 0.5 * ca, Align::Left);
            }
        }
        let bw = 40.0;
        let mut x = w - 12.0 - bw;
        let by = (TOP - 36.0) / 2.0;
        let fs_glyph = if full { '\u{E73F}' } else { '\u{E740}' };
        let editable = self.can_edit();
        for (g, act, on) in [('\u{E712}', A::More, false), (fs_glyph, A::Full, false), ('\u{E946}', A::Info, self.info_on), ('\u{E74D}', A::Delete, false), ('\u{E7AD}', A::Rotate, false), ('\u{E70F}', A::Edit, false)] {
            if self.items.is_empty() && act != A::Full || act == A::Edit && !editable {
                continue;
            }
            Self::gbtn(p, R::new(x, by, bw, 36.0), g, act, on, ca);
            x -= bw + 4.0;
        }
        if self.items.is_empty() {
            return;
        }

        // Alt şerit ve alt çubuk.
        let bar_y = h - BOTTOM;
        if full {
            p.fill(R::new(0.0, h - BOTTOM - strip_h, w, BOTTOM + strip_h), 0x101012, 0.82 * ca);
        }
        if strip_h > 0.0 {
            self.paint_strip(p, R::new(0.0, h - BOTTOM - strip_h, w, strip_h), ca);
        }
        let n = self.items.len();
        p.text(&format!("{} / {}", self.idx + 1, n), R::new(16.0, bar_y, 120.0, BOTTOM), 12.5, false, TEXT, 0.65 * ca, Align::Left);
        if many {
            Self::gbtn(p, R::new(110.0, bar_y + 6.0, 36.0, 36.0), '\u{E8B9}', A::Strip, self.strip_on, ca);
        }

        // Sağ alt: yakınlaştırma denetimi.
        let zr = w - 12.0;
        let fit_r = R::new(zr - 36.0, bar_y + 6.0, 36.0, 36.0);
        Self::gbtn(p, fit_r, '\u{E9A6}', A::Fit, self.fit, ca);
        let pct = format!("{}%", (self.tgt.z * 100.0).round() as i32);
        let pr = R::new(fit_r.x - 62.0, bar_y + 8.0, 58.0, 32.0);
        let hv = p.hover(pr);
        if hv {
            p.round(pr, 6.0, 0xFFFFFF, 0.08 * ca);
        }
        p.text(&pct, pr, 12.5, false, TEXT, 0.9 * ca, Align::Center);
        p.hit(pr, A::Actual);
        if self.video.is_some() {
            // Videoda ortada oynatma denetimi; yakınlaştırma yalnızca sığdır ve yüzde.
            let x0 = if many { 156.0 } else { 110.0 };
            self.paint_video_bar(p, x0, pr.x - 12.0, bar_y, ca);
            return;
        }
        let plus = R::new(pr.x - 38.0, bar_y + 6.0, 36.0, 36.0);
        Self::gbtn(p, plus, '\u{E710}', A::ZoomIn, false, ca);
        let sr = R::new(plus.x - 150.0, bar_y + 6.0, 146.0, 36.0);
        self.slider_r = R::new(sr.x + 8.0, sr.y, sr.w - 16.0, sr.h);
        let track = R::new(self.slider_r.x, sr.y + sr.h / 2.0 - 2.0, self.slider_r.w, 4.0);
        p.round(track, 2.0, 0xFFFFFF, 0.18 * ca);
        let t = self.slider_pos(self.cur.z);
        p.round(R::new(track.x, track.y, track.w * t, track.h), 2.0, p.accent, 0.95 * ca);
        let kx = track.x + track.w * t;
        let kh = self.slider_drag || p.hover(sr);
        p.round(R::new(kx - 8.0, track.y - 6.0, 16.0, 16.0), 8.0, 0x2A2A2E, ca);
        p.round(R::new(kx - (if kh { 5.0 } else { 4.0 }), track.y + 2.0 - (if kh { 5.0 } else { 4.0 }), if kh { 10.0 } else { 8.0 }, if kh { 10.0 } else { 8.0 }), 5.0, p.accent, ca);
        p.hit(sr, A::Slider);
        Self::gbtn(p, R::new(sr.x - 38.0, bar_y + 6.0, 36.0, 36.0), '\u{E738}', A::ZoomOut, false, ca);
    }

    fn click(&mut self, a: A, _ctx: &mut Ctx) {
        match a {
            A::Prev => self.step(-1),
            A::Next => self.step(1),
            A::ZoomIn => self.zoom_by(1.5, None),
            A::ZoomOut => self.zoom_by(1.0 / 1.5, None),
            A::Fit => self.fit_now(),
            A::Actual => self.zoom_to(1.0, None),
            A::Rotate => self.rotate(),
            A::Delete => self.delete(),
            A::Info => self.info_on = !self.info_on,
            A::Full => self.toggle_full(),
            A::More => self.more_menu(),
            A::Strip => self.strip_on = !self.strip_on,
            A::Thumb(i) => self.go(i, true),
            A::Open => self.open_dialog(),
            A::Play => self.play_pause(),
            A::Mute => self.toggle_mute(),
            A::Edit => self.enter_edit(),
            A::Ed(e) => self.ed_click(e),
            A::Canvas | A::Slider | A::Seek | A::Volume => {}
        }
    }

    fn closing(&mut self) -> bool {
        match &self.ed {
            Some(ed) if ed.modified() => {
                if self.ask_unsaved() {
                    if let Some(ed) = self.ed.take() {
                        ed.cancel_ai();
                    }
                    true
                } else {
                    false
                }
            }
            Some(ed) => {
                ed.cancel_ai();
                true
            }
            None => true,
        }
    }

    fn press(&mut self, a: &A, at: (f32, f32), _ctx: &mut Ctx) -> bool {
        if let A::Ed(e) = a {
            return self.ed_press(e, at);
        }
        match a {
            A::Canvas => {
                // Çift tık: sığdır ↔ %100 (küçük resimde 2 kat), imlecin olduğu yere.
                let dbl = self.last_press.is_some_and(|(t, p)| t.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128 && (p.0 - at.0).abs() < 6.0 && (p.1 - at.1).abs() < 6.0);
                if dbl {
                    self.last_press = None;
                    if self.video.is_some() {
                        // Filmler gibi: videoda çift tık tam ekran.
                        self.toggle_full();
                        return false;
                    }
                    if self.fit {
                        let fz = self.fit_zoom();
                        self.zoom_to(if fz >= 0.999 { 2.0 } else { 1.0 }, Some(at));
                    } else {
                        self.fit_now();
                    }
                    return false;
                }
                self.last_press = Some((Instant::now(), at));
                self.drag = Some(Drag { start: at, o: (self.cur.ox, self.cur.oy), samples: vec![(Instant::now(), at.0, at.1)] });
                self.tgt.ox = self.cur.ox;
                self.tgt.oy = self.cur.oy;
                self.tgt.z = self.cur.z.max(self.tgt.z.min(self.cur.z));
                true
            }
            A::Slider => {
                self.slider_drag = true;
                self.slider_set(at.0);
                true
            }
            A::Seek => {
                self.seek_drag = true;
                self.seek_set(at.0);
                true
            }
            A::Volume => {
                self.vol_drag = true;
                self.vol_set(at.0);
                true
            }
            _ => false,
        }
    }

    fn drag(&mut self, at: (f32, f32), _ctx: &mut Ctx) {
        if self.ed_drag(at) {
            return;
        }
        if self.seek_drag {
            self.seek_set(at.0);
            return;
        }
        if self.vol_drag {
            self.vol_set(at.0);
            return;
        }
        if self.slider_drag {
            self.slider_set(at.0);
            return;
        }
        let Some(d) = self.drag.as_mut() else { return };
        d.samples.push((Instant::now(), at.0, at.1));
        if d.samples.len() > 8 {
            d.samples.remove(0);
        }
        let (rx, ry) = (d.o.0 + at.0 - d.start.0, d.o.1 + at.1 - d.start.1);
        let (lx, ly) = self.limits(self.cur.z);
        // Kenardan taşınca lastik gibi direnç.
        let rubber = |v: f32, lim: f32| if v.abs() <= lim { v } else { v.signum() * (lim + (v.abs() - lim) * 0.3) };
        self.cur.ox = rubber(rx, lx);
        self.cur.oy = rubber(ry, ly);
        self.tgt.ox = self.cur.ox;
        self.tgt.oy = self.cur.oy;
        self.tgt.z = self.cur.z;
        self.fit = false;
    }

    fn release(&mut self, at: (f32, f32), _ctx: &mut Ctx) {
        if self.ed_release(at) {
            return;
        }
        if std::mem::take(&mut self.seek_drag) | std::mem::take(&mut self.vol_drag) {
            return;
        }
        if std::mem::take(&mut self.slider_drag) {
            return;
        }
        let Some(d) = self.drag.take() else { return };
        // Son ~90 ms'deki hız: bırakınca resim süzülsün.
        let now = Instant::now();
        let (mut vx, mut vy) = (0.0, 0.0);
        if let Some(&(t0, x0, y0)) = d.samples.iter().find(|s| now.duration_since(s.0).as_millis() < 90) {
            let dt = now.duration_since(t0).as_secs_f32();
            if dt > 0.008 {
                vx = (at.0 - x0) / dt;
                vy = (at.1 - y0) / dt;
            }
        }
        let c = Cam { ox: self.cur.ox + vx / GLIDE, oy: self.cur.oy + vy / GLIDE, ..self.cur };
        self.tgt = self.clamp(c);
        self.pan_speed = GLIDE;
        let (lx, ly) = self.limits(self.cur.z);
        if self.cur.ox.abs() > lx + 0.5 || self.cur.oy.abs() > ly + 0.5 {
            // Taşmış: hızla geri yaylan.
            self.pan_speed = SPEED;
        }
        // Sığdır boyundaki resim sürüklense de bırakınca yine "sığdır" kipindedir.
        self.fit = self.tgt.z <= self.fit_zoom() * 1.0001;
    }

    fn wheel(&mut self, d: f32, at: (f32, f32), _ctx: &mut Ctx) {
        if self.editing() {
            return self.ed_wheel(d, at);
        }
        if self.items.is_empty() {
            return;
        }
        let strip_top = self.win.1 - BOTTOM - if self.strip_on && self.items.len() > 1 { STRIP } else { 0.0 };
        if self.fullscreen.is_none() && at.1 >= strip_top {
            // Şerit üstünde tekerlek: resimler arasında gez.
            self.step(if d > 0.0 { -1 } else { 1 });
            return;
        }
        // Fotoğraflar gibi tekerlek yakınlaştırır (imlecin altındaki nokta sabit).
        self.zoom_by(1.2f32.powf(d), Some(at));
    }

    fn key(&mut self, vk: u16, ctx: &mut Ctx) -> bool {
        if self.editing() {
            return self.ed_key(vk, ctx);
        }
        let ctrl = carlui_ui::view::ctrl();
        match VIRTUAL_KEY(vk) {
            VK_E if ctrl => self.enter_edit(),
            VK_LEFT | VK_PRIOR => self.step(-1),
            VK_SPACE | VK_K if self.video.is_some() => self.play_pause(),
            VK_M if self.video.is_some() => self.toggle_mute(),
            VK_J if self.video.is_some() => self.skip(-10.0),
            VK_L if self.video.is_some() => self.skip(10.0),
            VK_RIGHT | VK_NEXT | VK_SPACE => self.step(1),
            VK_HOME => self.go(0, true),
            VK_END => self.go(self.items.len().saturating_sub(1), true),
            VK_ADD | VK_OEM_PLUS => self.zoom_by(1.5, None),
            VK_SUBTRACT | VK_OEM_MINUS => self.zoom_by(1.0 / 1.5, None),
            VK_UP if !self.fit => {
                let t = Cam { oy: self.tgt.oy + 120.0, ..self.tgt };
                self.tgt = self.clamp(t);
            }
            VK_DOWN if !self.fit => {
                let t = Cam { oy: self.tgt.oy - 120.0, ..self.tgt };
                self.tgt = self.clamp(t);
            }
            VK_0 | VK_NUMPAD0 if ctrl => self.fit_now(),
            VK_1 | VK_NUMPAD1 if ctrl => self.zoom_to(1.0, None),
            VK_R if ctrl => self.rotate(),
            VK_O if ctrl => self.open_dialog(),
            VK_I => self.info_on = !self.info_on,
            VK_DELETE => self.delete(),
            VK_F11 => self.toggle_full(),
            VK_RETURN if carlui_ui::view::ctrl() || unsafe { GetKeyState(VK_MENU.0 as i32) } < 0 => self.toggle_full(),
            VK_ESCAPE => {
                if self.fullscreen.is_some() {
                    self.toggle_full();
                } else if !self.fit {
                    self.fit_now();
                } else {
                    ctx.close = true;
                }
            }
            _ => return false,
        }
        true
    }
}
