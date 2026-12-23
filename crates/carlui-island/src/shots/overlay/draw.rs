//! Düzenleyicinin çizimi: kare, işaretler, araç çubuğu ve QR düğmeleri.

use super::*;
use carlui_core::corner;

impl Overlay {
    pub fn redraw(&mut self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub(super) fn ensure_target(&mut self) -> Result<()> {
        if self.canvas.is_some() {
            return Ok(());
        }
        let (w, h) = self.win_size();
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let dib = Dib::new(w as i32, h as i32)?;
        unsafe {
            let dc = self.factory.CreateDCRenderTarget(&props)?;
            dc.BindDC(dib.dc, &RECT { left: 0, top: 0, right: dib.w, bottom: dib.h })?;
            let rt: ID2D1RenderTarget = dc.cast()?;
            let bmp = Self::bitmap(&rt, &self.frame)?;
            self.canvas = Some(Canvas { rt, bmp, dib });
        }
        Ok(())
    }

    /// Çizilen kareyi pencereye kopyalar.
    pub(super) unsafe fn present(&self) -> Result<()> {
        let Some(c) = &self.canvas else { return Ok(()) };
        let wdc = GetDC(self.hwnd);
        let r = BitBlt(wdc, 0, 0, c.dib.w, c.dib.h, c.dib.dc, 0, 0, SRCCOPY);
        ReleaseDC(self.hwnd, wdc);
        r
    }

    pub(super) unsafe fn bitmap(rt: &ID2D1RenderTarget, f: &Frame) -> Result<ID2D1Bitmap> {
        rt.CreateBitmap(
            D2D_SIZE_U { width: f.w, height: f.h },
            Some(f.px.as_ptr() as *const _),
            f.w * 4,
            &D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0 },
        )
    }

