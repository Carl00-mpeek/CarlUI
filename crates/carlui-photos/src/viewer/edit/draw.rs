//! Düzenleyicinin çizimi: tuval, araçlar ve sağdaki panel.

use super::*;

impl Viewer {
    pub(in crate::viewer) fn paint_editor(&mut self, p: &mut Painter<A>, w: f32, h: f32, base: &Matrix3x2) {
        let vp = R::new(TOOLS_W, TOP, (w - TOOLS_W - PANEL_W).max(1.0), (h - TOP - EBOTTOM).max(1.0));
        let resized = (w, h) != self.win;
        self.win = (w, h);
        self.vp = vp;
        if let Some(ed) = self.ed.as_deref_mut() {
            let d = ed.canvas();
            if ed.dims != d {
                // Kırpma / döndürme: tuval boyutu değişti, yeniden sığdır.
                ed.dims = d;
                self.fresh = true;
            }
        }
        self.follow_cam(resized);
        self.advance();
        let xf = self.ed_xf();
        let Some(mut ed) = self.ed.take() else { return };
        ed.sync(p.rt, p.accent);

        p.fill(R::new(0.0, 0.0, w, h), 0x000000, 0.10);
        p.hit(vp, A::Ed(EdA::Canvas));
        ed.draw_canvas(p, base, vp, xf, self.cur.z);
        let space = unsafe { GetKeyState(VK_SPACE.0 as i32) } < 0;
        ed.draw_overlays(p, vp, xf, space || self.drag.is_some());
        ed.paint_tools(p, h);
        ed.paint_panel(p, R::new(w - PANEL_W, TOP, PANEL_W, (h - TOP - EBOTTOM).max(1.0)));

        // Üst çubuk.
        let by = (TOP - 36.0) / 2.0;
        Self::gbtn(p, R::new(8.0, by, 40.0, 36.0), '\u{E72B}', A::Ed(EdA::Exit), false, 1.0);
        let name = ed.e.path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let title = format!("{}{name}", if ed.e.modified { "• " } else { "" });
        let nw = p.fonts.width(&title, 14.0, true).min(w * 0.4);
        p.text(&title, R::new(56.0, 0.0, nw + 4.0, TOP), 14.0, true, TEXT, 0.95, Align::Left);
        p.text(t!("Düzenleyici", "Editor"), R::new(68.0 + nw, 0.0, 120.0, TOP), 12.0, false, TEXT, 0.5, Align::Left);
        let save_r = R::new(w - 12.0 - 104.0, by, 104.0, 36.0);
        p.button(save_r, Some('\u{E74E}'), t!("Kaydet", "Save"), A::Ed(EdA::Save), true, false);
        let mut x = save_r.x - 8.0 - 40.0;
        for (g, act, ok) in [('\u{E7A6}', EdA::Redo, !ed.e.redo.is_empty()), ('\u{E7A7}', EdA::Undo, !ed.e.undo.is_empty()), ('\u{E7AD}', EdA::Rotate, true)] {
            Self::gbtn(p, R::new(x, by, 40.0, 36.0), g, A::Ed(act), false, if ok { 1.0 } else { 0.35 });
            x -= 44.0;
        }

        // Alt çubuk.
        let bar = R::new(0.0, h - EBOTTOM, w, EBOTTOM);
        let (cw, ch) = ed.canvas();
        let info = format!("{cw} × {ch}  ·  {}", ed.e.tool.name());
        p.text(&info, R::new(TOOLS_W + 12.0, bar.y, (w * 0.5).max(10.0), EBOTTOM), 12.0, false, TEXT, 0.6, Align::Left);
        let fit_r = R::new(w - 12.0 - 32.0, bar.y + 4.0, 32.0, 32.0);
        Self::gbtn(p, fit_r, '\u{E9A6}', A::Ed(EdA::Fit), self.fit, 1.0);
        let pr = R::new(fit_r.x - 60.0, bar.y + 4.0, 56.0, 32.0);
        if p.hover(pr) {
            p.round(pr, 6.0, 0xFFFFFF, 0.08);
        }
        p.text(&format!("{}%", (self.tgt.z * 100.0).round() as i32), pr, 12.5, false, TEXT, 0.9, Align::Center);
        p.hit(pr, A::Ed(EdA::Actual));
        Self::gbtn(p, R::new(pr.x - 34.0, bar.y + 4.0, 32.0, 32.0), '\u{E710}', A::Ed(EdA::ZoomIn), false, 1.0);
        Self::gbtn(p, R::new(pr.x - 68.0, bar.y + 4.0, 32.0, 32.0), '\u{E738}', A::Ed(EdA::ZoomOut), false, 1.0);
        self.ed = Some(ed);
    }
}

