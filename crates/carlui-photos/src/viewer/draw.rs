//! Görüntüleyicinin çizimi: resmi GPU'ya yükleme, kamera matrisi, geçiş
//! animasyonu ve solma, küçük resim şeridi, bilgi paneli ve yakınlaştırma kaydırıcısı.

use super::*;

impl Viewer {
    /// Bitmap pikselinden DIP'e dönüşüm (alan merkezi + kamera).
    pub(super) fn matrix(&self, c: &Cam, g: &Gpu) -> Matrix3x2 {
        let k = c.z * (g.ow as f32 / g.w as f32) / self.s;
        let (cx, cy) = (self.vp.x + self.vp.w / 2.0 + c.ox, self.vp.y + self.vp.h / 2.0 + c.oy);
        let r = c.a.to_radians();
        let (sn, cs) = r.sin_cos();
        let t1 = mat(1.0, 0.0, 0.0, 1.0, -(g.w as f32) / 2.0, -(g.h as f32) / 2.0);
        let sc = mat(k, 0.0, 0.0, k, 0.0, 0.0);
        let rot = mat(cs, sn, -sn, cs, 0.0, 0.0);
        let t2 = mat(1.0, 0.0, 0.0, 1.0, cx, cy);
        mul(&mul(&mul(&t1, &sc), &rot), &t2)
    }

