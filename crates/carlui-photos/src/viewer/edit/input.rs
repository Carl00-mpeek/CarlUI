//! Düzenleyicide fare ve klavye olayları.

use super::*;

impl Viewer {
    pub(in crate::viewer) fn ed_click(&mut self, a: EdA) {
        let hwnd = self.hwnd;
        match a {
            EdA::Exit => {
                self.leave_edit();
                return;
            }
            EdA::Save => {
                self.ed_save();
                return;
            }
            EdA::Ai => return self.ed_ai(),
            EdA::Import => return self.ed_import(),
            EdA::Fit => return self.fit_now(),
            EdA::Actual => return self.zoom_to(1.0, None),
            EdA::ZoomIn => return self.zoom_by(1.5, None),
            EdA::ZoomOut => return self.zoom_by(1.0 / 1.5, None),
            _ => {}
        }
        let Some(ed) = self.ed.as_deref_mut() else { return };
        if ed.op.is_some() {
            return;
        }
        let e = &mut ed.e;
        match a {
            EdA::Undo => {
                e.undo();
            }
            EdA::Redo => {
                e.redo();
            }
            EdA::Rotate => e.rotate(),
            EdA::Tool(t) => e.tool = t,
            EdA::Color => {
                if let Some(c) = choose_color(hwnd, e.color) {
                    e.color = c;
                }
            }
            EdA::Swatch(c) => e.color = c,
            EdA::Contig => e.contiguous = !e.contiguous,
            EdA::SelAll => e.select_all(),
            EdA::Deselect => e.deselect(),
            EdA::Invert => e.invert_sel(),
            EdA::DelSel => {
                e.delete_sel();
            }
            EdA::SelLayer => e.sel_to_layer(),
            EdA::Crop => e.crop_to_sel(),
            EdA::Feather => {
                let r = (e.doc.cw.min(e.doc.ch) / 250).clamp(2, 24);
                e.feather_sel(r);
            }
            EdA::Apply => e.apply_adjust(),
            EdA::Reset => e.reset_adjust(),
            EdA::Layer(i) => {
                if i < e.doc.layers.len() {
                    e.doc.active = i;
                }
            }
            EdA::Vis(i) => e.toggle_visible(i),
            EdA::New => e.new_layer(),
            EdA::Dup => e.duplicate(),
            EdA::DelLayer => e.delete_layer(),
            EdA::Up => e.move_layer(true),
            EdA::Down => e.move_layer(false),
            EdA::Merge => e.merge_down(),
            _ => {}
        }
    }

    pub(in crate::viewer) fn ed_press(&mut self, a: &EdA, at: (f32, f32)) -> bool {
        match a {
            EdA::Slider(prm) => {
                let prm = *prm;
                let Some(ed) = self.ed.as_deref_mut() else { return false };
                if prm == P::LayerOpacity {
                    ed.e.checkpoint();
                }
                ed.op = Some(Op::Slider(prm));
                self.ed_slider_set(prm, at.0);
                true
            }
            EdA::Canvas => {
                let Some(tool) = self.ed.as_ref().map(|e| e.e.tool) else { return false };
                let space = unsafe { GetKeyState(VK_SPACE.0 as i32) } < 0;
                if space || tool == Tool::Hand {
                    self.drag = Some(Drag { start: at, o: (self.cur.ox, self.cur.oy), samples: vec![(Instant::now(), at.0, at.1)] });
                    self.tgt.ox = self.cur.ox;
                    self.tgt.oy = self.cur.oy;
                    self.tgt.z = self.cur.z;
                    return true;
                }
                let (cx, cy) = self.to_canvas(at);
                let add = carlui_ui::view::shift();
                let sub = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
                let Some(ed) = self.ed.as_deref_mut() else { return false };
                let e = &mut ed.e;
                match tool {
                    Tool::Move => {
                        let Some(l) = e.layer() else { return false };
                        let (id, orig) = (l.id, (l.x, l.y));
                        let was_modified = e.modified;
                        e.checkpoint();
                        ed.op = Some(Op::Move { id, start: (cx, cy), orig, was_modified });
                        true
                    }
                    Tool::Rect | Tool::Ellipse => {
                        ed.op = Some(Op::Marquee { start: (cx, cy), cur: (cx, cy), ellipse: tool == Tool::Ellipse, add, sub });
                        true
                    }
                    Tool::Brush | Tool::Eraser => {
                        let Some(l) = e.layer() else { return false };
                        let (id, n, base) = (l.id, l.w as usize * l.h as usize, l.px.clone());
                        e.checkpoint();
                        ed.op = Some(Op::Stroke { id, st: Stroke { base, cov: vec![0; n], last: None } });
                        self.ed_stroke(cx, cy);
                        true
                    }
                    Tool::Wand => {
                        e.wand(cx, cy, add, sub);
                        false
                    }
                    Tool::MagicEraser => {
                        e.magic_erase(cx, cy);
                        false
                    }
                    Tool::Recolor => {
                        e.recolor(cx, cy);
                        false
                    }
                    Tool::Picker => {
                        e.pick(cx, cy);
                        false
                    }
                    Tool::Hand => false,
                }
            }
            _ => false,
        }
    }

