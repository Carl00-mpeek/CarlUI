//! Ağ: fiziksel bağdaştırıcılardan alma ve gönderme hızı grafikleri, bağlantı
//! hızı ve açılıştan beri toplam trafik. Uygulama başına ağ hızı İşlemler
//! sekmesindedir (yönetici gerekir); burası yetkisiz de çalışır.

use super::{stat, stat_row, title};
use crate::{
    draw::{bytes, speed, Align, Painter, GREEN, R, TEXT},
    App,
};

/// Grafik tavanı en az 100 KB/sn: boşta küçük dalgalanmalar dağ gibi görünmesin.
pub const FLOOR: f32 = 100.0 * 1024.0;

/// Bağlantı hızı: "1 Gb/sn", "866,7 Mb/sn".
pub fn link_speed(bps: u64) -> String {
    if bps == 0 || bps == u64::MAX {
        return "—".into();
    }
    let s = t!("/sn", "/s");
    if bps >= 1_000_000_000 {
        format!("{} Gb{s}", one(bps as f64 / 1e9))
    } else {
        format!("{} Mb{s}", one(bps as f64 / 1e6))
    }
}

/// Tek ondalık, gereksizse ondalıksız; Türkçede virgül ("866,7", "1").
fn one(v: f64) -> String {
    let s = format!("{v:.1}");
    let s = s.strip_suffix(".0").unwrap_or(&s).to_string();
    if carlui_core::lang::is_tr() { s.replace('.', ",") } else { s }
}

/// Bağdaştırıcının gösterilen adı.
pub fn kind(app: &App) -> &'static str {
    let n = &app.sampler.net;
    if !n.up {
        t!("Ağ", "Network")
    } else if n.wifi {
        "Wi-Fi"
    } else {
        "Ethernet"
    }
}

pub fn paint(app: &App, p: &mut Painter, area: R) -> f32 {
    let sm = &app.sampler;
    let n = &sm.net;
    title(p, area, kind(app), if n.up { &n.desc } else { "" });
    if !n.up {
        p.text(t!("Bağlı ağ bağdaştırıcısı yok.", "No connected network adapter."), R::new(area.x, area.y + 60.0, area.w, 30.0), 13.0, false, TEXT, 0.6, Align::Left);
        return 0.0;
    }
    let gh = ((area.h - 50.0 - 200.0) / 2.0).max(110.0);
    let mut y = area.y + 50.0;
    for (label, now, hist, color) in [(t!("Alma", "Receive"), sm.rx_bps, &sm.rx_hist, p.accent), (t!("Gönderme", "Send"), sm.tx_bps, &sm.tx_hist, GREEN)] {
        let (vals, top) = crate::sample::scaled(hist, FLOOR);
        p.text(&format!("{label} {}", speed_or_zero(now)), R::new(area.x, y, 300.0, 22.0), 12.0, false, TEXT, 0.6, Align::Left);
        p.text(&format!("{} {}", t!("tavan", "scale"), speed(top as f64)), R::new(area.right() - 300.0, y, 300.0, 22.0), 12.0, false, TEXT, 0.45, Align::Right);
        p.graph(crate::sample::len(), R::new(area.x, y + 22.0, area.w, gh - 22.0), &vals, color);
        y += gh + 10.0;
    }
    let cards = stat_row(area, y + 4.0, 4, 82.0);
    stat(p, cards[0], t!("Alma", "Receive"), &speed_or_zero(sm.rx_bps), "", None);
    stat(p, cards[1], t!("Gönderme", "Send"), &speed_or_zero(sm.tx_bps), "", None);
    stat(p, cards[2], t!("Bağlantı hızı", "Link speed"), &link_speed(n.link_bps), "", None);
    stat(p, cards[3], t!("Bağdaştırıcı", "Adapter"), if n.wifi { "Wi-Fi" } else { "Ethernet" }, if n.name == kind(app) { "" } else { &n.name }, None);
    let cards = stat_row(area, y + 96.0, 2, 82.0);
    let since = t!("açılıştan beri", "since startup");
    stat(p, cards[0], t!("Toplam alınan", "Total received"), &bytes(n.rx as f64), since, None);
    stat(p, cards[1], t!("Toplam gönderilen", "Total sent"), &bytes(n.tx as f64), since, None);
    0.0
}

/// `speed` 1 KB/sn altını "0" yazar; burada birimiyle "0 KB/sn".
pub fn speed_or_zero(b: f64) -> String {
    if b < 1024.0 { format!("0 KB{}", t!("/sn", "/s")) } else { speed(b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_speed_units() {
        assert_eq!(link_speed(0), "—");
        assert_eq!(link_speed(u64::MAX), "—");
        assert!(link_speed(1_000_000_000).starts_with("1"), "{}", link_speed(1_000_000_000));
        assert!(link_speed(1_000_000_000).contains("Gb"));
        assert!(link_speed(100_000_000).contains("Mb"));
    }
}