impl Ed {
    /// Katman bitmap'lerini, önizlemeyi ve seçim kaplamasını GPU'yla eşitler.
    pub(super) fn sync(&mut self, rt: &ID2D1RenderTarget, accent: u32) {
        let id = rt.as_raw() as usize;
        if id != self.rt_id {
            self.gpu.clear();
            self.prev = None;
            self.sel_bmp = None;
            self.checker = None;
            self.rt_id = id;
        }
        let ids: Vec<u64> = self.e.doc.layers.iter().map(|l| l.id).collect();
        self.gpu.retain(|k, _| ids.contains(k));
        let dirty = self.dirty.take();
        for l in &self.e.doc.layers {
            match self.gpu.get_mut(&l.id) {
                Some(g) if g.w == l.w && g.h == l.h => {
                    if g.gen != l.gen {
                        let r = match dirty {
                            Some((did, r)) if did == l.id => r,
                            _ => (0, 0, l.w, l.h),
                        };
                        if !empty(r) {
                            let data = ops::premultiplied(&l.px, l.w, r);
                            let dst = D2D_RECT_U { left: r.0, top: r.1, right: r.2, bottom: r.3 };
                            let _ = unsafe { g.bmp.CopyFromMemory(Some(&dst), data.as_ptr() as _, (r.2 - r.0) * 4) };
                        }
                        g.gen = l.gen;
                    }
                }
                _ => {
                    let data = ops::premultiplied(&l.px, l.w, (0, 0, l.w, l.h));
                    if let Some(bmp) = bitmap(rt, l.w, l.h, &data) {
                        self.gpu.insert(l.id, GLayer { bmp, gen: l.gen, w: l.w, h: l.h });
                    }
                }
            }
        }

        // Ayarlama önizlemesi: değerler, katman ya da seçim değişince yeniden
        // hesaplanır; kaydırıcı sürüklenirken en çok saniyede ~10 kez.
        if self.e.adj.is_zero() {
            self.e.preview = None;
            self.prev_key = None;
        } else if let Some(l) = self.e.layer() {
            let a = self.e.adj;
            let key = (l.id, l.gen, self.e.doc.sel.as_ref().map(|m| Arc::as_ptr(m) as usize).unwrap_or(0), [a.hue, a.sat, a.light, a.contrast, a.temp].map(|v| v as i32));
            let dragging = matches!(self.op, Some(Op::Slider(_)));
            let due = !dragging || self.prev_at.is_none_or(|t| t.elapsed().as_millis() >= 90);
            if self.prev_key != Some(key) && due {
                self.e.refresh_preview();
                self.prev_key = Some(key);
                self.prev_at = Some(Instant::now());
            }
        }
        match &self.e.preview {
            Some((lid, g, px)) => {
                if self.prev.as_ref().map(|p| p.0) != Some(*g) {
                    self.prev = self.e.doc.layers.iter().find(|l| l.id == *lid).and_then(|l| bitmap(rt, l.w, l.h, &ops::premultiplied(px, l.w, (0, 0, l.w, l.h)))).map(|b| (*g, b));
                }
            }
            None => self.prev = None,
        }

        match &self.e.doc.sel {
            Some(m) => {
                let key = Arc::as_ptr(m) as usize;
                if self.sel_bmp.as_ref().map(|s| s.0) != Some(key) {
                    let (ow, oh, data) = sel_overlay(m, accent);
                    self.sel_bmp = bitmap(rt, ow, oh, &data).map(|b| (key, ow, oh, b));
                }
            }
            None => self.sel_bmp = None,
        }

        if self.checker.is_none() {
            let px: [u8; 16] = [255, 255, 255, 255, 214, 214, 214, 255, 214, 214, 214, 255, 255, 255, 255, 255];
            self.checker = bitmap(rt, 2, 2, &px).and_then(|b| {
                let props = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
                unsafe { rt.CreateBitmapBrush(&b, Some(&props), None) }.ok()
            });
        }
    }

