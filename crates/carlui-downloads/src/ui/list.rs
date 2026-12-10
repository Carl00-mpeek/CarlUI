//! İndirme listesi: tür simgesi, ad, durum satırı, süren indirmede ilerleme
//! çubuğu; sağda tarih. Çift tıklama açar / sürdürür.

use super::{Ui, A, BLUE};
use crate::{filter::glyph, fmt};
use carlui_dl::{
    store::{Item, State},
    Category,
};
use carlui_ui::paint::{Align, Painter, GREEN, ORANGE, R, RED, TEXT};

const ROW: f32 = 58.0;

/// Durum satırının rengi.
pub fn tint(it: &Item) -> (u32, f32) {
    match it.state {
        State::Failed => (RED, 0.95),
        State::Paused => (ORANGE, 0.9),
        State::Done => (GREEN, 0.85),
        _ => (TEXT, 0.6),
    }
}

impl Ui {
    pub(super) fn paint_list(&mut self, p: &mut Painter<A>, area: R) {
        p.card(area);
        self.rows = ((area.h - 8.0) / ROW).floor().max(1.0) as usize;
        self.scroll = self.scroll.min(self.view.len().saturating_sub(self.rows));
        if self.view.is_empty() {
            let msg = if self.items.is_empty() { t!("Henüz indirme yok", "No downloads yet") } else { t!("Bu süzgeçte indirme yok", "Nothing here") };
            p.glyph('\u{E896}', R::new(area.x, area.y + area.h / 2.0 - 46.0, area.w, 40.0), 28.0, TEXT, 0.3);
            p.text(msg, R::new(area.x, area.y + area.h / 2.0, area.w, 24.0), 13.0, false, TEXT, 0.6, Align::Center);
            return;
        }
        let end = (self.scroll + self.rows).min(self.view.len());
        for k in self.scroll..end {
            let it = &self.items[self.view[k]];
            let r = R::new(area.x + 4.0, area.y + 4.0 + (k - self.scroll) as f32 * ROW, area.w - 16.0, ROW - 2.0);
            if self.sel == Some(it.id) {
                p.round(r, 6.0, p.accent, 0.2);
            } else if p.hover(r) {
                p.round(r, 6.0, 0xFFFFFF, 0.07);
            }
            let icon = R::new(r.x + 8.0, r.y + 11.0, 34.0, 34.0);
            p.round(icon, 8.0, BLUE, if it.state == State::Done { 0.9 } else { 0.55 });
            p.glyph(glyph(Category::of(&it.name)), icon, 16.0, TEXT, 0.9);
            let right_w = 110.0;
            let tw = r.w - 54.0 - right_w;
            p.text(&it.name, R::new(r.x + 54.0, r.y + 7.0, tw, 20.0), 13.0, true, TEXT, 0.95, Align::Left);
            let (c, a) = tint(it);
            if it.state.live() {
                p.bar(R::new(r.x + 54.0, r.y + 30.0, tw, 4.0), fmt::frac(it), BLUE);
                p.text(&fmt::status(it), R::new(r.x + 54.0, r.y + 36.0, tw, 18.0), 11.5, false, c, a, Align::Left);
            } else {
                p.text(&fmt::status(it), R::new(r.x + 54.0, r.y + 28.0, tw, 18.0), 11.5, false, c, a, Align::Left);
            }
            p.text(&fmt::when(it.added), R::new(r.right() - right_w, r.y, right_w - 8.0, r.h), 11.5, false, TEXT, 0.5, Align::Right);
            p.hit(r, A::Row(it.id));
        }
        if self.view.len() > self.rows {
            let track = area.h - 12.0;
            let th = (track * self.rows as f32 / self.view.len() as f32).max(24.0);
            let max = self.view.len() - self.rows;
            let ty = area.y + 6.0 + (track - th) * self.scroll as f32 / max as f32;
            p.round(R::new(area.right() - 8.0, ty, 4.0, th), 2.0, TEXT, 0.25);
        }
    }
}