    pub(super) fn ed_stroke(&mut self, cx: f32, cy: f32) {
        let Some(ed) = self.ed.as_deref_mut() else { return };
        let Ed { e, op, dirty, .. } = ed;
        let Some(Op::Stroke { id, st }) = op else { return };
        let brush = Brush { radius: e.size / 2.0, hardness: e.hardness / 100.0, opacity: e.opacity / 100.0, color: e.bgr(), erase: e.tool == Tool::Eraser };
        let sel = e.doc.sel.clone();
        let Some(l) = e.doc.layers.iter_mut().find(|l| l.id == *id) else { return };
        let (w, h, lx, ly) = (l.w, l.h, l.x, l.y);
        let s = Sel { mask: sel.as_deref(), ox: lx as i64, oy: ly as i64 };
        let r = ops::stroke_to(l.px_mut(), w, h, st, &brush, cx - lx as f32, cy - ly as f32, &s).unwrap_or((0, 0, 0, 0));
        let prev = dirty.filter(|d| d.0 == *id).map(|d| d.1);
        *dirty = Some((*id, grow(prev, r)));
    }

    pub(super) fn ed_slider_set(&mut self, prm: P, x: f32) {
        let Some(ed) = self.ed.as_deref_mut() else { return };
        let Some((_, r)) = ed.sliders.iter().find(|(q, _)| *q == prm) else { return };
        let t = (x - r.x) / r.w.max(1.0);
        ed.e.set(prm, slider_v(prm, t));
    }

    /// `true` = sürüklemeyi düzenleyici işledi.
    pub(in crate::viewer) fn ed_drag(&mut self, at: (f32, f32)) -> bool {
        let (cx, cy) = self.to_canvas(at);
        let Some(ed) = self.ed.as_deref_mut() else { return false };
        match &mut ed.op {
            None => false,
            Some(Op::Slider(prm)) => {
                let prm = *prm;
                self.ed_slider_set(prm, at.0);
                true
            }
            Some(Op::Stroke { .. }) => {
                self.ed_stroke(cx, cy);
                true
            }
            Some(Op::Move { id, start, orig, .. }) => {
                let (dx, dy) = ((cx - start.0).round() as i32, (cy - start.1).round() as i32);
                let (id, orig) = (*id, *orig);
                if let Some(l) = ed.e.doc.layers.iter_mut().find(|l| l.id == id) {
                    (l.x, l.y) = (orig.0 + dx, orig.1 + dy);
                }
                true
            }
            Some(Op::Marquee { cur, .. }) => {
                *cur = (cx, cy);
                true
            }
        }
    }

    pub(in crate::viewer) fn ed_release(&mut self, _at: (f32, f32)) -> bool {
        let Some(ed) = self.ed.as_deref_mut() else { return false };
        let Some(op) = ed.op.take() else { return false };
        let e = &mut ed.e;
        match op {
            Op::Slider(_) | Op::Stroke { .. } => {}
            Op::Move { id, orig, was_modified, .. } => {
                if e.doc.layers.iter().find(|l| l.id == id).is_some_and(|l| (l.x, l.y) == orig) {
                    // Kımıldamadı: boş geri alma adımı kalmasın.
                    e.undo.pop();
                    e.modified = was_modified;
                }
            }
            Op::Marquee { start, cur, ellipse, add, sub } => {
                let (cw, ch) = (e.doc.cw as f32, e.doc.ch as f32);
                let x0 = start.0.min(cur.0).clamp(0.0, cw).round() as u32;
                let y0 = start.1.min(cur.1).clamp(0.0, ch).round() as u32;
                let x1 = start.0.max(cur.0).clamp(0.0, cw).round() as u32;
                let y1 = start.1.max(cur.1).clamp(0.0, ch).round() as u32;
                if x1 <= x0 || y1 <= y0 {
                    if !add && !sub {
                        e.deselect();
                    }
                } else {
                    let r = (x0, y0, x1, y1);
                    let m = if ellipse { Mask::ellipse(e.doc.cw, e.doc.ch, r) } else { Mask::rect(e.doc.cw, e.doc.ch, r) };
                    e.select(m, add, sub);
                }
            }
        }
        true
    }

