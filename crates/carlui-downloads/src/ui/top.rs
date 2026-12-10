//! Üst çubuk (bağlantı kutusu + İndir), soldaki süzgeçler ve alttaki durum satırı.

use super::{Ui, A, PAD};
use crate::filter::{count, Filter};
use carlui_ui::paint::{Align, Painter, R, TEXT};

/// Gövdenin başladığı yükseklik.
pub const TOP: f32 = 60.0;
pub const SIDE_W: f32 = 190.0;
const ROW: f32 = 34.0;

impl Ui {
    pub(super) fn paint_top(&mut self, p: &mut Painter<A>, w: f32) {
        let (y, bh) = (12.0, 34.0);
        let right = w - PAD;
        let info = t!(
            "İndirme bağlantısını yapıştır, İndir'e bas. Tarayıcıdaki indirmeleri CarlUI kendiliğinden yakalar. Dosyalar türüne göre indirme klasörünün altına gider; klasör Ayarlar > İndirmeler'den seçilir.",
            "Paste a download link and press Download. CarlUI picks up browser downloads by itself. Files are sorted by type under the download folder, which you can choose in Settings > Downloads."
        );
        self.info.button(p, right - 16.0, y + bh / 2.0, info, A::Info);
        let go = R::new(right - 16.0 - 12.0 - 110.0, y, 110.0, bh);
        p.button(go, Some('\u{E896}'), t!("İndir", "Download"), A::Add, !self.url.text.trim().is_empty(), false);
        self.url.paint(p, R::new(PAD, y, go.x - 10.0 - PAD, bh), true, t!("İndirme bağlantısı (https://…)", "Download link (https://…)"), A::Url);
    }

    pub(super) fn paint_side(&mut self, p: &mut Painter<A>, area: R) {
        p.card(area);
        let mut y = area.y + 6.0;
        for (i, f) in Filter::LIST.iter().enumerate() {
            // Türlerin başına ince ayraç.
            if i == 3 {
                p.fill(R::new(area.x + 12.0, y + 4.0, area.w - 24.0, 1.0), 0xFFFFFF, 0.08);
                y += 9.0;
            }
            let r = R::new(area.x + 6.0, y, area.w - 12.0, ROW - 2.0);
            if self.filter == i {
                p.round(r, 6.0, p.accent, 0.2);
            } else if p.hover(r) {
                p.round(r, 6.0, 0xFFFFFF, 0.07);
            }
            p.glyph(f.glyph(), R::new(r.x + 6.0, r.y, 22.0, r.h), 14.0, TEXT, 0.85);
            p.text(f.label(), R::new(r.x + 34.0, r.y, r.w - 34.0 - 40.0, r.h), 13.0, self.filter == i, TEXT, 0.92, Align::Left);
            let n = count(&self.items, *f);
            if n > 0 {
                p.text(&n.to_string(), R::new(r.right() - 44.0, r.y, 36.0, r.h), 12.0, false, TEXT, 0.5, Align::Right);
            }
            p.hit(r, A::Filter(i));
            y += ROW;
        }
        let done = self.items.iter().any(|i| !i.state.live());
        let b = R::new(area.x + 10.0, area.bottom() - 10.0 - 32.0, area.w - 20.0, 32.0);
        if b.y > y {
            p.button(b, Some('\u{E894}'), t!("Bitenleri temizle", "Clear finished"), A::Clear, done, false);
        }
    }

    pub(super) fn paint_status(&mut self, p: &mut Painter<A>, r: R) {
        let line = match &self.note {
            Some((s, _)) => s.clone(),
            None => {
                let live: Vec<_> = self.items.iter().filter(|i| i.state == carlui_dl::store::State::Running).collect();
                if live.is_empty() {
                    t!(format!("{} indirme", self.items.len()), format!("{} downloads", self.items.len()))
                } else {
                    let speed: f64 = live.iter().map(|i| i.speed).sum();
                    t!(format!("{} indirme sürüyor · {}", live.len(), crate::fmt::speed(speed)), format!("{} downloading · {}", live.len(), crate::fmt::speed(speed)))
                }
            }
        };
        p.text(&line, r, 12.0, false, TEXT, 0.6, Align::Left);
    }
}
