//! Panelin içeriği: Wi-Fi/Bluetooth kutucukları, ses ve parlaklık kaydırıcıları,
//! tepsi ikonlarının ızgarası.

use super::*;
use crate::volume_queue::{self, Target};
use carlui_ui::motion::Tween;

impl Panel {
    /// Panelin içeriğini kipine göre kurar; yüksekliği döndürür.
    pub(super) fn build_content(&mut self, gfx: &Gfx, host: &mut Host, content: &ContainerVisual) -> Result<f32> {
        let s = self.s;
        let pad = (16.0 * s).round();
        self.stagger.clear();
        self.cells.clear();
        self.wifi = None;
        self.bt = None;
        self.vol = None;
        self.bright.clear();
        self.audio_btn = None;
        self.devices.clear();
        self.device_rows.clear();
        self.apps.clear();
        self.app_sliders.clear();
        self.app_icons.clear();
        self.net_rows.clear();
        self.toggles.clear();
        let mut y = pad;
        match self.mode {
            Mode::Net => return Ok(self.build_net(gfx, content)?.round()),
            Mode::Bt => return Ok(self.build_bt(gfx, content)?.round()),
            Mode::Sound => {
                // Yalnızca ses: ana kaydırıcı, çıkış aygıtları ve uygulama sesleri.
                y = self.volume_row(gfx, content, y, false)?;
                y = self.build_mixer(gfx, content, y)?;
                return Ok((y + pad - (4.0 * s).round()).round());
            }
            Mode::Tray => {
                // Parlaklık, açık uygulamalar ve (dock'ta gösterilmiyorsa) Bluetooth:
                // Bluetooth satırına tıklayınca panel Bluetooth paneline geçer.
                let mut top = false;
                if !bt_in_dock() {
                    if let Some(on) = self.radios.bluetooth {
                        let note = if on { t!("Açık", "On") } else { t!("Kapalı", "Off") };
                        let kids = content.Children()?;
                        y += self.net_row(gfx, &kids, y, '\u{E702}', "Bluetooth", note, on, net::NetRow::BtOpen)?;
                        top = true;
                    }
                }
                if !self.displays.is_empty() {
                    y = self.bright_rows(gfx, content, y)?;
                    top = true;
                }
                if top {
                    y = self.separator(content, y + (6.0 * s).round())?;
                }
            }
            Mode::Full => {
                y = self.tiles(gfx, content, y)?;
                y = self.toggles(gfx, content, y)?;
                y = self.volume_row(gfx, content, y, true)?;
                y = self.bright_rows(gfx, content, y)?;
                if self.audio_open {
                    y = self.build_mixer(gfx, content, y)?;
                }
                y = self.separator(content, y + (6.0 * s).round())?;
            }
        }
        self.grid(gfx, host, content, y)
    }

