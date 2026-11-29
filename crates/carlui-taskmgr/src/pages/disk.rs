//! Disk: Performans listesinde seçili fiziksel diskin etkinlik grafiği,
//! okuma/yazma hızı, sıcaklık, sağlık ve birimlerin doluluğu.

use super::{stat, stat_row, title};
use crate::{
    draw::{bytes, speed, Align, Painter, GREEN, ORANGE, R, RED, TEXT},
    pages::cpu::temp_color,
    App,
};

pub fn paint(app: &App, p: &mut Painter, area: R) -> f32 {
    let sm = &app.sampler;
    let i = app.perf_disk.min(sm.disks.len().saturating_sub(1));
    let Some(d) = sm.disks.get(i) else {
        title(p, area, "Disk", "");
        p.text(t!("Disk bulunamadı.", "No disk found."), R::new(area.x, area.y + 60.0, area.w, 30.0), 13.0, false, TEXT, 0.6, Align::Left);
        return 0.0;
    };
    let vols = d.volumes.join(" ");
    let name = if vols.is_empty() { format!("Disk {}", d.index) } else { format!("Disk {} ({vols})", d.index) };
    title(p, area, &name, &d.model);

    // Üstte etkinlik grafiği, altında iki sıra kart.
    let cards_h = 82.0 * 2.0 + 10.0;
    let y = area.y + 50.0;
    let gh = (area.h - 50.0 - cards_h - 14.0).max(120.0);
    p.text(&format!("{} {}", t!("Etkinlik", "Activity"), carlui_core::lang::pct(d.active)), R::new(area.x, y, 300.0, 22.0), 12.0, false, TEXT, 0.6, Align::Left);
    p.text(&t!(format!("Okuma {} · Yazma {}", speed(d.read_bps), speed(d.write_bps)), format!("Read {} · Write {}", speed(d.read_bps), speed(d.write_bps))), R::new(area.right() - 360.0, y, 360.0, 22.0), 12.0, false, TEXT, 0.45, Align::Right);
    if let Some(h) = sm.disk_hist.get(i) {
        p.graph(crate::sample::len(), R::new(area.x, y + 22.0, area.w, gh - 22.0), &h.0, 0x5FD3C6);
    }

    let y = y + gh + 14.0;
    let kind = if d.ssd { "SSD" } else { "HDD" };
    let c = stat_row(area, y, 4, 82.0);
    stat(p, c[0], t!("Etkinlik", "Activity"), &carlui_core::lang::pct(d.active), "", None);
    stat(p, c[1], t!("Okuma", "Read"), &speed_or_zero(d.read_bps), "", None);
    stat(p, c[2], t!("Yazma", "Write"), &speed_or_zero(d.write_bps), "", None);
    match d.temp {
        Some(t) => stat(p, c[3], t!("Sıcaklık", "Temperature"), &format!("{t:.0} °C"), "", Some(temp_color(t - 15.0))),
        None => stat(p, c[3], t!("Sıcaklık", "Temperature"), "—", t!("okunamıyor", "unavailable"), None),
    }

    let c = stat_row(area, y + 92.0, 4, 82.0);
    let (verdict, why) = d.verdict();
    let vc = match verdict {
        "Kötü" => RED,
        "Dikkat" => ORANGE,
        _ => GREEN,
    };
    let shown = match (verdict, carlui_core::lang::is_tr()) {
        (v, true) => v,
        ("Kötü", false) => "Bad",
        ("Dikkat", false) => "Caution",
        _ => "Good",
    };
    stat(p, c[0], t!("Sağlık", "Health"), shown, &why, Some(vc));
    let used = d.used_pct();
    stat(p, c[1], t!("Doluluk", "Used"), &carlui_core::lang::pct(used), &format!("{} / {}", bytes(d.total - d.free), bytes(d.total)), (used >= 75.0).then_some(if used >= 90.0 { RED } else { ORANGE }));
    stat(p, c[2], t!("Tür", "Type"), kind, &d.bus, None);
    // Sürücü bilgisi verirse çalışma süresi ya da toplam yazılan.
    match &d.health {
        Some(h) if h.written_bytes > 0.0 => stat(p, c[3], t!("Toplam yazılan", "Total written"), &bytes(h.written_bytes), &hours(h.hours), None),
        Some(h) if h.hours > 0 => stat(p, c[3], t!("Çalışma süresi", "Power-on time"), &hours(h.hours), "", None),
        _ => stat(p, c[3], t!("Çalışma süresi", "Power-on time"), "—", t!("okunamıyor", "unavailable"), None),
    }
    0.0
}

fn hours(h: u64) -> String {
    if h == 0 {
        String::new()
    } else {
        t!(format!("{h} saat"), format!("{h} hours"))
    }
}

fn speed_or_zero(b: f64) -> String {
    crate::pages::network::speed_or_zero(b)
}
