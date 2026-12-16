//! Wi-Fi/Bluetooth kutucuklarının altında küçük, yazısız yuvarlak düğmeler:
//! rahatsız etme, mikrofon, performans modu ve karanlık mod. Açıkken vurgu
//! renginde dolar, kapalıyken soluk durur; basınca hafifçe "pop" yapar ve
//! durum komutun bitmesini beklemeden değişir.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Toggle {
    Dnd,
    Mic,
    Perf,
    Dark,
}

impl Toggle {
    const ALL: [Toggle; 4] = [Toggle::Dnd, Toggle::Mic, Toggle::Perf, Toggle::Dark];

    fn glyph(self, on: bool) -> char {
        match self {
            Toggle::Dnd => '\u{E708}',
            // Mikrofon kapalıyken üstü çizili simge.
            Toggle::Mic if on => '\u{EC54}',
            Toggle::Mic => '\u{E720}',
            Toggle::Perf => '\u{E945}',
            Toggle::Dark => '\u{E7A1}',
        }
    }

    /// Şu anki durum; desteklenmiyorsa (ör. mikrofon yok) `None`.
    fn read(self) -> Option<bool> {
        match self {
            Toggle::Dnd => Some(carlui_core::quick::dnd()),
            Toggle::Mic => carlui_core::quick::mic_muted(),
            Toggle::Perf => Some(carlui_core::powerplan::mode() == carlui_core::powerplan::Mode::Performance),
            Toggle::Dark => Some(carlui_core::quick::dark_mode()),
        }
    }

    /// Yeni durumu uygular (yavaş olanlar arka planda).
    fn write(self, on: bool) {
        match self {
            Toggle::Dnd => carlui_core::quick::set_dnd(on),
            Toggle::Mic => {
                let _ = carlui_core::quick::set_mic_muted(on);
            }
            Toggle::Perf => {
                std::thread::spawn(move || {
                    let m = if on { carlui_core::powerplan::Mode::Performance } else { carlui_core::powerplan::Mode::Balanced };
                    if !carlui_core::powerplan::set_mode(m) {
                        carlui_core::warn!("güç planı değiştirilemedi");
                    }
                });
            }
            Toggle::Dark => {
                std::thread::spawn(move || carlui_core::quick::set_dark_mode(on));
            }
        }
    }
}

pub(super) struct ToggleBtn {
    pub(super) kind: Toggle,
    pub(super) rect: RECT,
    on: bool,
    on_layer: ShapeVisual,
    icon: SpriteVisual,
    icons: [CompositionSurfaceBrush; 2],
    size: (f32, f32),
    cell: ContainerVisual,
}

impl Panel {
    /// Düğme sırasını `y`'de kurar; yeni `y`'yi döndürür.
    pub(super) fn toggles(&mut self, gfx: &Gfx, content: &ContainerVisual, y: f32) -> Result<f32> {
        let s = self.s;
        let pad = (16.0 * s).round();
        let d = (34.0 * s).round();
        let kids = content.Children()?;
        let off_brush: CompositionBrush = self.comp.CreateColorBrushWithColor(color(carlui_core::theme::Rgba(255, 255, 255, 0x14)))?.cast()?;
        let list: Vec<(Toggle, bool)> = Toggle::ALL.iter().filter_map(|t| t.read().map(|on| (*t, on))).collect();
        if list.is_empty() {
            return Ok(y);
        }
        // Eşit aralıklı, kutucuklarla aynı genişlikte bir sıra.
        let n = list.len() as f32;
        let span = self.width - pad * 2.0;
        let gap = ((span - d * n) / (n - 1.0).max(1.0)).floor();
        for (k, (kind, on)) in list.into_iter().enumerate() {
            let x = (pad + k as f32 * (d + gap)).round();
            let cell = self.comp.CreateContainerVisual()?;
            cell.SetOffset(v3(x, y))?;
            cell.SetSize(v2(d, d))?;
            cell.SetCenterPoint(Vector3 { X: d / 2.0, Y: d / 2.0, Z: 0.0 })?;
            let ck = cell.Children()?;
            let (bg, _) = self.rrect(d, d, d / 2.0, &off_brush)?;
            let (lit, _) = self.rrect(d, d, d / 2.0, &self.accent_brush(true)?)?;
            lit.SetOpacity(if on { tile_on() } else { 0.0 })?;
            ck.InsertAtTop(&bg)?;
            ck.InsertAtTop(&lit)?;
            let g0 = self.text.glyph(gfx, kind.glyph(false), 14.0 * s, 0.95)?;
            let g1 = self.text.glyph(gfx, kind.glyph(true), 14.0 * s, 0.95)?;
            let icons = [self.comp.CreateSurfaceBrushWithSurface(&g0.surface)?, self.comp.CreateSurfaceBrushWithSurface(&g1.surface)?];
            let icon = self.comp.CreateSpriteVisual()?;
            icon.SetSize(v2(g0.width, g0.height))?;
            icon.SetOffset(v3(((d - g0.width) / 2.0).round(), ((d - g0.height) / 2.0).round()))?;
            icon.SetBrush(&icons[on as usize])?;
            icon.SetOpacity(if on { 1.0 } else { 0.6 })?;
            ck.InsertAtTop(&icon)?;
            kids.InsertAtTop(&cell)?;
            self.stagger.push(cell.cast()?);
            self.toggles.push(ToggleBtn { kind, rect: rect(x, y, d, d), on, on_layer: lit, icon, icons, size: (g0.width, g0.height), cell });
        }
        Ok(y + d + (12.0 * s).round())
    }

    /// Basış: düğme biraz içe göçer (bırakınca `toggle_click` geri yaylandırır).
    pub(super) fn toggle_press(&self, i: usize) {
        if let Some(b) = self.toggles.get(i) {
            let _ = self.motion.scale(&b.cell, 0.9, 0.6, 35, 0);
        }
    }

    /// Bırakış: durum hemen değişir, komut arkada uygulanır.
    pub(super) fn toggle_click(&mut self, i: usize) {
        let Some(b) = self.toggles.get_mut(i) else { return };
        b.on = !b.on;
        b.kind.write(b.on);
        if b.kind == Toggle::Dnd {
            self.dnd_changed = true;
        }
        let b = &self.toggles[i];
        let _ = self.motion.scale(&b.cell, 1.0, 0.45, 45, 0);
        let _ = self.motion.fade(&b.on_layer, h!("Opacity"), if b.on { tile_on() } else { 0.0 }, 160, 0);
        let _ = self.motion.fade(&b.icon, h!("Opacity"), if b.on { 1.0 } else { 0.6 }, 160, 0);
        let (w, h) = b.size;
        let _ = b.icon.SetSize(v2(w, h));
        let _ = b.icon.SetBrush(&b.icons[b.on as usize]);
    }

    /// Basılıp dışarıda bırakıldı: düğme eski boyuna döner.
    pub(super) fn toggle_release(&self, i: usize) {
        if let Some(b) = self.toggles.get(i) {
            let _ = self.motion.scale(&b.cell, 1.0, 0.6, 35, 0);
        }
    }
}