    /// Hızlı ayar kutucukları: Wi-Fi, Bluetooth.
    fn tiles(&mut self, gfx: &Gfx, content: &ContainerVisual, y: f32) -> Result<f32> {
        let s = self.s;
        let w = self.width;
        let pad = (16.0 * s).round();
        let gap = (8.0 * s).round();
        let kids = content.Children()?;
        let off_brush: CompositionBrush = self.comp.CreateColorBrushWithColor(color(carlui_core::theme::Rgba(255, 255, 255, 0x14)))?.cast()?;
        let tile_w = ((w - pad * 2.0 - gap) / 2.0).floor();
        let tile_h = (48.0 * s).round();
        let mut tiles = Vec::new();
        for (n, (glyph, label)) in [('\u{E701}', "Wi-Fi"), ('\u{E702}', "Bluetooth")].iter().enumerate() {
            let x = pad + n as f32 * (tile_w + gap);
            let row = self.comp.CreateContainerVisual()?;
            row.SetOffset(v3(x, y))?;
            row.SetSize(v2(tile_w, tile_h))?;
            let (bg, _) = self.rrect(tile_w, tile_h, self.theme.corner(tile_w, tile_h, s), &off_brush)?;
            let (on, _) = self.rrect(tile_w, tile_h, self.theme.corner(tile_w, tile_h, s), &self.accent_brush(true)?)?;
            on.SetOpacity(0.0)?;
            let rk = row.Children()?;
            rk.InsertAtTop(&bg)?;
            rk.InsertAtTop(&on)?;
            // Wi-Fi kutucuğunun ikinci yüzü "Ethernet": kablolu bağlıyken o görünür.
            let mut faces = Vec::new();
            for (glyph, label) in if n == 0 { vec![(*glyph, *label), ('\u{E839}', "Ethernet")] } else { vec![(*glyph, *label)] } {
                let face = self.comp.CreateContainerVisual()?;
                face.SetSize(v2(tile_w, tile_h))?;
                let g = self.text.glyph(gfx, glyph, 16.0 * s, 0.95)?;
                let l = self.text.render(gfx, label, 13.0 * s, true, tile_w - 50.0 * s, 0.95)?;
                let fk = face.Children()?;
                fk.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, 14.0 * s, (tile_h - g.height) / 2.0)?)?;
                fk.InsertAtTop(&self.sprite(&l.surface, l.width, l.height, 42.0 * s, (tile_h - l.height) / 2.0)?)?;
                face.SetOpacity(if faces.is_empty() { 1.0 } else { 0.0 })?;
                rk.InsertAtTop(&face)?;
                faces.push(face);
            }
            kids.InsertAtTop(&row)?;
            self.stagger.push(row.cast()?);
            let faces = (faces.len() == 2).then(|| {
                let eth = faces.pop().unwrap();
                [faces.pop().unwrap(), eth]
            });
            tiles.push(Tile { rect: rect(x, y, tile_w, tile_h), on_layer: on, faces });
        }
        self.bt = tiles.pop();
        self.wifi = tiles.pop();
        // İçerik yeniden kurulunca (ör. ses karıştırıcısı açıldı) son durum korunur.
        self.set_radios(self.radios);
        Ok(y + tile_h + (12.0 * s).round())
    }

    /// Ses kaydırıcısı (`button`: yanında ses bölümü düğmesi).
    fn volume_row(&mut self, gfx: &Gfx, content: &ContainerVisual, y: f32, button: bool) -> Result<f32> {
        let (vol_value, muted) = self.volume.as_ref().map(|v| v.get()).unwrap_or((0.0, false));
        let vol_glyph = if muted || vol_value == 0.0 { '\u{E74F}' } else { '\u{E767}' };
        self.vol = Some(self.slider(gfx, content, vol_glyph, y, if muted { 0.0 } else { vol_value }, button)?);
        if button {
            self.audio_button(gfx, content, y)?;
        }
        Ok(y + (36.0 * self.s).round())
    }

    /// Parlaklığı ayarlanabilen her ekran için bir kaydırıcı. Birden çok ekran
    /// varsa hangisinin ayarlandığı, kaydırıcının üstünde küçük yazıyla görünür.
    fn bright_rows(&mut self, gfx: &Gfx, content: &ContainerVisual, mut y: f32) -> Result<f32> {
        let s = self.s;
        let pad = (16.0 * s).round();
        for i in 0..self.displays.len() {
            if self.many_displays {
                let x = pad + 36.0 * s;
                let t = self.text.render(gfx, &self.displays[i].name, 11.5 * s, false, self.width - x - pad, 0.7)?;
                content.Children()?.InsertAtTop(&self.sprite(&t.surface, t.width, t.height, x, y + (4.0 * s).round())?)?;
                y += (14.0 * s).round();
            }
            let v = self.displays[i].brightness.unwrap_or(0.0);
            let sl = self.slider(gfx, content, '\u{E706}', y, v, false)?;
            self.bright.push(sl);
            y += (36.0 * s).round();
        }
        Ok(y)
    }

    fn separator(&mut self, content: &ContainerVisual, y: f32) -> Result<f32> {
        let pad = (16.0 * self.s).round();
        let sep = self.comp.CreateSpriteVisual()?;
        sep.SetBrush(&self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(self.theme.separator))?)?;
        sep.SetSize(v2(self.width - pad * 2.0, 1.0))?;
        sep.SetOffset(v3(pad, y.round()))?;
        content.Children()?.InsertAtTop(&sep)?;
        self.stagger.push(sep.cast()?);
        Ok(y + (14.0 * self.s).round())
    }

    /// İkon ızgarası (4 sütun): ikon + kısa ad.
    fn grid(&mut self, gfx: &Gfx, host: &mut Host, content: &ContainerVisual, mut y: f32) -> Result<f32> {
        let s = self.s;
        let w = self.width;
        let pad = (16.0 * s).round();
        let kids = content.Children()?;
        let visible: Vec<usize> = (0..host.icons.len()).filter(|&i| !host.icons[i].hidden).collect();
        let cols = 4usize;
        let cell_w = ((w - pad * 2.0) / cols as f32).floor();
        let cell_h = (74.0 * s).round();
        let bg_px = (44.0 * s).round();
        let icon_px = (24.0 * s).round();
        let hover_brush: CompositionBrush = self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(self.theme.hover))?.cast()?;
        let tile_brush: CompositionBrush = self.comp.CreateColorBrushWithColor(color(carlui_core::theme::Rgba(255, 255, 255, 0x10)))?.cast()?;
        if visible.is_empty() {
            let t = self.text.render(gfx, t!("Arka planda çalışan uygulama yok", "No apps running in the background"), 12.5 * s, false, w - pad * 2.0, 0.6)?;
            let v = self.sprite(&t.surface, t.width, t.height, (w - t.width) / 2.0, y + 8.0 * s)?;
            kids.InsertAtTop(&v)?;
            self.stagger.push(v.cast()?);
            y += (40.0 * s).round();
        }
        for (n, &i) in visible.iter().enumerate() {
            let (c, r) = (n % cols, n / cols);
            let x = pad + c as f32 * cell_w;
            let cy = y + r as f32 * cell_h;
            let cell = self.comp.CreateContainerVisual()?;
            cell.SetOffset(v3(x, cy))?;
            cell.SetSize(v2(cell_w, cell_h))?;
            cell.SetCenterPoint(Vector3 { X: cell_w / 2.0, Y: bg_px / 2.0, Z: 0.0 })?;
            let ck = cell.Children()?;
            let (hl, _) = self.rrect(cell_w - 4.0 * s, cell_h - 2.0 * s, self.theme.corner(cell_w, cell_h, s), &hover_brush)?;
            hl.SetOffset(v3(2.0 * s, 0.0))?;
            hl.SetOpacity(0.0)?;
            ck.InsertAtTop(&hl)?;
            let (tile, _) = self.rrect(bg_px, bg_px, self.theme.corner(bg_px, bg_px, s), &tile_brush)?;
            tile.SetOffset(v3(((cell_w - bg_px) / 2.0).round(), (6.0 * s).round()))?;
            ck.InsertAtTop(&tile)?;
            if let Some(surf) = self.icon_surface(gfx, host, i, icon_px) {
                ck.InsertAtTop(&self.sprite(&surf, icon_px, icon_px, (cell_w - icon_px) / 2.0, 6.0 * s + (bg_px - icon_px) / 2.0)?)?;
            }
            let name = &host.icons[i].name;
            let t = self.text.render(gfx, name, 11.5 * s, false, cell_w - 6.0 * s, 0.85)?;
            ck.InsertAtTop(&self.sprite(&t.surface, t.width, t.height, (cell_w - t.width) / 2.0, 6.0 * s + bg_px + 5.0 * s)?)?;
            kids.InsertAtTop(&cell)?;
            self.stagger.push(cell.cast()?);
            self.cells.push(Cell { rect: rect(x, cy, cell_w, cell_h), icon: i, hl });
        }
        y += cell_h * visible.len().div_ceil(cols) as f32;
        y += pad;
        Ok(y.round())
    }

    /// Simgeli kaydırıcı satırı. `button`: sağda ses bölümü düğmesine yer bırak.
    pub(super) fn slider(&self, gfx: &Gfx, content: &ContainerVisual, glyph: char, y: f32, value: f32, button: bool) -> Result<Slider> {
        let s = self.s;
        let w = self.width;
        let pad = (16.0 * s).round();
        let row_h = (36.0 * s).round();
        let row = self.comp.CreateContainerVisual()?;
        row.SetOffset(v3(0.0, y))?;
        let g = self.text.glyph(gfx, glyph, 16.0 * s, 0.9)?;
        row.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad + 2.0 * s, (row_h - g.height) / 2.0)?)?;
        let x0 = pad + 36.0 * s;
        let tw = w - x0 - pad - 8.0 * s - if button { 34.0 * s } else { 0.0 };
        let th = (4.0 * s).round();
        // Ses çubuğu kapağın rengini alabilir (ayar açıksa); parlaklık hep vurgu renginde.
        let sl = self.track(&row, x0, tw, ((row_h - th) / 2.0).round(), y, row_h, value, glyph != '\u{E706}')?;
        content.Children()?.InsertAtTop(&row)?;
        Ok(sl)
    }

    /// Kaydırıcı rayı, dolgusu ve topuzu (`row` içinde, rayın üst kenarı `ty`).
    /// `y`/`row_h`: satırın panel içindeki yeri (isabet alanı için).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn track(&self, row: &ContainerVisual, x0: f32, tw: f32, ty: f32, y: f32, row_h: f32, value: f32, tinted: bool) -> Result<Slider> {
        let s = self.s;
        let rk = row.Children()?;
        let th = (4.0 * s).round();
        let track_brush: CompositionBrush = self.comp.CreateColorBrushWithColor(color(carlui_core::theme::Rgba(255, 255, 255, 0x26)))?.cast()?;
        let (track, _) = self.rrect(tw, th, th / 2.0, &track_brush)?;
        track.SetOffset(v3(x0, ty))?;
        rk.InsertAtTop(&track)?;
        let fill_brush = match self.tint.filter(|_| tinted) {
            Some(c) => self.tint_brush(c)?,
            None => self.accent_brush(true)?,
        };
        let (fill, fill_geom) = self.rrect(tw, th, th / 2.0, &fill_brush)?;
        fill.SetOffset(v3(x0, ty))?;
        rk.InsertAtTop(&fill)?;
        let knob_r = (8.0 * s).round();
        let knob_brush: CompositionBrush = self.comp.CreateColorBrushWithColor(color(carlui_core::theme::Rgba(255, 255, 255, 0xF2)))?.cast()?;
        let (knob, _) = self.rrect(knob_r * 2.0, knob_r * 2.0, knob_r, &knob_brush)?;
        rk.InsertAtTop(&knob)?;
        let mut sl = Slider { cy: ty + th / 2.0, hit: rect(x0 - knob_r, y, tw + knob_r * 2.0, row_h), x0, w: tw, fill, fill_geom, knob, knob_r, value, tw: Tween::still(value) };
        Self::apply_slider(&mut sl, value);
        Ok(sl)
    }

    pub(super) fn apply_slider(sl: &mut Slider, v: f32) {
        sl.value = v.clamp(0.0, 1.0);
        sl.tw = Tween::still(sl.value);
        let fw = (sl.w * sl.value).max(0.01);
        let _ = sl.fill_geom.StopAnimation(h!("Size"));
        let _ = sl.knob.StopAnimation(h!("Offset.X"));
        let _ = sl.fill_geom.SetSize(v2(fw, sl.fill_geom.Size().map(|s| s.Y).unwrap_or(4.0)));
        let _ = sl.fill.SetSize(v2(fw, sl.fill_geom.Size().map(|s| s.Y).unwrap_or(4.0)));
        let _ = sl.knob.SetOffset(v3(sl.x0 + fw - sl.knob_r, sl.cy - sl.knob_r));
    }

    /// Kaydırıcıyı `v`'ye `ms` içinde, hızlı başlayıp yumuşakça durarak kaydırır.
    pub(super) fn glide_slider(comp: &Compositor, sl: &mut Slider, v: f32, ms: i64) -> Result<()> {
        Self::move_slider(comp, sl, v, ms, true)
    }

    /// `ease`: tıklama kayması (hızlı başlar, yumuşakça durur). Kapalıyken
    /// `FOLLOW_CURVE`: sürüklerken her harekette yeniden hedeflenir; ilk anda en
    /// hızlı olduğu için kaydırıcı hemen kımıldar ve imlece akarak yetişir.
    fn move_slider(comp: &Compositor, sl: &mut Slider, v: f32, ms: i64, ease: bool) -> Result<()> {
        sl.value = v.clamp(0.0, 1.0);
        // Ekranda şu an görünen değerden başlar (bkz. `Tween`): geri sıçrama yok.
        let from = if ease { sl.tw.retarget(sl.value, ms as f32, true) } else { sl.tw.follow(sl.value, ms as f32) };
        let width = |f: f32| (sl.w * f).max(0.01);
        let th = sl.fill_geom.Size()?.Y;
        // Görsel tam genişlikte: geometri büyürken kırpılmasın.
        sl.fill.SetSize(v2(sl.w, th))?;
        let ((x1, y1), (x2, y2)) = if ease { carlui_ui::motion::GLIDE_CURVE } else { carlui_ui::motion::FOLLOW_CURVE };
        let ease = comp.CreateCubicBezierEasingFunction(v2(x1, y1), v2(x2, y2))?;
        let lin = comp.CreateLinearEasingFunction()?;
        let a = comp.CreateVector2KeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(0.0, v2(width(from), th), &lin)?;
        a.InsertKeyFrameWithEasingFunction(1.0, v2(width(sl.value), th), &ease)?;
        a.SetDuration(carlui_ui::motion::ts(ms))?;
        sl.fill_geom.StartAnimation(h!("Size"), &a)?;
        let k = comp.CreateScalarKeyFrameAnimation()?;
        k.InsertKeyFrameWithEasingFunction(0.0, sl.x0 + width(from) - sl.knob_r, &lin)?;
        k.InsertKeyFrameWithEasingFunction(1.0, sl.x0 + width(sl.value) - sl.knob_r, &ease)?;
        k.SetDuration(carlui_ui::motion::ts(ms))?;
        sl.knob.StartAnimation(h!("Offset.X"), &k)?;
        Ok(())
    }

    /// `press`: tıklama anı; kaydırıcı tıklanan yere kayarak gider. Kayma
    /// sürerken sürükleme imleci yumuşakça izler, sonra doğrudan izler.
    pub(super) fn set_slider_from_x(&mut self, which: Hit, x: i32, press: bool) {
        let lx = (x - self.panel.left) as f32;
        let animate = self.motion.speed > 0.0;
        let comp = self.comp.clone();
        let sl = match which {
            Hit::Volume => self.vol.as_mut(),
            Hit::Bright(i) => self.bright.get_mut(i),
            Hit::AppVol(i) => self.app_sliders.get_mut(i),
            _ => None,
        };
        let Some(sl) = sl else { return };
        let v = ((lx - sl.x0) / sl.w).clamp(0.0, 1.0);
        // Yer değişmedi (düşey hareket): yeniden çizilecek ve yazılacak bir şey yok.
        if !press && v == sl.tw.target() {
            return;
        }
        let clicking = sl.tw.eased() && sl.tw.left_ms() > 0.0;
        let glided = match press {
            true if animate => Self::glide_slider(&comp, sl, v, SLIDER_GLIDE_MS).is_ok(),
            // Tıklama kayması sürerken farenin bir iki piksel oynaması onu kesmez.
            false if clicking && (v - sl.tw.target()).abs() < 0.015 => true,
            // Sürükleme: her harekette ekranda görünen yerden yeniden hedeflenir,
            // imlece akarak yetişir. Sesin gerçekten değişmesi beklenmez.
            false if animate => Self::move_slider(&comp, sl, v, carlui_ui::motion::FOLLOW_MS, false).is_ok(),
            _ => false,
        };
        if !glided {
            Self::apply_slider(sl, v);
        }
        match which {
            Hit::Volume => {
                // Ses yazmaları da sıraya girer (bkz. `volume_queue`).
                if let Some(r) = self.volume.as_ref().and_then(|vol| vol.share()) {
                    volume_queue::send("ana", Target::Master(r), Some(v), None);
                }
            }
            Hit::AppVol(i) => {
                let Some(a) = self.apps.get_mut(i) else { return };
                let silent = |a: &crate::audio::App| a.muted || a.volume == 0.0;
                let was = silent(a);
                a.set_volume(v);
                crate::levels::remember(&a.exe, a.volume, a.muted);
                if silent(a) != was {
                    self.set_app_muted_look(i);
                }
            }
            // DDC/CI yavaş: değer sıraya girer, monitöre yetişebildiği kadarı
            // ve mutlaka sonuncusu gider; kaydırıcı hiç beklemez.
            Hit::Bright(i) => {
                if let Some(d) = self.displays.get_mut(i) {
                    d.brightness = Some(v);
                    displays::set(&d.id, displays::BRIGHTNESS, displays::Level::Part(v));
                }
            }
            _ => {}
        }
    }
}