    pub(in crate::viewer) fn ed_wheel(&mut self, d: f32, at: (f32, f32)) {
        if let Some(ed) = self.ed.as_deref_mut() {
            if ed.panel.contains(at) {
                let max = (ed.content_h - ed.panel.h).max(0.0);
                ed.scroll = (ed.scroll - d * 60.0).clamp(0.0, max);
                return;
            }
        }
        self.zoom_by(1.2f32.powf(d), Some(at));
    }

    pub(in crate::viewer) fn ed_key(&mut self, vk: u16, ctx: &mut Ctx) -> bool {
        let ctrl = carlui_ui::view::ctrl();
        let shift = carlui_ui::view::shift();
        let k = VIRTUAL_KEY(vk);
        // Kipten bağımsız tuşlar.
        match k {
            VK_F11 => {
                self.toggle_full();
                return true;
            }
            VK_S if ctrl => {
                self.ed_save();
                return true;
            }
            VK_0 | VK_NUMPAD0 if ctrl => {
                self.fit_now();
                return true;
            }
            VK_1 | VK_NUMPAD1 if ctrl => {
                self.zoom_to(1.0, None);
                return true;
            }
            VK_ADD | VK_OEM_PLUS => {
                self.zoom_by(1.5, None);
                return true;
            }
            VK_SUBTRACT | VK_OEM_MINUS => {
                self.zoom_by(1.0 / 1.5, None);
                return true;
            }
            _ => {}
        }
        let Some(ed) = self.ed.as_deref_mut() else { return false };
        if ed.op.is_some() {
            return true;
        }
        if k == VK_ESCAPE {
            if ed.e.doc.sel.is_some() {
                ed.e.deselect();
            } else if self.fullscreen.is_some() {
                self.toggle_full();
            } else {
                self.leave_edit();
            }
            let _ = ctx;
            return true;
        }
        let e = &mut ed.e;
        let tool = |e: &mut Editor, t| e.tool = t;
        match k {
            VK_Z if ctrl && shift => {
                e.redo();
            }
            VK_Z if ctrl => {
                e.undo();
            }
            VK_Y if ctrl => {
                e.redo();
            }
            VK_A if ctrl => e.select_all(),
            VK_D if ctrl => e.deselect(),
            VK_I if ctrl && shift => e.invert_sel(),
            VK_J if ctrl => e.sel_to_layer(),
            VK_DELETE | VK_BACK => {
                e.delete_sel();
            }
            VK_OEM_4 => {
                let s = e.size;
                e.set(P::Size, if s <= 10.0 { s - 1.0 } else { s / 1.15 });
            }
            VK_OEM_6 => {
                let s = e.size;
                e.set(P::Size, if s < 10.0 { s + 1.0 } else { s * 1.15 });
            }
            _ if ctrl => return false,
            VK_V => tool(e, Tool::Move),
            VK_H => tool(e, Tool::Hand),
            VK_M => tool(e, if e.tool == Tool::Rect { Tool::Ellipse } else { Tool::Rect }),
            VK_W => tool(e, Tool::Wand),
            VK_B => tool(e, Tool::Brush),
            VK_E if shift => tool(e, Tool::MagicEraser),
            VK_E => tool(e, Tool::Eraser),
            VK_R => tool(e, Tool::Recolor),
            VK_I => tool(e, Tool::Picker),
            // Boşluk basılıyken sürükleme kaydırır; görüntüleyicinin "sonraki resim"i çalışmasın.
            VK_SPACE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT => {}
            _ => return false,
        }
        true
    }
}