    pub(super) fn draw_canvas(&mut self, p: &mut Painter<A>, base: &Matrix3x2, vp: R, xf: (f32, f32, f32), z: f32) {
        let (x0, y0, k) = xf;
        let (cw, ch) = self.canvas();
        let canvas = R::new(x0, y0, cw as f32 * k, ch as f32 * k);
        let dc: Option<ID2D1DeviceContext> = p.rt.cast().ok();
        // Büyütünce pikseller keskin görünsün (piksel düzeyinde boyama).
        let sharp = z >= 2.0;
        let draw = |bmp: &ID2D1Bitmap, m: &Matrix3x2, w: u32, h: u32, alpha: f32, smooth: bool| unsafe {
            p.rt.SetTransform(&mul(m, base));
            let dest = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
            match &dc {
                Some(dc) => dc.DrawBitmap(bmp, Some(&dest), alpha, if smooth { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC } else { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR }, None, None),
                None => p.rt.DrawBitmap(bmp, Some(&dest), alpha, if smooth { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR } else { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR }, None),
            }
            p.rt.SetTransform(base);
        };
        unsafe {
            p.rt.PushAxisAlignedClip(&vp.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            // Tuvalin gölgesi, sonra saydamlığı gösteren dama deseni.
            p.fill(R::new(canvas.x + 3.0, canvas.y + 4.0, canvas.w, canvas.h), 0x000000, 0.35);
            p.rt.PushAxisAlignedClip(&canvas.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            if let Some(b) = &self.checker {
                b.SetTransform(&mat(8.0, 0.0, 0.0, 8.0, canvas.x, canvas.y));
                carlui_ui::tone::literal(|| p.rt.FillRectangle(&canvas.d2d(), b));
            }
        }
        for l in &self.e.doc.layers {
            if !l.visible || l.opacity <= 0.0 {
                continue;
            }
            let bmp = match (&self.e.preview, &self.prev) {
                (Some((lid, _, _)), Some((_, b))) if *lid == l.id => Some(b),
                _ => self.gpu.get(&l.id).map(|g| &g.bmp),
            };
            if let Some(b) = bmp {
                let m = mat(k, 0.0, 0.0, k, x0 + l.x as f32 * k, y0 + l.y as f32 * k);
                draw(b, &m, l.w, l.h, l.opacity, !sharp);
            }
        }
        if let Some((_, ow, oh, b)) = &self.sel_bmp {
            let m = mat(canvas.w / *ow as f32, 0.0, 0.0, canvas.h / *oh as f32, x0, y0);
            draw(b, &m, *ow, *oh, 1.0, true);
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
        // Etkin katman tuvalden taşıyorsa sınırı kesik çizgiyle gösterilsin diye ince çerçeve.
        if let Some(l) = self.e.layer() {
            if l.x != 0 || l.y != 0 || l.w != cw || l.h != ch {
                p.outline(R::new(x0 + l.x as f32 * k, y0 + l.y as f32 * k, l.w as f32 * k, l.h as f32 * k), 0.0, p.accent, 0.7);
            }
        }
        unsafe {
            p.rt.PopAxisAlignedClip();
        }
    }

    pub(super) fn draw_overlays(&mut self, p: &mut Painter<A>, vp: R, xf: (f32, f32, f32), panning: bool) {
        let (x0, y0, k) = xf;
        let pen = |c: u32, a: f32| unsafe { p.rt.CreateSolidColorBrush(&rgb(c, a), None) }.ok();
        unsafe { p.rt.PushAxisAlignedClip(&vp.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        if let Some(Op::Marquee { start, cur, ellipse, .. }) = &self.op {
            let r = R::new(x0 + start.0.min(cur.0) * k, y0 + start.1.min(cur.1) * k, (cur.0 - start.0).abs() * k, (cur.1 - start.1).abs() * k);
            if let (Some(dark), Some(light)) = (pen(0x000000, 0.6), pen(0xFFFFFF, 0.95)) {
                unsafe {
                    if *ellipse {
                        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: r.x + r.w / 2.0, y: r.y + r.h / 2.0 }, radiusX: r.w / 2.0, radiusY: r.h / 2.0 };
                        p.rt.DrawEllipse(&e, &dark, 3.0, None);
                        p.rt.DrawEllipse(&e, &light, 1.0, None);
                    } else {
                        p.rt.DrawRectangle(&r.d2d(), &dark, 3.0, None);
                        p.rt.DrawRectangle(&r.d2d(), &light, 1.0, None);
                    }
                }
            }
        }
        // Fırça imleci: gerçek boyutta daire.
        if matches!(self.e.tool, Tool::Brush | Tool::Eraser) && !panning && vp.contains(p.mouse) {
            let rad = (self.e.size / 2.0 * k).max(1.5);
            let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: p.mouse.0, y: p.mouse.1 }, radiusX: rad, radiusY: rad };
            if let (Some(dark), Some(light)) = (pen(0x000000, 0.55), pen(0xFFFFFF, 0.9)) {
                unsafe {
                    p.rt.DrawEllipse(&e, &dark, 2.5, None);
                    p.rt.DrawEllipse(&e, &light, 1.0, None);
                }
            }
        }
        unsafe { p.rt.PopAxisAlignedClip() };

        // Yapay zekâ işi sürüyor: tuvalin altında ilerleme kartı.
        if let Some(j) = &self.e.ai {
            let (stage, frac) = j.state.lock().map(|s| (s.stage.clone(), s.frac)).unwrap_or_default();
            let stage = if stage.is_empty() { t!("Hazırlanıyor…", "Preparing…").to_string() } else { stage };
            let r = R::new(vp.x + vp.w / 2.0 - 170.0, vp.bottom() - 84.0, 340.0, 68.0);
            p.round(r, 10.0, 0x1C1C20, 0.94);
            p.outline(r, 10.0, 0xFFFFFF, 0.10);
            p.text(&format!("{stage}  {}%", (frac * 100.0).round() as i32), R::new(r.x + 16.0, r.y + 8.0, r.w - 110.0, 26.0), 13.0, false, TEXT, 0.92, Align::Left);
            p.bar(R::new(r.x + 16.0, r.y + 44.0, r.w - 120.0, 6.0), frac, p.accent);
            p.button(R::new(r.right() - 96.0, r.y + 18.0, 82.0, 32.0), None, t!("Vazgeç", "Cancel"), A::Ed(EdA::Ai), true, false);
        }
        if let Some((s, t)) = &self.e.toast {
            let el = t.elapsed().as_secs_f32();
            if el < 3.2 {
                let a = (3.2 - el).min(0.3) / 0.3;
                let tw = p.fonts.width(s, 13.0, false).min(vp.w - 40.0);
                let r = R::new(vp.x + vp.w / 2.0 - tw / 2.0 - 18.0, vp.y + 14.0, tw + 36.0, 36.0);
                p.round(r, 8.0, 0x1C1C20, 0.94 * a);
                p.outline(r, 8.0, 0xFFFFFF, 0.10 * a);
                p.text(s, r, 13.0, false, TEXT, 0.95 * a, Align::Center);
            }
        }
    }

    pub(super) fn paint_tools(&mut self, p: &mut Painter<A>, h: f32) {
        let bar = R::new(0.0, TOP, TOOLS_W, (h - TOP - EBOTTOM).max(1.0));
        p.fill(bar, 0xFFFFFF, 0.03);
        let mut y = bar.y + 6.0;
        for t in Tool::ALL {
            let r = R::new(6.0, y, 40.0, 38.0);
            let on = self.e.tool == t;
            if on {
                p.round(r, 6.0, p.accent, 0.28);
                p.round(R::new(2.0, r.y + 10.0, 3.0, r.h - 20.0), 1.5, p.accent, 1.0);
            }
            Viewer::gbtn(p, r, t.glyph(), A::Ed(EdA::Tool(t)), false, 1.0);
            y += 41.0;
        }
        // Geçerli renk.
        let r = R::new(10.0, y + 10.0, 32.0, 32.0);
        let c = self.e.color;
        carlui_ui::tone::literal(|| p.round(r, 6.0, c, 1.0));
        p.outline(r, 6.0, 0xFFFFFF, if p.hover(r) { 0.7 } else { 0.35 });
        p.hit(r, A::Ed(EdA::Color));
    }

    pub(super) fn header(p: &mut Painter<A>, x: f32, y: f32, w: f32, s: &str) -> f32 {
        p.text(s, R::new(x, y, w, 22.0), 13.5, true, TEXT, 0.95, Align::Left);
        y + 28.0
    }

    pub(super) fn slider(&mut self, p: &mut Painter<A>, x: f32, y: f32, w: f32, label: &str, prm: P, txt: String) -> f32 {
        let v = self.e.get(prm);
        p.text(label, R::new(x, y, w * 0.65, 18.0), 12.5, false, TEXT, 0.8, Align::Left);
        p.text(&txt, R::new(x + w * 0.35, y, w * 0.65, 18.0), 12.5, false, TEXT, 0.55, Align::Right);
        let track = R::new(x + 6.0, y + 27.0, w - 12.0, 4.0);
        let t = slider_t(prm, v);
        p.round(track, 2.0, 0xFFFFFF, 0.16);
        let from: f32 = if centered(prm) { 0.5 } else { 0.0 };
        let (a, b) = (from.min(t), from.max(t));
        if b > a {
            p.round(R::new(track.x + track.w * a, track.y, track.w * (b - a), track.h), 2.0, p.accent, 0.95);
        }
        let hit = R::new(x, y + 16.0, w, 24.0);
        let hv = p.hover(hit) || matches!(self.op, Some(Op::Slider(q)) if q == prm);
        p.knob(track.x + track.w * t, track.y + 2.0, if hv { 7.5 } else { 6.5 });
        p.hit(hit, A::Ed(EdA::Slider(prm)));
        self.sliders.push((prm, track));
        y + 44.0
    }

    /// Bir satırda eşit genişlikte düğmeler.
    pub(super) fn buttons(p: &mut Painter<A>, x: f32, y: f32, w: f32, items: &[(Option<char>, &str, EdA, bool)]) -> f32 {
        let n = items.len() as f32;
        let bw = (w - 6.0 * (n - 1.0)) / n;
        for (i, (g, label, act, on)) in items.iter().enumerate() {
            p.button(R::new(x + i as f32 * (bw + 6.0), y, bw, 30.0), *g, label, A::Ed(act.clone()), *on, false);
        }
        y + 36.0
    }

    pub(super) fn paint_panel(&mut self, p: &mut Painter<A>, panel: R) {
        self.panel = panel;
        self.sliders.clear();
        p.fill(panel, 0xFFFFFF, 0.03);
        p.fill(R::new(panel.x, panel.y, 1.0, panel.h), 0xFFFFFF, 0.08);
        let first_hit = p.hits.len();
        unsafe { p.rt.PushAxisAlignedClip(&panel.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        let x = panel.x + 16.0;
        let iw = panel.w - 32.0;
        let top = panel.y + 14.0 - self.scroll;
        let mut y = top;

        // Araç ve ayarları.
        let tool = self.e.tool;
        y = Self::header(p, x, y, iw, tool.name());
        for line in carlui_ui::paint::wrap(tool.hint(), iw, |s| p.fonts.width(s, 12.0, false)) {
            p.text(&line, R::new(x, y, iw, 17.0), 12.0, false, TEXT, 0.6, Align::Left);
            y += 17.0;
        }
        y += 8.0;
        if matches!(tool, Tool::Brush | Tool::Eraser) {
            let s = self.e.size;
            y = self.slider(p, x, y, iw, t!("Boyut", "Size"), P::Size, format!("{} px", s as i32));
            let hd = self.e.hardness;
            y = self.slider(p, x, y, iw, t!("Sertlik", "Hardness"), P::Hardness, format!("{}%", hd as i32));
            let op = self.e.opacity;
            y = self.slider(p, x, y, iw, t!("Opaklık", "Opacity"), P::Opacity, format!("{}%", op as i32));
        }
        if matches!(tool, Tool::Wand | Tool::MagicEraser | Tool::Recolor) {
            let tl = self.e.tol;
            y = self.slider(p, x, y, iw, t!("Tolerans", "Tolerance"), P::Tol, format!("{}", tl as i32));
            p.toggle(x, y, t!("Yalnızca bitişik alan", "Contiguous only"), self.e.contiguous, A::Ed(EdA::Contig));
            y += 34.0;
        }
        if matches!(tool, Tool::Brush | Tool::Recolor | Tool::Picker) {
            let sz = 19.0;
            for (i, c) in SWATCHES.iter().enumerate() {
                let r = R::new(x + i as f32 * (sz + 4.0), y, sz, sz);
                carlui_ui::tone::literal(|| p.round(r, 4.0, *c, 1.0));
                let sel = self.e.color == *c;
                p.outline(r, 4.0, if sel { p.accent } else { 0xFFFFFF }, if sel { 1.0 } else if p.hover(r) { 0.6 } else { 0.2 });
                p.hit(r, A::Ed(EdA::Swatch(*c)));
            }
            let r = R::new(x + 10.0 * (sz + 4.0), y, sz + 8.0, sz);
            Viewer::gbtn(p, r, '\u{E790}', A::Ed(EdA::Color), false, 1.0);
            y += sz + 14.0;
        }
        y += 6.0;

        // Seçim.
        let has_sel = self.e.doc.sel.is_some();
        y = Self::header(p, x, y, iw, t!("Seçim", "Selection"));
        y = Self::buttons(p, x, y, iw, &[(None, t!("Tümü", "All"), EdA::SelAll, true), (None, t!("Kaldır", "None"), EdA::Deselect, has_sel), (None, t!("Ters çevir", "Invert"), EdA::Invert, true)]);
        y = Self::buttons(p, x, y, iw, &[(None, t!("Sil", "Delete"), EdA::DelSel, has_sel), (None, t!("Katmana", "To layer"), EdA::SelLayer, has_sel), (None, t!("Kırp", "Crop"), EdA::Crop, has_sel)]);
        y = Self::buttons(p, x, y, iw, &[(None, t!("Kenarı yumuşat", "Feather edge"), EdA::Feather, has_sel)]);
        y += 10.0;

        // Ayarlamalar.
        y = Self::header(p, x, y, iw, if has_sel { t!("Ayarlamalar (seçili alan)", "Adjustments (selection)") } else { t!("Ayarlamalar", "Adjustments") });
        let a = self.e.adj;
        let sign = |v: f32| if v > 0.0 { format!("+{}", v as i32) } else { format!("{}", v as i32) };
        y = self.slider(p, x, y, iw, t!("Ton", "Hue"), P::Hue, format!("{}°", sign(a.hue)));
        y = self.slider(p, x, y, iw, t!("Doygunluk", "Saturation"), P::Sat, sign(a.sat));
        y = self.slider(p, x, y, iw, t!("Parlaklık", "Lightness"), P::Light, sign(a.light));
        y = self.slider(p, x, y, iw, t!("Karşıtlık", "Contrast"), P::Contrast, sign(a.contrast));
        y = self.slider(p, x, y, iw, t!("Sıcaklık", "Temperature"), P::Temp, sign(a.temp));
        let any = !a.is_zero();
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E73E}'), t!("Uygula", "Apply"), EdA::Apply, any), (None, t!("Sıfırla", "Reset"), EdA::Reset, any)]);
        y += 10.0;

        // Yapay zekâ.
        y = Self::header(p, x, y, iw, t!("Yapay zekâ", "AI"));
        let busy = self.e.ai.is_some();
        let label = if busy { t!("Arka plan siliniyor… (vazgeç)", "Removing background… (cancel)") } else { t!("Arka planı sil", "Remove background") };
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E945}'), label, EdA::Ai, true)]);
        let hint = t!("Etkin katmandaki konuyu ayırır, arka planı saydam yapar.", "Keeps the subject of the active layer, makes the rest transparent.");
        for line in carlui_ui::paint::wrap(hint, iw, |s| p.fonts.width(s, 11.5, false)) {
            p.text(&line, R::new(x, y, iw, 16.0), 11.5, false, TEXT, 0.5, Align::Left);
            y += 16.0;
        }
        y += 14.0;

        // Katmanlar.
        y = Self::header(p, x, y, iw, t!("Katmanlar", "Layers"));
        let lo = (self.e.get(P::LayerOpacity)) as i32;
        y = self.slider(p, x, y, iw, t!("Katman opaklığı", "Layer opacity"), P::LayerOpacity, format!("{lo}%"));
        let n = self.e.doc.layers.len();
        for i in (0..n).rev() {
            let l = &self.e.doc.layers[i];
            let row = R::new(x - 6.0, y, iw + 12.0, 48.0);
            let act = i == self.e.doc.active;
            if act {
                p.round(row, 6.0, p.accent, 0.22);
            } else if p.hover(row) {
                p.round(row, 6.0, 0xFFFFFF, 0.06);
            }
            p.hit(row, A::Ed(EdA::Layer(i)));
            // Küçük resim.
            let tb = R::new(x + 32.0, y + 6.0, 36.0, 36.0);
            carlui_ui::tone::literal(|| p.fill(tb, 0x8A8A8A, 1.0));
            if let Some(g) = self.gpu.get(&l.id) {
                let s = (tb.w / l.w as f32).min(tb.h / l.h as f32);
                let (dw, dh) = (l.w as f32 * s, l.h as f32 * s);
                let d = R::new(tb.x + (tb.w - dw) / 2.0, tb.y + (tb.h - dh) / 2.0, dw, dh);
                unsafe { p.rt.DrawBitmap(&g.bmp, Some(&d.d2d()), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
            }
            p.outline(tb, 0.0, 0xFFFFFF, 0.15);
            p.text(&l.name, R::new(tb.right() + 10.0, y, iw - 84.0, 48.0), 12.5, act, TEXT, if l.visible { 0.92 } else { 0.45 }, Align::Left);
            Viewer::gbtn(p, R::new(x - 2.0, y + 10.0, 30.0, 28.0), '\u{E7B3}', A::Ed(EdA::Vis(i)), false, if l.visible { 1.0 } else { 0.3 });
            y += 50.0;
        }
        y += 6.0;
        let ai = self.e.doc.active;
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E710}'), t!("Yeni", "New"), EdA::New, true), (None, t!("Çoğalt", "Duplicate"), EdA::Dup, true), (None, t!("Sil", "Delete"), EdA::DelLayer, n > 1)]);
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E74A}'), t!("Üste", "Up"), EdA::Up, ai + 1 < n), (Some('\u{E74B}'), t!("Alta", "Down"), EdA::Down, ai > 0), (None, t!("Birleştir", "Merge"), EdA::Merge, ai > 0)]);
        y = Self::buttons(p, x, y, iw, &[(Some('\u{E8B9}'), t!("Resim ekle…", "Add image…"), EdA::Import, true)]);
        y += 10.0;

        unsafe { p.rt.PopAxisAlignedClip() };
        self.content_h = y - top;
        let max = (self.content_h - panel.h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
        // Paneldeki tıklama alanları panelin dışına (kaydırılıp gizlenen kısım) taşmasın.
        let hits = &mut p.hits[first_hit..];
        for (r, _) in hits.iter_mut() {
            let (t, b) = (r.y.max(panel.y), r.bottom().min(panel.bottom()));
            r.y = t;
            r.h = (b - t).max(0.0);
        }
        // Kaydırma çubuğu.
        if max > 0.0 {
            let th = (panel.h * panel.h / self.content_h).max(30.0);
            let ty = panel.y + (panel.h - th) * (self.scroll / max);
            p.round(R::new(panel.right() - 5.0, ty, 3.0, th), 1.5, 0xFFFFFF, 0.25);
        }
    }
}