    /// Çizimleri (resim koordinatında) verilen hedefe çizer.
    pub(super) unsafe fn draw_marks(&self, rt: &ID2D1RenderTarget, caret: bool) -> Result<()> {
        for (i, m) in self.marks.iter().enumerate() {
            match m {
                Mark::Stroke { pts, color, width } => {
                    let b = rt.CreateSolidColorBrush(&col(COLORS[*color], 1.0), None)?;
                    if pts.len() == 1 {
                        let p = D2D_POINT_2F { x: pts[0].0, y: pts[0].1 };
                        rt.FillEllipse(&D2D1_ELLIPSE { point: p, radiusX: width / 2.0, radiusY: width / 2.0 }, &b);
                    }
                    for w in pts.windows(2) {
                        rt.DrawLine(D2D_POINT_2F { x: w[0].0, y: w[0].1 }, D2D_POINT_2F { x: w[1].0, y: w[1].1 }, &b, *width, self.round.as_ref());
                    }
                }
                Mark::Text { x, y, s, color, size } => {
                    let fmt = self.dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, *size, w!("tr-tr"))?;
                    let text = wide(s);
                    let (r, bt) = self.text_box(*x, *y, s, *size);
                    // Okunsun diye hafif gölge.
                    let sh = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.55 }, None)?;
                    rt.DrawText(&text, &fmt, &rect(x + 1.5, y + 1.5, r + 400.0, bt + 4.0), &sh, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    let b = rt.CreateSolidColorBrush(&col(COLORS[*color], 1.0), None)?;
                    rt.DrawText(&text, &fmt, &rect(*x, *y, r + 400.0, bt + 4.0), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    if caret && self.typing == Some(i) {
                        rt.FillRectangle(&rect(r + 1.0, y + size * 0.15, r + 3.0, bt - size * 0.1), &b);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn paint(&mut self) {
        if let Err(e) = self.paint_inner() {
            carlui_core::warn!("ekran görüntüsü çizilemedi: {e}");
            self.canvas = None;
        }
        unsafe {
            let _ = ValidateRect(self.hwnd, None);
        }
    }

    pub(super) fn paint_inner(&mut self) -> Result<()> {
        self.ensure_target()?;
        let Some((rt, bmp)) = self.canvas.as_ref().map(|c| (c.rt.clone(), c.bmp.clone())) else { return Ok(()) };
        let s = self.s;
        let (ww, wh) = self.win_size();
        let (iw, ih) = (self.frame.w as f32 * self.k, self.frame.h as f32 * self.k);
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F { r: 0.05, g: 0.05, b: 0.06, a: 1.0 }));
            let img = rect(self.ox, self.oy, self.ox + iw, self.oy + ih);
            rt.DrawBitmap(&bmp, Some(&img), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            let dim = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.45 }, None)?;
            let white = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.95 }, None)?;
            if self.text.is_some() {
                self.buttons.clear();
                self.paint_text(&rt, img)?;
                self.pointer(&rt)?;
                rt.EndDraw(None, None)?;
                self.present()?;
                return Ok(());
            }
            let sel = self.sel_norm().filter(|(a, b, c, d)| c - a >= 1.0 && d - b >= 1.0);
            match sel {
                None => {
                    // Kısayol ipucu yazısı yok (sade görünüm).
                    rt.FillRectangle(&img, &dim);
                }
                Some((a, b, c, d)) => {
                    let (l, t) = self.to_win(a, b);
                    let (r, btm) = self.to_win(c, d);
                    rt.FillRectangle(&rect(img.left, img.top, img.right, t), &dim);
                    rt.FillRectangle(&rect(img.left, btm, img.right, img.bottom), &dim);
                    rt.FillRectangle(&rect(img.left, t, l, btm), &dim);
                    rt.FillRectangle(&rect(r, t, img.right, btm), &dim);
                    // Çizimler resim koordinatında, seçime kırpılarak.
                    rt.PushAxisAlignedClip(&rect(l, t, r, btm), D2D1_ANTIALIAS_MODE_ALIASED);
                    rt.SetTransform(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: self.ox, M32: self.oy });
                    self.draw_marks(&rt, true)?;
                    rt.SetTransform(&Matrix3x2::identity());
                    rt.PopAxisAlignedClip();
                    rt.DrawRectangle(&rect(l - 0.5, t - 0.5, r + 0.5, btm + 0.5), &white, 1.5 * s, None);
                    // Köşe tutamakları
                    for (hx, hy) in [(l, t), (r, t), (l, btm), (r, btm)] {
                        rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: hx, y: hy }, radiusX: 4.0 * s, radiusY: 4.0 * s }, &white);
                    }
                    let size = format!("{} × {}", (c - a).round(), (d - b).round());
                    self.label(&rt, &size, l + 40.0 * s, (t - 18.0 * s).max(16.0 * s), false)?;
                    if self.drag.is_none() {
                        // Araç çubuğu seçimin ortasındaki monitörde kalsın (ekranlar arası boşluğa düşmesin).
                        let m = if self.editing.is_some() { rect(0.0, 0.0, ww, wh) } else {
                            let m = self.mon_at((a + c) / 2.0, (b + d) / 2.0);
                            let (ml, mt) = self.to_win(m.left, m.top);
                            let (mr, mb) = self.to_win(m.right, m.bottom);
                            rect(ml, mt, mr, mb)
                        };
                        self.toolbar(&rt, l, t, r, btm, m)?;
                    } else {
                        self.buttons.clear();
                    }
                }
            }
            self.pointer(&rt)?;
            rt.EndDraw(None, None)?;
            self.present()?;
        }
        Ok(())
    }

    /// Windows'un imleci oyuna kilitliyse artı biçimli kendi imlecimiz.
    unsafe fn pointer(&self, rt: &ID2D1RenderTarget) -> Result<()> {
        if !mouse::OWN.load(Ordering::Relaxed) {
            return Ok(());
        }
        let mut p = POINT::default();
        (p.x, p.y) = mouse::pos();
        let _ = ScreenToClient(self.hwnd, &mut p);
        let (x, y, r) = (p.x as f32 + 0.5, p.y as f32 + 0.5, (10.0 * self.s).round());
        for (c, grow) in [(0.0, 1.0), (1.0, 0.0)] {
            let brush = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: c, g: c, b: c, a: 0.95 }, None)?;
            let w = 0.5 + grow;
            rt.FillRectangle(&rect(x - r - grow, y - w, x + r + grow, y + w), &brush);
            rt.FillRectangle(&rect(x - w, y - r - grow, x + w, y + r + grow), &brush);
        }
        Ok(())
    }

    /// Metin seçme kipi: ekran hafifçe kararır, okunan kelimeler belli belirsiz
    /// birer kutu, seçilenler vurgu renginde; üstte kısa bir ipucu.
    pub(super) unsafe fn paint_text(&self, rt: &ID2D1RenderTarget, img: D2D_RECT_F) -> Result<()> {
        let Some(tm) = self.text.as_ref() else { return Ok(()) };
        let s = self.s;
        // Alanın dışı, alan seçimindeki gibi karanlık; içi çok hafif.
        let dim = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.45 }, None)?;
        let soft = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.12 }, None)?;
        let (al, at) = self.to_win(tm.area.0, tm.area.1);
        let (ar, ab) = self.to_win(tm.area.2, tm.area.3);
        rt.FillRectangle(&rect(img.left, img.top, img.right, at), &dim);
        rt.FillRectangle(&rect(img.left, ab, img.right, img.bottom), &dim);
        rt.FillRectangle(&rect(img.left, at, al, ab), &dim);
        rt.FillRectangle(&rect(ar, at, img.right, ab), &dim);
        rt.FillRectangle(&rect(al, at, ar, ab), &soft);
        let white = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.9 }, None)?;
        rt.DrawRectangle(&rect(al - 0.5, at - 0.5, ar + 0.5, ab + 0.5), &white, 1.5 * s, None);
        let faint = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }, None)?;
        let accent = rt.CreateSolidColorBrush(&col((10, 132, 255), 0.38), None)?;
        let edge = rt.CreateSolidColorBrush(&col((10, 132, 255), 0.9), None)?;
        let mut chosen = vec![false; tm.words.len()];
        for &i in &tm.chosen {
            if let Some(c) = chosen.get_mut(i) {
                *c = true;
            }
        }
        for (w, on) in tm.words.iter().zip(&chosen) {
            let (l, t) = self.to_win(w.r.0 - 2.0, w.r.1 - 2.0);
            let (r, b) = self.to_win(w.r.2 + 2.0, w.r.3 + 2.0);
            let rr = D2D1_ROUNDED_RECT { rect: rect(l, t, r, b), radiusX: corner::SMALL * s, radiusY: corner::SMALL * s };
            rt.FillRoundedRectangle(&rr, if *on { &accent } else { &faint });
        }
        if let Some((a, b, c, d)) = tm.rect {
            let (l, t) = self.to_win(a.min(c), b.min(d));
            let (r, btm) = self.to_win(a.max(c), b.max(d));
            rt.DrawRectangle(&rect(l, t, r, btm), &edge, 1.0 * s, None);
        }
        let n = tm.chosen.len();
        let hint = if let Some(e) = &tm.error {
            e.clone()
        } else if tm.pending > 0 && tm.words.is_empty() {
            t!("Yazılar okunuyor…", "Reading text…").to_string()
        } else if tm.words.is_empty() {
            t!("Alanda yazı bulunamadı", "No text in this area").to_string()
        } else if n == 0 {
            // Kısayol ipucu yok (sade görünüm).
            String::new()
        } else {
            t!(format!("{n} kelime"), format!("{n} words"))
        };
        // İpucu alanın üstünde (yer yoksa altında), alanın ekranından taşmadan.
        let m = self.mon_at((tm.area.0 + tm.area.2) / 2.0, (tm.area.1 + tm.area.3) / 2.0);
        let (_, mt) = self.to_win(m.left, m.top);
        let above = at - 20.0 * s;
        let cy = if above > mt + 14.0 * s { above } else { ab + 20.0 * s };
        self.label(rt, &hint, (al + ar) / 2.0, cy, false)
    }

    /// Koyu hap üzerinde ortalanmış kısa yazı.
    pub(super) unsafe fn label(&self, rt: &ID2D1RenderTarget, text: &str, cx: f32, cy: f32, big: bool) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let s = self.s;
        let size = if big { 14.0 } else { 12.0 } * s;
        let fmt = self.dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr"))?;
        let (r, b) = self.text_box(0.0, 0.0, text, size);
        let (pw, ph) = (r + 26.0 * s, b + 12.0 * s);
        let bg = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.1, g: 0.1, b: 0.12, a: 0.88 }, None)?;
        let box_ = rect(cx - pw / 2.0, cy - ph / 2.0, cx + pw / 2.0, cy + ph / 2.0);
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: box_, radiusX: corner::at(pw, ph, s), radiusY: corner::at(pw, ph, s) }, &bg);
        let fg = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.95 }, None)?;
        rt.DrawText(&wide(text), &fmt, &rect(box_.left + 13.0 * s, box_.top + 6.0 * s, box_.right, box_.bottom), &fg, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        Ok(())
    }

    /// `m`: araç çubuğunun içinde kalacağı monitör (pencere koordinatı).
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn toolbar(&mut self, rt: &ID2D1RenderTarget, l: f32, t: f32, r: f32, b: f32, m: D2D_RECT_F) -> Result<()> {
        let s = self.s;
        let bs = 32.0 * s;
        let gap = 2.0 * s;
        // (düğme, simge, ⋯ ile açılan ek düğme mi)
        let mut items: Vec<(Btn, char, bool)> = vec![
            (Btn::Tool(Tool::Select), '\u{E7A8}', false),
            (Btn::Tool(Tool::Pen), '\u{EDFB}', false),
            (Btn::Tool(Tool::Text), '\u{E8D2}', false),
            (Btn::Tool(Tool::Eraser), '\u{E75C}', false),
            (Btn::Undo, '\u{E7A7}', false),
            // Tek renk düğmesi: tıkladıkça sıradaki renge geçer.
            (Btn::Color(self.color), ' ', false),
            (Btn::TextSel, '\u{E8B3}', false),
            (Btn::Copy, '\u{E8C8}', false),
            (Btn::Save, '\u{E74E}', false),
        ];
        // Az kullanılanlar ⋯ ile açılır (yazıyı kopyala, çevir, kaydet).
        // Açılırken/kapanırken de çizilir: yer more_p oranında açılır, düğmeler belirir.
        let p = self.more_p;
        if p > 0.0 {
            items.push((Btn::Ocr, '\u{EA37}', true));
            items.push((Btn::Translate, '\u{F2B7}', true));
            // Düzenlenen eski bir resimde kaydedilecek canlı ekran yok.
            if self.editing.is_none() {
                items.push((Btn::Record, '\u{E714}', true));
            }
        }
        items.push((Btn::More, if self.more { '\u{E76B}' } else { '\u{E712}' }, false));
        items.push((Btn::Close, '\u{E711}', false));
        let seps = 2.0 * 10.0 * s;
        let span: f32 = items.iter().map(|it| if it.2 { p } else { 1.0 } * (bs + gap)).sum();
        let tw = span - gap + 16.0 * s + seps;
        let th = bs + 12.0 * s;
        let mut x = ((l + r) / 2.0 - tw / 2.0).clamp(m.left + 8.0 * s, (m.right - tw - 8.0 * s).max(m.left + 8.0 * s));
        let mut y = b + 10.0 * s;
        if y + th > m.bottom - 8.0 * s {
            y = t - th - 10.0 * s;
        }
        if y < m.top + 8.0 * s {
            y = b - th - 10.0 * s;
        }
        let bg = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.11, g: 0.11, b: 0.13, a: 0.94 }, None)?;
        let edge = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.12 }, None)?;
        let bar = rect(x, y, x + tw, y + th);
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bar, radiusX: corner::at(tw, th, s), radiusY: corner::at(tw, th, s) }, &bg);
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bar, radiusX: corner::at(tw, th, s), radiusY: corner::at(tw, th, s) }, &edge, 1.0, None);
        let icons = self
            .dw
            .CreateTextFormat(carlui_core::os::icon_font_w(), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 16.0 * s, w!("tr-tr"))
            .or_else(|_| self.dw.CreateTextFormat(w!("Segoe MDL2 Assets"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 16.0 * s, w!("tr-tr")))?;
        icons.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        icons.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let fg = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.92 }, None)?;
        let dimfg = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.35 }, None)?;
        let on = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.18 }, None)?;
        let hov = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.09 }, None)?;
        self.buttons.clear();
        x += 8.0 * s;
        y += 6.0 * s;
        rt.PushAxisAlignedClip(&bar, D2D1_ANTIALIAS_MODE_ALIASED);
        for (i, (btn, glyph, extra)) in items.iter().enumerate() {
            let w = if *extra { p } else { 1.0 };
            // Ek düğme yuvasının ortasından açılır; saydamlığı da onunla gelir.
            let ox = if *extra { (bs * w - bs) / 2.0 } else { 0.0 };
            fg.SetOpacity(w);
            dimfg.SetOpacity(w);
            if i == 5 || i == 6 {
                rt.FillRectangle(&rect(x + 3.0 * s, y + 8.0 * s, x + 4.0 * s, y + bs - 8.0 * s), &edge);
                x += 10.0 * s;
            }
            let br = rect(x + ox, y, x + ox + bs, y + bs);
            let active = matches!(btn, Btn::Tool(t) if *t == self.tool) || matches!(btn, Btn::Color(c) if *c == self.color);
            let rr = D2D1_ROUNDED_RECT { rect: br, radiusX: corner::CONTROL * s, radiusY: corner::CONTROL * s };
            if active && !matches!(btn, Btn::Color(_)) {
                rt.FillRoundedRectangle(&rr, &on);
            } else if self.hover == Some(*btn) && w >= 1.0 {
                rt.FillRoundedRectangle(&rr, &hov);
            }
            match btn {
                Btn::Color(c) => {
                    let cb = rt.CreateSolidColorBrush(&col(COLORS[*c], 1.0), None)?;
                    let rad = if active { 9.0 } else { 7.0 } * s;
                    let p = D2D_POINT_2F { x: x + bs / 2.0, y: y + bs / 2.0 };
                    if active {
                        rt.DrawEllipse(&D2D1_ELLIPSE { point: p, radiusX: rad + 3.0 * s, radiusY: rad + 3.0 * s }, &fg, 1.5 * s, None);
                    }
                    rt.FillEllipse(&D2D1_ELLIPSE { point: p, radiusX: rad, radiusY: rad }, &cb);
                }
                _ => {
                    let g: Vec<u16> = carlui_core::os::glyph(*glyph).to_string().encode_utf16().collect();
                    let usable = !matches!(btn, Btn::Undo) || !self.marks.is_empty();
                    rt.DrawText(&g, &icons, &br, if usable { &fg } else { &dimfg }, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
            if w >= 0.5 {
                self.buttons.push((*btn, br));
            }
            x += (bs + gap) * w;
        }
        rt.PopAxisAlignedClip();
        fg.SetOpacity(1.0);
        if !self.qr.is_empty() {
            self.qr_pills(rt, bar, m)?;
        }
        // Üstüne gelinen düğmenin adı.
        if let Some((b, r)) = self.hover.and_then(|h| self.buttons.iter().find(|x| x.0 == h && !matches!(x.0, Btn::Qr(..)))).copied() {
            let name = match b {
                Btn::Tool(Tool::Pen) => t!("Kalem (P)", "Pen (P)"),
                Btn::Tool(Tool::Text) => t!("Yazı (T)", "Text (T)"),
                Btn::Tool(Tool::Eraser) => t!("Silgi (E)", "Eraser (E)"),
                Btn::Tool(Tool::Select) => t!("Alan seç / kırp (C)", "Select / crop (C)"),
                Btn::Undo => t!("Geri al (Ctrl+Z)", "Undo (Ctrl+Z)"),
                Btn::Color(_) => t!("Renk (tıkla: değiştir)", "Color (click to change)"),
                Btn::More => if self.more { t!("Daha az", "Less") } else { t!("Diğer: yazıyı kopyala, çevir, kaydet", "More: copy text, translate, record") },
                Btn::Copy => t!("Kopyala (Ctrl+C)", "Copy (Ctrl+C)"),
                Btn::TextSel => t!("Metni seç (X)", "Select text (X)"),
                Btn::Ocr => t!("Yazıyı kopyala (Ctrl+T)", "Copy text (Ctrl+T)"),
                Btn::Translate => t!("Çevir (Ctrl+Shift+T)", "Translate (Ctrl+Shift+T)"),
                Btn::Record => t!("Alanı videoya kaydet (Ctrl+R)", "Record this area (Ctrl+R)"),
                Btn::Save => if self.editing.is_some() { t!("Kaydet (Ctrl+S)", "Save (Ctrl+S)") } else { t!("Masaüstüne kaydet (Ctrl+S)", "Save to desktop (Ctrl+S)") },
                Btn::Close => t!("Kapat (Esc)", "Close (Esc)"),
                Btn::Qr(..) => "",
            };
            let above = r.top - 22.0 * s;
            self.label(rt, name, (r.left + r.right) / 2.0, if above > 10.0 { above } else { r.bottom + 22.0 * s }, false)?;
        }
        Ok(())
    }

    /// Bulunan QR kodları: araç çubuğunun altında (yer yoksa üstünde) birer
    /// hap; türü ve önizlemesi, yanında türe göre düğmeler (bkz. `qr::Qr::actions`).
    pub(super) unsafe fn qr_pills(&mut self, rt: &ID2D1RenderTarget, bar: D2D_RECT_F, m: D2D_RECT_F) -> Result<()> {
        let s = self.s;
        let (ph, size, gap) = (40.0 * s, 13.0 * s, 6.0 * s);
        let items: Vec<(String, Vec<(qr::Act, &str)>)> = self.qr.iter().take(3).map(|q| (q.title(), q.actions())).collect();
        let need = items.len() as f32 * (ph + gap);
        let below = bar.bottom + 8.0 * s + need <= m.bottom - 8.0 * s;
        let mut y = if below { bar.bottom + 8.0 * s } else { bar.top - 8.0 * s - ph };
        let fmt = self.dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr"))?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let centered = self.dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("tr-tr"))?;
        centered.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        centered.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        let icons = self
            .dw
            .CreateTextFormat(carlui_core::os::icon_font_w(), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 16.0 * s, w!("tr-tr"))
            .or_else(|_| self.dw.CreateTextFormat(w!("Segoe MDL2 Assets"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 16.0 * s, w!("tr-tr")))?;
        icons.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        icons.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let bg = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.11, g: 0.11, b: 0.13, a: 0.94 }, None)?;
        let edge = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.12 }, None)?;
        let fg = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.92 }, None)?;
        let btn = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.12 }, None)?;
        let hov = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.22 }, None)?;
        // Carl Vault düğmesi kasanın mor vurgusuyla öne çıksın.
        let vault = rt.CreateSolidColorBrush(&col((176, 108, 230), 0.9), None)?;
        let vault_hov = rt.CreateSolidColorBrush(&col((196, 132, 245), 1.0), None)?;
        for (i, (title, acts)) in items.iter().enumerate() {
            let (tw, _) = self.text_box(0.0, 0.0, title, size);
            let tw = tw.min(420.0 * s);
            let widths: Vec<f32> = acts.iter().map(|(_, l)| self.text_box(0.0, 0.0, l, size).0 + 28.0 * s).collect();
            let total = 12.0 * s + 22.0 * s + 8.0 * s + tw + 14.0 * s + widths.iter().map(|w| w + gap).sum::<f32>();
            let x = ((bar.left + bar.right) / 2.0 - total / 2.0).clamp(m.left + 8.0 * s, (m.right - total - 8.0 * s).max(m.left + 8.0 * s));
            let pill = rect(x, y, x + total, y + ph);
            let rr = D2D1_ROUNDED_RECT { rect: pill, radiusX: corner::at(total, ph, s), radiusY: corner::at(total, ph, s) };
            rt.FillRoundedRectangle(&rr, &bg);
            rt.DrawRoundedRectangle(&rr, &edge, 1.0, None);
            let g: Vec<u16> = '\u{ED14}'.to_string().encode_utf16().collect();
            rt.DrawText(&g, &icons, &rect(x + 12.0 * s, y, x + 34.0 * s, y + ph), &fg, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            let tx = x + 42.0 * s;
            rt.PushAxisAlignedClip(&rect(tx, y, tx + tw, y + ph), D2D1_ANTIALIAS_MODE_ALIASED);
            rt.DrawText(&wide(title), &fmt, &rect(tx, y, tx + tw + 200.0, y + ph), &fg, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            rt.PopAxisAlignedClip();
            let mut bx = tx + tw + 14.0 * s;
            for ((act, label), w) in acts.iter().zip(widths) {
                let br = rect(bx, y + 6.0 * s, bx + w, y + ph - 6.0 * s);
                let hover = self.hover == Some(Btn::Qr(i, *act));
                let fill = match (*act == qr::Act::Vault, hover) {
                    (true, true) => &vault_hov,
                    (true, false) => &vault,
                    (false, true) => &hov,
                    (false, false) => &btn,
                };
                let r = corner::CONTROL * s;
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: r, radiusY: r }, fill);
                rt.DrawText(&wide(label), &centered, &br, &fg, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                self.buttons.push((Btn::Qr(i, *act), br));
                bx += w + gap;
            }
            y += if below { ph + gap } else { -(ph + gap) };
        }
        Ok(())
    }
}
