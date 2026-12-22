//! Seçili indirmenin paneli: ad, bağlantı (kopyalanabilir), konum ve
//! duruma göre düğmeler.

use super::{list::tint, Ui, A};
use crate::{fmt, short::shorten};
use carlui_dl::store::State;
use carlui_ui::paint::{Align, Painter, R, TEXT};

pub const HEIGHT: f32 = 164.0;
const BTN_H: f32 = 34.0;

impl Ui {
    pub(super) fn paint_detail(&mut self, p: &mut Painter<A>, area: R) {
        p.card(area);
        let Some(it) = self.selected().cloned() else {
            p.text(t!("Bir indirme seç", "Select a download"), area, 13.0, false, TEXT, 0.5, Align::Center);
            return;
        };
        let x = area.x + 16.0;
        let cw = area.w - 32.0;
        let name = shorten(p, &it.name, 15.0, cw);
        p.text(&name, R::new(x, area.y + 12.0, cw, 22.0), 15.0, true, TEXT, 0.95, Align::Left);
        let (c, a) = tint(&it);
        p.text(&fmt::status(&it), R::new(x, area.y + 34.0, cw, 18.0), 12.0, false, c, a, Align::Left);

        // Bağlantı ve konum; bağlantının yanında kopyala.
        let lw = 64.0;
        let copy = R::new(area.right() - 16.0 - 30.0, area.y + 58.0, 30.0, 24.0);
        let rows = [(t!("Bağlantı", "Link"), it.url.as_str(), copy.x - 8.0 - (x + lw)), (t!("Konum", "Location"), it.path.as_str(), cw - lw)];
        for (i, (label, value, w)) in rows.iter().enumerate() {
            let y = area.y + 58.0 + i as f32 * 24.0;
            p.text(label, R::new(x, y, lw, 24.0), 12.0, false, TEXT, 0.55, Align::Left);
            let s = shorten(p, value, 12.0, *w);
            p.text(&s, R::new(x + lw, y, *w, 24.0), 12.0, false, TEXT, 0.88, Align::Left);
        }
        let hot = p.hover(copy);
        p.round(copy, 6.0, if hot { p.accent } else { 0xFFFFFF }, if hot { 0.26 } else { 0.05 });
        p.glyph('\u{E8C8}', copy, 13.0, TEXT, if hot { 0.95 } else { 0.7 });
        p.hit(copy, A::Copy);

        // Düğmeler: soldan sağa, duruma göre.
        let mut acts: Vec<(char, &str, A, bool)> = Vec::new();
        match it.state {
            State::Done => {
                acts.push(('\u{E8E5}', t!("Aç", "Open"), A::Open, false));
                acts.push(('\u{E838}', t!("Klasörü aç", "Open folder"), A::Reveal, false));
                acts.push(('\u{E72C}', t!("Yeniden indir", "Download again"), A::Retry, false));
            }
            State::Running => {
                acts.push(('\u{E769}', t!("Duraklat", "Pause"), A::Pause, false));
                acts.push(('\u{E711}', t!("İptal", "Cancel"), A::Cancel, true));
            }
            State::Paused => {
                acts.push(('\u{E768}', t!("Sürdür", "Resume"), A::Resume, false));
                acts.push(('\u{E711}', t!("İptal", "Cancel"), A::Cancel, true));
            }
            State::Failed | State::Cancelled => {
                acts.push(('\u{E72C}', t!("Yeniden dene", "Retry"), A::Retry, false));
            }
        }
        if !it.state.live() {
            acts.push(('\u{E74D}', t!("Listeden kaldır", "Remove"), A::Remove, false));
        }
        let y = area.bottom() - 14.0 - BTN_H;
        let mut bx = x;
        for (g, label, act, danger) in acts {
            let bw = p.fonts.width(label, 13.0, false) + 22.0 + 28.0;
            if bx + bw > area.right() - 16.0 {
                break;
            }
            p.button(R::new(bx, y, bw, BTN_H), Some(g), label, act, true, danger);
            bx += bw + 8.0;
        }
    }
}
