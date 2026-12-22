//! Önizlemeden büyüyen kart: açma, kapama, düzenleme alanı ve silme onayı.

use super::*;

impl Island {
    /// Kartın iskeleti: gölgeli katman, içinde yuvarlak kırpılmış koyu zemin.
    /// Zeminin ve kırpmanın boyutu katmanın boyutunu izler (boyut animasyonu için).
    /// Çöp kutusunun altında açılan ikinci onay: "Silinsin mi?" + ✓ (sil) / ✗ (vazgeç).
    /// `right`/`top`: balonun sağ üst köşesi (çöp kutusunun hemen altı).
    pub(super) fn delete_confirm(&mut self, gfx: &Gfx, kids: &VisualCollection, right: f32, top: f32) -> Result<()> {
        let s = self.s;
        let (bs, gap, padx) = ((26.0 * s).round(), (6.0 * s).round(), (10.0 * s).round());
        let bh = (36.0 * s).round();
        let (l, lw, lh) = self.label(gfx, t!("Silinsin mi?", "Delete?"), 12.0, true, 120.0 * s, 0.92)?;
        let w = (padx + lw + 10.0 * s + bs * 2.0 + gap + 5.0 * s).round();
        let x = (right - w).round();
        let root = self.comp.CreateContainerVisual()?;
        root.SetSize(v2(w, bh))?;
        let r = self.theme.corner(w, bh, s);
        // Sahte gölge + ince kenar: iki katman yuvarlak dikdörtgen.
        for (k, a) in [(6.0, 0x14u8), (3.0, 0x22)] {
            let k = k * s;
            let (sh, _) = self.rrect_exact(w + 2.0 * k, bh + 2.0 * k, r + k, &self.shade(a)?)?;
            Self::place(&sh, -k, -k + 3.0 * s)?;
            root.Children()?.InsertAtTop(&sh)?;
        }
        let (edge, _) = self.rrect_exact(w, bh, r, &self.solid(Rgba(255, 255, 255, 0x30))?)?;
        root.Children()?.InsertAtTop(&edge)?;
        let (bg, _) = self.rrect_exact(w - 2.0 * s, bh - 2.0 * s, (r - s).max(0.0), &self.solid(Rgba(36, 36, 40, 0xF6))?)?;
        Self::place(&bg, 1.0 * s, 1.0 * s)?;
        root.Children()?.InsertAtTop(&bg)?;
        Self::place(&l, padx, (bh - lh) / 2.0)?;
        root.Children()?.InsertAtTop(&l)?;
        // Sağdan sola: ✗ en sağda (çöp kutusunun tam altı), ✓ onun solunda.
        let by = (bh - bs) / 2.0;
        let mut bx = w - 5.0 * s;
        for (id, glyph, fill) in [(5u8, '\u{E711}', Rgba(255, 255, 255, 0x18)), (4u8, '\u{E73E}', Rgba(232, 72, 72, 0xE0))] {
            bx -= bs;
            let (b, _) = self.rrect(bs, bs, bs / 2.0, &self.solid(fill)?)?;
            Self::place(&b, bx, by)?;
            root.Children()?.InsertAtTop(&b)?;
            let g = self.text.glyph(gfx, glyph, (12.0 * s).round(), 1.0)?;
            root.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, bx + (bs - g.width) / 2.0, by + (bs - g.height) / 2.0)?)?;
            let (hx, hy) = (x + bx, top + by);
            self.hits.push((Hit::ClipBtn(id), RECT { left: (hx - 2.0 * s) as i32, top: (hy - 3.0 * s) as i32, right: (hx + bs + 2.0 * s) as i32, bottom: (hy + bs + 3.0 * s) as i32 }));
            bx -= gap;
        }
        // Balonun kendisi önizlemeye tıklama sayılmasın.
        self.hits.push((Hit::Card, RECT { left: x as i32, top: top as i32, right: (x + w) as i32, bottom: (top + bh) as i32 }));
        // Girişte çöp kutusundan aşağı hafifçe süzülür.
        root.SetOffset(v3(x, top - 6.0 * s))?;
        root.SetOpacity(0.0)?;
        kids.InsertAtTop(&root)?;
        self.motion.animate(&root, h!("Offset.Y"), top, 0.75, 40, 0)?;
        self.motion.fade(&root, h!("Opacity"), 1.0, 120, 0)?;
        Ok(())
    }

    pub(super) fn card_shell(&self, w: f32, h: f32) -> Result<(LayerVisual, ContainerVisual)> {
        let s = self.s;
        let layer = self.comp.CreateLayerVisual()?;
        layer.SetSize(v2(w, h))?;
        let r = self.theme.corner(w, h, s).round();
        // Yumuşak gölge: kartın etrafında büyüyen, çok saydam halkalar.
        // (LayerVisual'ın DropShadow'u bu pencerede içeriği siyaha boyuyor.)
        for (k, a) in [(3.0, 0x22u8), (8.0, 0x18), (15.0, 0x10), (24.0, 0x09)] {
            let k = k * s;
            let grow = self.comp.CreateExpressionAnimationWithExpression(h!("r.Size + Vector2(K, K)"))?;
            grow.SetReferenceParameter(h!("r"), &layer)?;
            grow.SetScalarParameter(h!("K"), 2.0 * k)?;
            let g = self.comp.CreateRoundedRectangleGeometry()?;
            g.SetCornerRadius(v2(r + k, r + k))?;
            g.SetSize(v2(w + 2.0 * k, h + 2.0 * k))?;
            g.StartAnimation(h!("Size"), &grow)?;
            let shape = self.comp.CreateSpriteShapeWithGeometry(&g)?;
            shape.SetFillBrush(&self.shade(a)?)?;
            let sv = self.comp.CreateShapeVisual()?;
            sv.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            sv.SetSize(v2(2.0 * k, 2.0 * k))?;
            sv.SetOffset(v3(-k, -k + 6.0 * s))?;
            sv.Shapes()?.Append(&shape)?;
            layer.Children()?.InsertAtTop(&sv)?;
        }
        let follow = self.comp.CreateExpressionAnimationWithExpression(h!("r.Size"))?;
        follow.SetReferenceParameter(h!("r"), &layer)?;
        let geom = || -> Result<CompositionRoundedRectangleGeometry> {
            let g = self.comp.CreateRoundedRectangleGeometry()?;
            g.SetSize(v2(w, h))?;
            g.SetCornerRadius(v2(r, r))?;
            g.StartAnimation(h!("Size"), &follow)?;
            Ok(g)
        };
        let body = self.comp.CreateContainerVisual()?;
        body.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        body.SetClip(&self.comp.CreateGeometricClipWithGeometry(&geom()?)?)?;
        let shape = self.comp.CreateSpriteShapeWithGeometry(&geom()?)?;
        shape.SetFillBrush(&self.solid(CARD_BG)?)?;
        shape.SetStrokeBrush(&self.solid(Rgba(255, 255, 255, 0x2E))?)?;
        shape.SetStrokeThickness(2.0 * s)?;
        let sv = self.comp.CreateShapeVisual()?;
        sv.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        sv.Shapes()?.Append(&shape)?;
        body.Children()?.InsertAtTop(&sv)?;
        layer.Children()?.InsertAtTop(&body)?;
        Ok((layer, body))
    }

    /// Düzenleme kartını açar: önizleme kutusu kendi yerinden biraz taşarak
    /// (panelin içinde kalarak) büyür. Açıldıysa true.
    pub fn open_card(&mut self, gfx: &Gfx) -> Result<bool> {
        if self.clip_pv.card.is_some() || self.view != View::Clip {
            return Ok(false);
        }
        let s = self.s;
        let (px, py, pw, ph) = self.clip_pv.pane;
        let key = self.clip_pv.pane_key.clone();
        let surf = self.clip_pv.surfaces.iter().find(|x| x.0 == key).map(|x| (x.1.clone(), x.2, x.3));
        self.drop_old_cards();
        let ox = self.ox().round();
        self.overlay.SetOffset(v3(ox, self.top))?;
        let mo = self.motion.clone();
        let head = (CARD_HEAD * s).round();
        // Sola listeye doğru ve üst/alt birkaç piksel taşar; panelin kenarını geçmez.
        let tx = (px - 46.0 * s).round();
        let ty = (py - 12.0 * s).round();
        let tw = (self.size.0 - tx - 6.0 * s).round();
        let th = (ph + 24.0 * s).round();
        let (layer, body) = self.card_shell(pw, ph)?;
        let kids = body.Children()?;
        let (l, _, lh) = self.label(gfx, t!("Düzenle", "Edit"), 12.0, true, 120.0 * s, 0.85)?;
        Self::place(&l, 14.0 * s, (head - lh) / 2.0)?;
        kids.InsertAtTop(&l)?;
        // Sağ üstte Kaydet ve X; kartın sağ kenarına bağlı (genişlerken kenarla gelir).
        let bh = (24.0 * s).round();
        let by = ((head - bh) / 2.0).round();
        let (save_l, slw, slh) = carlui_ui::tone::literal(|| self.label(gfx, t!("Kaydet", "Save"), 11.5, true, 100.0 * s, 1.0))?;
        let sw = (slw + 22.0 * s).round();
        let xw = bh;
        let gap = 6.0 * s;
        let right = 8.0 * s;
        let x_x = -(right + xw);
        let save_x = x_x - gap - sw;
        let (xbg, _) = self.rrect(xw, bh, bh / 2.0, &self.solid(Rgba(255, 255, 255, 0x18))?)?;
        xbg.SetRelativeOffsetAdjustment(v3(1.0, 0.0))?;
        xbg.SetOffset(v3(x_x.round(), by))?;
        kids.InsertAtTop(&xbg)?;
        let g = self.text.glyph(gfx, '\u{E711}', (10.0 * s).round(), 0.9)?;
        let gv = self.sprite(&g.surface, g.width, g.height, 0.0, 0.0)?;
        gv.SetRelativeOffsetAdjustment(v3(1.0, 0.0))?;
        gv.SetOffset(v3((x_x + (xw - g.width) / 2.0).round(), (by + (bh - g.height) / 2.0).round()))?;
        kids.InsertAtTop(&gv)?;
        let (sbg, _) = self.rrect(sw, bh, bh / 2.0, &self.accent_brush()?)?;
        sbg.SetRelativeOffsetAdjustment(v3(1.0, 0.0))?;
        sbg.SetOffset(v3(save_x.round(), by))?;
        kids.InsertAtTop(&sbg)?;
        save_l.SetRelativeOffsetAdjustment(v3(1.0, 0.0))?;
        save_l.SetOffset(v3((save_x + (sw - slw) / 2.0).round(), (by + (bh - slh) / 2.0).round()))?;
        kids.InsertAtTop(&save_l)?;
        let ghost = match surf {
            Some((surf, sw, sh)) => {
                let (gx, gy) = (self.clip_pv.x.max(0.0), self.clip_pv.y.max(0.0));
                let v = self.sprite(&surf, sw, sh, 14.0 * s - gx, head + 8.0 * s - gy)?;
                kids.InsertAtTop(&v)?;
                Some(v)
            }
            None => None,
        };
        layer.SetOffset(v3(px, py))?;
        mo.animate(&layer, h!("Offset.X"), tx, 0.78, 30, 0)?;
        mo.animate(&layer, h!("Offset.Y"), ty, 0.78, 30, 0)?;
        mo.animate(&layer, h!("Size.X"), tw, 0.78, 32, 0)?;
        mo.animate(&layer, h!("Size.Y"), th, 0.78, 34, 0)?;
        let edit = (tx + 6.0 * s, ty + head, tw - 12.0 * s, th - head - 8.0 * s);
        // Düğmelerin tıklama alanları (içerik koordinatı, hedef boyuta göre).
        let bx = |off: f32, w: f32| RECT { left: (tx + tw + off) as i32, top: (ty + by) as i32, right: (tx + tw + off + w) as i32, bottom: (ty + by + bh) as i32 };
        let buttons = vec![(0u8, bx(save_x, sw)), (1u8, bx(x_x, xw))];
        let card = Card { root: layer, to: (tx, ty, tw, th), ghost, edit, buttons };
        self.overlay.Children()?.InsertAtTop(&card.root)?;
        self.clip_pv.card = Some(card);
        if let Some(r) = self.card_region() {
            self.set_region(Some((r, false)));
        }
        Ok(true)
    }

    /// Kartı kapatır (`animate`: önizleme kutusuna geri küçülerek).
    pub fn close_card(&mut self, animate: bool) -> bool {
        let Some(card) = self.clip_pv.card.take() else { return false };
        let (px, py, pw, ph) = self.clip_pv.pane;
        let layer = card.root;
        if animate {
            let mo = self.motion.clone();
            let _ = mo.animate(&layer, h!("Offset.X"), px, 1.0, 28, 0);
            let _ = mo.animate(&layer, h!("Offset.Y"), py, 1.0, 28, 0);
            let _ = mo.animate(&layer, h!("Size.X"), pw, 1.0, 28, 0);
            let _ = mo.animate(&layer, h!("Size.Y"), ph, 1.0, 28, 0);
            let _ = mo.fade(&layer, h!("Opacity"), 0.0, 110, 60);
            self.clip_pv.card_old.push(layer);
            unsafe {
                SetTimer(self.hwnd, TIMER_REGION, 300, None);
            }
        } else {
            if let Ok(k) = self.overlay.Children() {
                let _ = k.Remove(&layer);
            }
            if self.view != View::Hidden {
                self.region_done();
            }
        }
        true
    }

    /// Panel kapanırken kart da onunla birlikte solarak gider (bir anda yok olmasın).
    pub fn fade_card(&mut self) -> bool {
        let Some(card) = self.clip_pv.card.take() else { return false };
        if let Some(g) = card.ghost.as_ref() {
            let _ = g.SetOpacity(1.0);
        }
        let _ = self.motion.fade(&card.root, h!("Opacity"), 0.0, 120, 0);
        self.clip_pv.card_old.push(card.root);
        true
    }

    pub fn card_open(&self) -> bool {
        self.clip_pv.card.is_some()
    }

    /// Düzenleyici geldi: kartın içindeki metin görüntüsünü gizle.
    pub fn card_ghost(&self, on: bool) {
        if let Some(g) = self.clip_pv.card.as_ref().and_then(|c| c.ghost.as_ref()) {
            let _ = g.SetOpacity(if on { 1.0 } else { 0.0 });
        }
    }

    /// Düzenleyicinin yeri (pencere istemci koordinatı).
    pub fn card_edit_rect(&self) -> Option<RECT> {
        let c = self.clip_pv.card.as_ref()?;
        let ox = self.ox().round();
        let (x, y, w, h) = c.edit;
        Some(RECT { left: (ox + x) as i32, top: (self.top + y) as i32, right: (ox + x + w) as i32, bottom: (self.top + y + h) as i32 })
    }

    pub(in crate::island) fn drop_old_cards(&mut self) {
        if let Ok(k) = self.overlay.Children() {
            for o in self.clip_pv.card_old.drain(..) {
                let _ = k.Remove(&o);
            }
        }
    }

    /// Kart açıkken tıklama bölgesi: hap + kart + gölge payı.
    pub(in crate::island) fn card_region(&self) -> Option<RECT> {
        let c = self.clip_pv.card.as_ref()?;
        let ox = self.ox().round();
        let m = CARD_SHADOW * self.s;
        let pill = self.pill_rect();
        let (x, y, w, h) = c.to;
        Some(RECT {
            left: pill.left.min((ox + x - m).max(0.0) as i32),
            top: pill.top.min((self.top + y - m).max(0.0) as i32),
            right: pill.right.max((ox + x + w + m).min(self.win_w) as i32),
            bottom: pill.bottom.max((self.top + y + h + m).min(self.win_h) as i32),
        })
    }

    /// Kart açıkken: düğmeler `Hit::CardBtn`, kartın üstü `Hit::Card`, dışı `Hit::None`.
    pub(in crate::island) fn card_hit(&self, x: i32, y: i32) -> Option<Hit> {
        let c = self.clip_pv.card.as_ref()?;
        let lx = x - self.ox().round() as i32;
        let ly = y - self.top as i32;
        if let Some((id, _)) = c.buttons.iter().find(|(_, r)| lx >= r.left && lx < r.right && ly >= r.top && ly < r.bottom) {
            return Some(Hit::CardBtn(*id));
        }
        let (tx, ty, tw, th) = c.to;
        let (lx, ly) = (lx as f32, ly as f32);
        Some(if lx >= tx && ly >= ty && lx < tx + tw && ly < ty + th { Hit::Card } else { Hit::None })
    }
}