    pub(super) fn upload(rt: &ID2D1RenderTarget, p: &Pixels) -> Option<Gpu> {
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let bmp = unsafe { rt.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.data.as_ptr() as _), p.w * 4, &props) }.ok()?;
        let more = p.more.iter().filter_map(|d| unsafe { rt.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(d.as_ptr() as _), p.w * 4, &props) }.ok()).collect();
        Some(Gpu { bmp, w: p.w, h: p.h, ow: p.ow, oh: p.oh, more, delays: p.delays.clone() })
    }

    /// Bekleyen pikselleri GPU'ya taşır (kare başına bütçeli).
    pub(super) fn uploads(&mut self, rt: &ID2D1RenderTarget) {
        let id = rt.as_raw() as usize;
        if id != self.rt_id {
            // Çizim yüzeyi yeniden kuruldu: eski bitmap'ler geçersiz.
            if self.rt_id != 0 {
                self.full.clear();
                self.thumbs.clear();
                self.leaving = None;
                self.vbmp = None;
                self.vgpu = None;
                self.request();
            }
            self.rt_id = id;
        }
        let cur = self.path().cloned();
        let mut full_budget = 1;
        for (p, slot) in self.full.iter_mut() {
            if full_budget == 0 && Some(p) != cur.as_ref() {
                continue;
            }
            if let Slot::Pending(px) = slot {
                *slot = Self::upload(rt, px).map(Slot::Ready).unwrap_or(Slot::Failed);
                full_budget -= 1;
            }
        }
        let mut budget = 8;
        for slot in self.thumbs.values_mut() {
            if budget == 0 {
                break;
            }
            if let Slot::Pending(px) = slot {
                *slot = Self::upload(rt, px).map(Slot::Ready).unwrap_or(Slot::Failed);
                budget -= 1;
            }
        }
    }

    pub(super) fn advance(&mut self) {
        let now = Instant::now();
        let dt = self.last_frame.map(|t| (now - t).as_secs_f32()).unwrap_or(0.016).clamp(0.0, 0.05);
        self.last_frame = Some(now);
        let scale = carlui_core::theme::motion_scale();
        if scale <= 0.0 {
            self.cur = self.tgt;
            return;
        }
        let k = 1.0 - (-SPEED / scale * dt).exp();
        let kp = 1.0 - (-self.pan_speed / scale * dt).exp();
        let (c, t) = (&mut self.cur, self.tgt);
        c.z += (t.z - c.z) * k;
        c.ox += (t.ox - c.ox) * kp;
        c.oy += (t.oy - c.oy) * kp;
        c.a += (t.a - c.a) * k;
        if (t.z - c.z).abs() < t.z * 0.0004 {
            c.z = t.z;
        }
        if (t.ox - c.ox).abs() < 0.05 {
            c.ox = t.ox;
        }
        if (t.oy - c.oy).abs() < 0.05 {
            c.oy = t.oy;
        }
        if (t.a - c.a).abs() < 0.05 {
            c.a = t.a;
        }
    }

    pub(super) fn fade(&self) -> f32 {
        let Some(t) = self.appear else { return 0.0 };
        let scale = carlui_core::theme::motion_scale();
        if scale <= 0.0 {
            return 1.0;
        }
        let x = (t.elapsed().as_secs_f32() * 1000.0 / (FADE_MS * scale)).min(1.0);
        1.0 - (1.0 - x) * (1.0 - x)
    }

    pub(super) fn draw_image(&mut self, p: &mut Painter<A>, base: &Matrix3x2) {
        let dc: Option<ID2D1DeviceContext> = p.rt.cast().ok();
        let draw = |bmp: &ID2D1Bitmap, m: &Matrix3x2, w: u32, h: u32, alpha: f32| unsafe {
            p.rt.SetTransform(&mul(m, base));
            let dest = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
            match &dc {
                Some(dc) => dc.DrawBitmap(bmp, Some(&dest), alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
                None => p.rt.DrawBitmap(bmp, Some(&dest), alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
            }
            p.rt.SetTransform(base);
        };
        let shown = self.shown_gpu().map(|g| (g.at(self.anim_t0).clone(), self.matrix(&self.cur, g), g.w, g.h));
        if shown.is_some() && self.appear.is_none() {
            self.appear = Some(Instant::now());
        }
        let f = self.fade();
        unsafe {
            p.rt.PushAxisAlignedClip(&self.vp.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        if let Some(l) = &self.leaving {
            let a = if shown.is_some() { 1.0 - f } else { 1.0 };
            if a > 0.0 {
                draw(&l.bmp, &l.m, l.w, l.h, a);
            }
        }
        if let Some((bmp, m, w, h)) = &shown {
            draw(bmp, m, *w, *h, if self.leaving.is_some() { f } else { f.max(0.0001).sqrt() });
            self.last_m = Some((*m, *w, *h));
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
        if f >= 1.0 {
            self.leaving = None;
        }
    }

    pub(super) fn gbtn(p: &mut Painter<A>, r: R, g: char, act: A, on: bool, alpha: f32) {
        let hv = tween::to(tween::at("g", r.x, r.y), if p.hover(r) { 1.0 } else { 0.0 }, 18.0);
        let bg = 0.09 * hv + if on { 0.12 } else { 0.0 };
        if bg > 0.0 {
            p.round(r, 6.0, 0xFFFFFF, bg * alpha);
        }
        p.glyph(g, r, 15.0, TEXT, 0.92 * alpha);
        if alpha > 0.2 {
            p.hit(r, act);
        }
    }

    pub(super) fn paint_strip(&mut self, p: &mut Painter<A>, area: R, alpha: f32) {
        let n = self.items.len();
        let step = CELL + GAP;
        let target = area.x + area.w / 2.0 - (self.idx as f32 * step + CELL / 2.0);
        if self.strip_x.is_nan() {
            self.strip_x = target;
        }
        // Şerit kendi yumuşak kaydırmasıyla geçerli resmi ortalar.
        self.strip_x = tween::to(tween::key("strip"), target, 12.0);
        let x0 = self.strip_x;
        let first = (((area.x - x0) / step).floor().max(0.0)) as usize;
        let last = ((((area.right() - x0) / step).ceil()) as usize + 1).min(n);
        if (first, last) != self.strip_range {
            self.strip_range = (first, last);
            self.request();
        }
        unsafe {
            p.rt.PushAxisAlignedClip(&area.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        let cy = area.y + (area.h - CELL) / 2.0;
        for i in first..last {
            let r = R::new(x0 + i as f32 * step, cy, CELL, CELL);
            let sel = i == self.idx;
            let hv = p.hover(r);
            p.round(r, 6.0, 0xFFFFFF, 0.06 * alpha);
            if let Some(g) = self.thumbs.get(&self.items[i]).and_then(Slot::gpu) {
                // Kareye kırparak doldur (kapla).
                let (bw, bh) = (g.w as f32, g.h as f32);
                let side = bw.min(bh);
                let src = D2D_RECT_F { left: (bw - side) / 2.0, top: (bh - side) / 2.0, right: (bw + side) / 2.0, bottom: (bh + side) / 2.0 };
                let dst = r.inset(if sel { 3.0 } else { 0.0 }).d2d();
                let a = alpha * if sel || hv { 1.0 } else { 0.78 };
                unsafe { p.rt.DrawBitmap(&g.bmp, Some(&dst), a, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&src)) };
            }
            if is_audio(&self.items[i]) {
                // Şarkı işareti: kapak yoksa ortada, varsa köşede nota.
                let has = self.thumbs.get(&self.items[i]).and_then(Slot::gpu).is_some();
                if has {
                    let b = R::new(r.x + 4.0, r.bottom() - 20.0, 16.0, 16.0);
                    p.round(b, 8.0, 0x000000, 0.6 * alpha);
                    p.glyph('\u{E8D6}', b, 8.0, TEXT, 0.95 * alpha);
                } else {
                    p.glyph('\u{E8D6}', r, 20.0, TEXT, 0.7 * alpha);
                }
            } else if is_video(&self.items[i]) {
                // Video işareti: köşede küçük oynat simgesi.
                let b = R::new(r.x + 4.0, r.bottom() - 20.0, 16.0, 16.0);
                p.round(b, 8.0, 0x000000, 0.6 * alpha);
                p.glyph('\u{E768}', b, 8.0, TEXT, 0.95 * alpha);
            }
            if sel {
                p.outline(r, 6.0, p.accent, alpha);
                p.outline(r.inset(1.0), 5.0, p.accent, alpha);
            } else if hv {
                p.outline(r, 6.0, 0xFFFFFF, 0.35 * alpha);
            }
            if alpha > 0.2 {
                p.hit(r, A::Thumb(i));
            }
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
    }

    pub(super) fn paint_info(&self, p: &mut Painter<A>, r: R) {
        p.fill(r, 0x000000, 0.18);
        p.fill(R::new(r.x, r.y, 1.0, r.h), 0xFFFFFF, 0.08);
        let x = r.x + 20.0;
        let w = INFO_W - 40.0;
        p.text(t!("Bilgi", "Info"), R::new(x, r.y + 16.0, w, 26.0), 16.0, true, TEXT, 0.95, Align::Left);
        let Some(path) = self.path() else { return };
        let mut y = r.y + 58.0;
        let mut row = |label: &str, val: &str| {
            p.text(label, R::new(x, y, w, 18.0), 11.5, false, TEXT, 0.55, Align::Left);
            p.text(val, R::new(x, y + 18.0, w, 22.0), 13.0, false, TEXT, 0.92, Align::Left);
            y += 52.0;
        };
        row(t!("Ad", "Name"), &path.file_name().unwrap_or_default().to_string_lossy());
        if let Some((w0, h0)) = self.raw_dims() {
            let mp = (w0 as f64 * h0 as f64) / 1e6;
            let mp = if carlui_core::lang::is_tr() { format!("{mp:.1}").replace('.', ",") } else { format!("{mp:.1}") };
            row(t!("Boyutlar", "Dimensions"), &format!("{w0} × {h0}  ·  {mp} MP"));
        }
        if let Some(v) = self.video.as_ref().filter(|v| v.duration() > 0.0) {
            row(t!("Süre", "Length"), &video::clock(v.duration()));
        }
        if let Some(i) = &self.info {
            row(t!("Dosya boyutu", "File size"), &human(i.size));
            row(t!("Değiştirilme", "Modified"), &i.modified);
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
        row(t!("Tür", "Type"), &ext);
        row(t!("Konum", "Location"), &path.parent().map(|d| d.display().to_string()).unwrap_or_default());
    }

    pub(super) fn slider_pos(&self, z: f32) -> f32 {
        let (lo, hi) = (self.min_zoom(), self.max_zoom());
        if hi <= lo {
            return 0.0;
        }
        ((z / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0)
    }

    pub(super) fn slider_set(&mut self, x: f32) {
        let r = self.slider_r;
        let t = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let (lo, hi) = (self.min_zoom(), self.max_zoom());
        self.zoom_to(lo * (hi / lo).powf(t), None);
    }
}
