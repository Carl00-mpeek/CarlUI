//! "i" düğmesi: açıklama sayfada yazmaz, bu düğmenin arkasında durur. Üstünde
//! 1 sn bekleyince cam baloncukta açılır, fare ayrılınca kapanır; tıklanınca
//! sabitlenir (fare ayrılsa da açık kalır), ikinci tıklama ya da Esc kapatır.

use carlui_ui::paint::{mix, wrap, Align, Painter, R, TEXT};
use std::time::{Duration, Instant};

const SIZE: f32 = 16.0;
pub const DELAY: Duration = Duration::from_millis(1000);
const MAX_W: f32 = 320.0;
const FONT: f32 = 12.5;
const LINE: f32 = 18.0;
const PAD: f32 = 12.0;

#[derive(Default)]
pub struct Info {
    pinned: bool,
    since: Option<Instant>,
    /// Bu karede düğmenin yeri ve metni.
    at: Option<(R, String)>,
}

impl Info {
    /// Düğmeyi çizer (`x` sol kenar, `cy` dikey orta); tıklayınca `act`.
    pub fn button<A: Clone>(&mut self, p: &mut Painter<A>, x: f32, cy: f32, text: &str, act: A) {
        let r = R::new(x, cy - SIZE / 2.0, SIZE, SIZE);
        let hot = p.hover(r.inset(-4.0));
        let on = hot || self.pinned;
        if on {
            p.round(r.inset(-2.0), SIZE / 2.0 + 2.0, 0xFFFFFF, 0.10);
        }
        p.glyph('\u{E946}', r, 14.0, if on { mix(TEXT, p.accent, 1.0) } else { TEXT }, if on { 0.95 } else { 0.5 });
        p.hit(r.inset(-4.0), act);
        match (hot, self.since) {
            (true, None) => self.since = Some(Instant::now()),
            (false, _) => self.since = None,
            _ => {}
        }
        self.at = Some((r, text.to_string()));
    }

    pub fn toggle(&mut self) {
        self.pinned = !self.pinned;
    }

    /// Açıksa kapatır; kapattıysa `true`.
    pub fn dismiss(&mut self) -> bool {
        std::mem::take(&mut self.pinned)
    }

    fn open(&self) -> bool {
        self.pinned || self.since.is_some_and(|t| t.elapsed() >= DELAY)
    }

    /// Bekleme sürüyor: süre dolunca yeniden çizilmeli.
    pub fn waiting(&self) -> bool {
        self.since.is_some() && !self.open()
    }

    /// Karenin sonunda, her şeyin üstüne baloncuğu çizer.
    pub fn finish<A: Clone>(&mut self, p: &mut Painter<A>, w: f32, h: f32, block: A) {
        let Some((a, text)) = self.at.take() else { return };
        if !self.open() {
            return;
        }
        let inner = MAX_W.min(w - 32.0) - 2.0 * PAD;
        let lines = wrap(&text, inner, |s| p.fonts.width(s, FONT, false));
        let tw = lines.iter().map(|l| p.fonts.width(l, FONT, false)).fold(0.0, f32::max).min(inner);
        let (bw, bh) = (tw + 2.0 * PAD, lines.len() as f32 * LINE + 2.0 * PAD - 2.0);
        let x = (a.right() + 10.0 - bw).clamp(8.0, (w - 8.0 - bw).max(8.0));
        let y = if a.bottom() + 8.0 + bh < h - 8.0 { a.bottom() + 8.0 } else { (a.y - 8.0 - bh).max(8.0) };
        let r = R::new(x, y, bw, bh);
        carlui_ui::tone::literal(|| p.round(R::new(r.x, r.y + 3.0, r.w, r.h), 8.0, 0x000000, 0.25));
        p.round(r, 8.0, 0x16161C, 0.96);
        p.outline(r, 8.0, 0xFFFFFF, 0.14);
        for (i, l) in lines.iter().enumerate() {
            p.text(l, R::new(r.x + PAD, r.y + PAD - 1.0 + i as f32 * LINE, r.w - 2.0 * PAD + 2.0, LINE), FONT, false, TEXT, 0.9, Align::Left);
        }
        p.hit(r, block);
    }
}
