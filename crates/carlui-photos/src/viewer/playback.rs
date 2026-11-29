//! Video oynatma: oynatıcıyı kapatma, kareleri GPU'ya aktarma, oynat/duraklat,
//! ses, ileri/geri sarma ve alt çubuktaki konum ile ses kaydırıcıları.

use super::*;

impl Viewer {
    /// Oynatıcıyı kapatır (gezinirken, silmeden önce).
    pub(super) fn drop_video(&mut self) {
        self.video = None;
        self.video_err = false;
        self.vbmp = None;
        self.vgpu = None;
        self.vsize = None;
        self.seek_drag = false;
        self.vol_drag = false;
        self.anim_t0 = Instant::now();
    }

    /// Geçerli öğe videoysa oynatıcıyı açar ve yeni kareyi alır.
    pub(super) fn pump_video(&mut self, rt: &ID2D1RenderTarget) {
        if !self.is_vid() || self.video_err || self.hwnd.is_invalid() {
            return;
        }
        if self.video.is_none() {
            let Some(p) = self.path().cloned() else { return };
            match Video::open(&p, self.loader.hwnd.clone(), self.volume, self.muted) {
                Ok(v) => self.video = Some(v),
                Err(e) => {
                    carlui_core::warn!("photos: video açılamadı {}: {e}", p.display());
                    self.video_err = true;
                    return;
                }
            }
        }
        let Some(v) = self.video.as_mut() else { return };
        if v.failed() {
            self.video_err = true;
            return;
        }
        let size = v.size();
        if v.frame(rt, &mut self.vbmp) {
            if let (Some(b), Some((w, h))) = (&self.vbmp, size) {
                self.vgpu = Some(Gpu { bmp: b.clone(), w, h, ow: w, oh: h, more: Vec::new(), delays: Vec::new() });
            }
        }
        if size.is_some() && self.vsize.is_none() && self.vgpu.is_some() {
            // Poster yerine asıl boyut geldi: aynı oranda olduğu için yeniden
            // sığdırmak görünürde bir şey değiştirmez.
            if self.fit {
                self.fresh = true;
            }
            self.vsize = size;
        }
    }




    pub(super) fn play_pause(&mut self) {
        if let Some(v) = &self.video {
            v.toggle();
        }
    }

    pub(super) fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if let Some(v) = &self.video {
            v.set_muted(self.muted);
        }
    }

    pub(super) fn skip(&mut self, d: f64) {
        if let Some(v) = &self.video {
            v.seek(v.time() + d);
        }
    }

    pub(super) fn seek_set(&mut self, x: f32) {
        let r = self.seek_r;
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
        if let Some(v) = &self.video {
            v.seek(t * v.duration());
        }
    }

    pub(super) fn vol_set(&mut self, x: f32) {
        let r = self.vol_r;
        self.volume = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
        self.muted = self.volume <= 0.0;
        if let Some(v) = &self.video {
            v.set_volume(self.volume);
            v.set_muted(self.muted);
        }
    }

    /// Alt çubuğun ortasındaki video denetimi: oynat, süre, ilerleme, ses.
    pub(super) fn paint_video_bar(&mut self, p: &mut Painter<A>, x0: f32, x1: f32, y: f32, ca: f32) {
        let Some(v) = &self.video else { return };
        let (playing, t, d) = (v.playing(), v.time(), v.duration());
        if x1 - x0 < 200.0 {
            return;
        }
        Self::gbtn(p, R::new(x0, y + 6.0, 36.0, 36.0), if playing { '\u{E769}' } else { '\u{E768}' }, A::Play, false, ca);
        let label = format!("{} / {}", video::clock(t), video::clock(d));
        let lw = p.fonts.width(&label, 12.0, false) + 8.0;
        p.text(&label, R::new(x0 + 42.0, y, lw, BOTTOM), 12.0, false, TEXT, 0.8 * ca, Align::Left);
        let vol_w = 76.0;
        let mute_x = x1 - vol_w - 8.0 - 36.0;
        let sr = R::new(x0 + 46.0 + lw, y + 6.0, (mute_x - 10.0 - (x0 + 46.0 + lw)).max(20.0), 36.0);
        self.seek_r = R::new(sr.x + 6.0, sr.y, sr.w - 12.0, sr.h);
        let tr = R::new(self.seek_r.x, sr.y + sr.h / 2.0 - 2.0, self.seek_r.w, 4.0);
        let f = if d > 0.0 { (t / d).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let hv = self.seek_drag || p.hover(sr);
        p.round(tr, 2.0, 0xFFFFFF, 0.18 * ca);
        p.round(R::new(tr.x, tr.y, tr.w * f, tr.h), 2.0, p.accent, 0.95 * ca);
        let k = if hv { 6.0 } else { 4.5 };
        p.round(R::new(tr.x + tr.w * f - k, tr.y + 2.0 - k, k * 2.0, k * 2.0), k, p.accent, ca);
        p.hit(sr, A::Seek);
        let silent = self.muted || self.volume <= 0.0;
        Self::gbtn(p, R::new(mute_x, y + 6.0, 36.0, 36.0), if silent { '\u{E74F}' } else { '\u{E767}' }, A::Mute, false, ca);
        let vr = R::new(mute_x + 40.0, y + 6.0, vol_w, 36.0);
        self.vol_r = R::new(vr.x + 4.0, vr.y, vr.w - 8.0, vr.h);
        let tr = R::new(self.vol_r.x, vr.y + vr.h / 2.0 - 2.0, self.vol_r.w, 4.0);
        let f = if silent { 0.0 } else { self.volume as f32 };
        p.round(tr, 2.0, 0xFFFFFF, 0.18 * ca);
        p.round(R::new(tr.x, tr.y, tr.w * f, tr.h), 2.0, p.accent, 0.95 * ca);
        let k = if self.vol_drag || p.hover(vr) { 6.0 } else { 4.5 };
        p.round(R::new(tr.x + tr.w * f - k, tr.y + 2.0 - k, k * 2.0, k * 2.0), k, p.accent, ca);
        p.hit(vr, A::Volume);
    }
}
