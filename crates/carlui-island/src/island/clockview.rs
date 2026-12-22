//! Bu modül adanın sayaç ve çalan alarm kartlarını çiziyor. Sorun: süreyi
//! duraklatmak ya da alarmı susturmak için uygulama penceresi aranmasın.
//! Çözüm: ada aşağı doğru küçük bir kart olarak açılır; her sayaç bir satır
//! (süre, duraklat/sürdür, sıfırla), alarm ise büyük saat ve iki düğmedir
//! (Ertele / Kapat).

use super::*;
use carlui_core::sched::Which;

/// Kartta bir satır.
pub struct TimerRow {
    pub which: Which,
    pub time: String,
    pub label: String,
    pub paused: bool,
}

pub struct AlarmView {
    /// Aynı alarm yeniden çizilirken giriş animasyonu tekrarlanmasın.
    pub key: i64,
    pub time: String,
    pub label: String,
    /// Aynı anda çalan başka alarm sayısı.
    pub more: usize,
}

const PAD: f32 = 16.0;

impl Island {
    /// Yuvarlak köşeli zemin + ortasında glif.
    #[allow(clippy::too_many_arguments)]
    fn round_glyph(&self, gfx: &Gfx, kids: &VisualCollection, glyph: char, x: f32, y: f32, d: f32, radius: f32, accent: bool) -> Result<ContainerVisual> {
        let brush = if accent { self.accent_brush()? } else { self.solid(Rgba(255, 255, 255, 0x1F))? };
        let b = self.comp.CreateContainerVisual()?;
        let (bg, _) = self.rrect(d, d, radius, &brush)?;
        b.Children()?.InsertAtTop(&bg)?;
        let g = carlui_ui::tone::literal_if(accent, || self.text.glyph(gfx, glyph, (d * 0.44).round(), 0.94))?;
        b.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, (d - g.width) / 2.0, (d - g.height) / 2.0)?)?;
        b.SetSize(v2(d, d))?;
        b.SetCenterPoint(Vector3 { X: d / 2.0, Y: d / 2.0, Z: 0.0 })?;
        Self::place(&b, x, y)?;
        kids.InsertAtTop(&b)?;
        Ok(b)
    }

    pub(super) fn build_timer(&mut self, gfx: &Gfx, kids: &VisualCollection, m: &Model) -> Result<(f32, f32)> {
        let s = self.s;
        let (w, pad) = ((320.0 * s).round(), (PAD * s).round());
        let (badge, btn, gap) = ((36.0 * s).round(), (30.0 * s).round(), (8.0 * s).round());
        let mut y = pad;
        for r in &m.timers {
            let down = r.which == Which::Countdown;
            self.round_glyph(gfx, kids, if down { '\u{E916}' } else { '\u{E823}' }, pad, y, badge, badge / 2.0, true)?;

            // Düğmeler sağdan sola: sıfırla, duraklat/sürdür.
            let by = y + ((badge - btn) / 2.0).round();
            let rx = w - pad - btn;
            let px = rx - gap - btn;
            for (code, x, g) in [(0u8, px, if r.paused { '\u{E768}' } else { '\u{E769}' }), (1, rx, '\u{E72C}')] {
                self.round_glyph(gfx, kids, g, x, by, btn, btn / 2.0, false)?;
                self.hits.push((Hit::TimerBtn(r.which, code), RECT { left: x as i32, top: by as i32, right: (x + btn) as i32, bottom: (by + btn) as i32 }));
            }

            let tx = pad + badge + 12.0 * s;
            let tmax = px - gap - tx;
            let (t, _, th) = self.label(gfx, &r.time, 18.0, true, tmax, if r.paused { 0.6 } else { 0.98 })?;
            let name = match (r.label.is_empty(), down) {
                (false, _) => r.label.as_str(),
                (true, true) => t!("Geri sayım", "Countdown"),
                (true, false) => t!("Kronometre", "Stopwatch"),
            };
            let name = if r.paused { format!("{name}{}", t!(" · duraklatıldı", " · paused")) } else { name.to_string() };
            let (n, _, nh) = self.label_wrap(gfx, &name, 11.5, false, tmax, 64.0 * s, 0.6)?;
            let ty = y + ((badge - th - nh) / 2.0).max(0.0);
            Self::place(&t, tx, ty)?;
            Self::place(&n, tx, ty + th)?;
            kids.InsertAtTop(&t)?;
            kids.InsertAtTop(&n)?;
            y += badge.max(th + nh) + 14.0 * s;
        }
        Ok((w, (y - 14.0 * s + pad).round()))
    }

    pub(super) fn build_alarm(&mut self, gfx: &Gfx, kids: &VisualCollection, m: &Model) -> Result<(f32, f32)> {
        let s = self.s;
        let Some(a) = m.alarm.as_ref() else { return Ok((84.0 * s, 30.0 * s)) };
        let quiet = a.key == self.alarm_key;
        self.alarm_key = a.key;
        let (w, pad, d) = ((380.0 * s).round(), (PAD * s).round(), (46.0 * s).round());

        let bell = self.round_glyph(gfx, kids, '\u{EA8F}', pad, pad, d, 14.0 * s, true)?;
        if !quiet {
            bell.SetScale(Vector3 { X: 0.4, Y: 0.4, Z: 1.0 })?;
            self.motion.scale(&bell, 1.0, 0.5, 60, 70)?;
        }

        let tx = pad + d + 14.0 * s;
        let tmax = w - tx - pad;
        let (t, _, th) = self.label(gfx, &a.time, 22.0, true, tmax, 0.98)?;
        let mut name = if a.label.is_empty() { "Alarm".to_string() } else { a.label.clone() };
        if a.more > 0 {
            name += &format!(" · +{}", a.more);
        }
        let (n, _, nh) = self.label_wrap(gfx, &name, 13.0, false, tmax, 120.0 * s, 0.7)?;
        let ty = pad + ((d - th - nh) / 2.0).max(0.0);
        Self::place(&t, tx, ty)?;
        Self::place(&n, tx, ty + th)?;
        kids.InsertAtTop(&t)?;
        kids.InsertAtTop(&n)?;
        self.stagger(&t, ty, 60, quiet)?;
        self.stagger(&n, ty + th, 100, quiet)?;

        let by = (pad + d).max(ty + th + nh) + 14.0 * s;
        let bh = (34.0 * s).round();
        let gap = 8.0 * s;
        let bw = ((w - 2.0 * pad - gap) / 2.0).round();
        for (k, text) in [(0u8, t!("Ertele (5 dk)", "Snooze (5 min)")), (1, t!("Kapat", "Dismiss"))] {
            let main = k == 1;
            let x = pad + k as f32 * (bw + gap);
            let brush = if main { self.accent_brush()? } else { self.solid(Rgba(255, 255, 255, 0x1C))? };
            let b = self.comp.CreateContainerVisual()?;
            let (rect, _) = self.rrect(bw, bh, bh / 2.0, &brush)?;
            b.Children()?.InsertAtTop(&rect)?;
            let (t, tw, th) = carlui_ui::tone::literal_if(main, || self.label(gfx, text, 12.5, main, bw - 12.0 * s, if main { 0.98 } else { 0.85 }))?;
            Self::place(&t, (bw - tw) / 2.0, (bh - th) / 2.0)?;
            b.Children()?.InsertAtTop(&t)?;
            b.SetSize(v2(bw, bh))?;
            b.SetCenterPoint(Vector3 { X: bw / 2.0, Y: bh / 2.0, Z: 0.0 })?;
            Self::place(&b, x, by)?;
            kids.InsertAtTop(&b)?;
            self.stagger(&b, by, 140 + 45 * k as i64, quiet)?;
            if main {
                self.breathe(&b)?;
            }
            self.hits.push((Hit::AlarmBtn(k), RECT { left: x as i32, top: by as i32, right: (x + bw) as i32, bottom: (by + bh) as i32 }));
        }
        Ok((w, (by + bh + pad).round()))
    }
}
