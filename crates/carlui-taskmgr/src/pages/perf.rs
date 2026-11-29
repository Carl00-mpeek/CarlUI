//! Performans: Windows Görev Yöneticisi'ndeki gibi tek ekranda her şey. Solda
//! CPU, GPU, bellek ve ağ küçük canlı grafikleri ve özet değerleriyle
//! alt alta; birine tıklayınca sağda o kaynağın ayrıntılı sayfası açılır
//! (CPU, RAM, GPU ve Ağ sayfalarının kendisi). Diskler ayrı "Diskler"
//! sekmesinde aynı düzende: solda her disk, sağda seçilenin ayrıntısı.

use crate::{
    draw::{bytes, Align, Painter, GREEN, R, TEXT},
    pages::{self, network},
    Act, App, Tab,
};
use std::collections::VecDeque;

const GAP: f32 = 6.0;

/// Performans sekmesinin alt sayfaları.
pub fn is_perf(t: Tab) -> bool {
    matches!(t, Tab::Cpu | Tab::Ram | Tab::Net | Tab::Gpu)
}

/// Soldaki bir kaynak satırı.
struct Item {
    act: Act,
    on: bool,
    title: String,
    l1: String,
    l2: String,
    hist: VecDeque<f32>,
    color: u32,
}

/// Liste ölçüleri: büyük ekranda geniş ve büyük yazılı; yalnızca düşük
/// çözünürlükte (bkz. `low_res`) eski sıkışık ölçüler.
struct Size {
    list_w: f32,
    row_max: f32,
    title: f32,
    sub: f32,
    line: f32,
    graph_max: f32,
}

fn size(app: &App, area: R) -> Size {
    if app.compact {
        Size { list_w: (area.w * 0.27).clamp(190.0, 250.0), row_max: 68.0, title: 13.5, sub: 11.5, line: 17.0, graph_max: 78.0 }
    } else {
        Size { list_w: (area.w * 0.30).clamp(260.0, 340.0), row_max: 84.0, title: 16.0, sub: 13.0, line: 19.0, graph_max: 104.0 }
    }
}

fn items(app: &App, accent: u32) -> Vec<Item> {
    let sm = &app.sampler;
    let mut v = Vec::new();
    if app.tab == Tab::Disk {
        return disk_items(app);
    }
    let temp = sm.temps.as_ref().filter(|t| t.package > 0.0).map(|t| format!(" ({:.0} °C)", t.package)).unwrap_or_default();
    v.push(Item {
        act: Act::Tab(Tab::Cpu),
        on: app.tab == Tab::Cpu,
        title: "CPU".into(),
        l1: format!("{} {:.2} GHz{temp}", carlui_core::lang::pct(sm.now.usage), sm.now.mhz / 1000.0),
        l2: String::new(),
        hist: sm.cpu_hist.0.clone(),
        color: accent,
    });
    if let Some(g) = &sm.gpu {
        let temp = if g.temp > 0.0 { format!(" ({:.0} °C)", g.temp) } else { String::new() };
        v.push(Item {
            act: Act::Tab(Tab::Gpu),
            on: app.tab == Tab::Gpu,
            title: "GPU".into(),
            l1: g.name.clone(),
            l2: format!("{}{temp}", carlui_core::lang::pct(g.load)),
            hist: sm.gpu_hist.0.clone(),
            color: GREEN,
        });
    }
    let r = &sm.ram;
    v.push(Item {
        act: Act::Tab(Tab::Ram),
        on: app.tab == Tab::Ram,
        title: t!("Bellek", "Memory").into(),
        l1: format!("{}/{} ({})", bytes(r.used), bytes(r.total), carlui_core::lang::pct(r.percent())),
        l2: String::new(),
        hist: sm.ram_hist.0.clone(),
        color: 0xB98CFF,
    });
    let n = &sm.net;
    let (hist, _) = crate::sample::scaled(&sm.rx_hist, network::FLOOR);
    v.push(Item {
        act: Act::Tab(Tab::Net),
        on: app.tab == Tab::Net,
        title: network::kind(app).into(),
        l1: if n.up { n.desc.clone() } else { t!("Bağlı değil", "Not connected").into() },
        l2: if n.up { format!("{} {} {} {}", t!("G:", "S:"), network::speed_or_zero(sm.tx_bps), t!("A:", "R:"), network::speed_or_zero(sm.rx_bps)) } else { String::new() },
        hist,
        color: 0xE8A33D,
    });
    v
}

/// "Diskler" sekmesinin listesi: her fiziksel disk ayrı satır.
fn disk_items(app: &App) -> Vec<Item> {
    let sm = &app.sampler;
    sm.disks
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let vols = d.volumes.join(" ");
            Item {
                act: Act::PerfDisk(i),
                on: app.perf_disk.min(sm.disks.len().saturating_sub(1)) == i,
                title: if vols.is_empty() { format!("Disk {}", d.index) } else { format!("Disk {} ({vols})", d.index) },
                l1: format!("{} · {}", if d.ssd { "SSD" } else { "HDD" }, d.bus),
                l2: carlui_core::lang::pct(d.active),
                hist: sm.disk_hist.get(i).map(|h| h.0.clone()).unwrap_or_default(),
                color: 0x5FD3C6,
            }
        })
        .collect()
}

pub fn paint(app: &App, p: &mut Painter, area: R) -> f32 {
    let sz = size(app, area);
    let list = R::new(area.x, area.y, sz.list_w, area.h);
    let items = items(app, p.accent);
    // Liste sığmazsa satırlar kısalır; çok kısalınca ikinci satır gizlenir.
    let h = ((list.h + GAP) / items.len().max(1) as f32 - GAP).clamp(40.0, sz.row_max);
    let two = sz.title + 6.0 + sz.line * 2.0 + 10.0;
    for (i, it) in items.iter().enumerate() {
        let r = R::new(list.x, list.y + i as f32 * (h + GAP), list.w, h);
        if r.bottom() > list.bottom() + 0.5 {
            break;
        }
        if it.on {
            p.round(r, 8.0, 0xFFFFFF, 0.10);
            p.round(R::new(r.x, r.y + 12.0, 3.0, r.h - 24.0), 1.5, it.color, 1.0);
        } else if p.hover(r) {
            p.round(r, 8.0, 0xFFFFFF, 0.05);
        }
        let gw = (h * 1.35).min(sz.graph_max);
        let g = R::new(r.x + 10.0, r.y + 8.0, gw, r.h - 16.0);
        p.graph(crate::sample::len(), g, &it.hist, it.color);
        let tx = g.right() + 12.0;
        let tw = r.right() - 8.0 - tx;
        let lines = if !it.l2.is_empty() && h >= two { 2 } else { 1 };
        let (line_h, title_h) = (sz.line, sz.title + 6.0);
        let top = r.y + (r.h - (title_h + line_h * lines as f32)) / 2.0;
        p.text(&it.title, R::new(tx, top, tw, title_h), sz.title, it.on, TEXT, 0.95, Align::Left);
        let l1 = if lines == 1 && !it.l2.is_empty() { &it.l2 } else { &it.l1 };
        p.text(&fit(p, l1, tw, sz.sub), R::new(tx, top + title_h, tw, line_h), sz.sub, false, TEXT, 0.6, Align::Left);
        if lines == 2 {
            p.text(&fit(p, &it.l2, tw, sz.sub), R::new(tx, top + title_h + line_h, tw, line_h), sz.sub, false, TEXT, 0.6, Align::Left);
        }
        p.hit(r, it.act.clone());
    }
    p.fill(R::new(list.right() + 11.0, area.y, 1.0, area.h), 0xFFFFFF, 0.07);
    let detail = R::new(list.right() + 24.0, area.y, area.right() - list.right() - 24.0, area.h);
    match app.tab {
        Tab::Ram => pages::ram::paint(app, p, detail),
        Tab::Disk => pages::disk::paint(app, p, detail),
        Tab::Net => network::paint(app, p, detail),
        Tab::Gpu => pages::gpu::paint(app, p, detail),
        _ => pages::cpu::paint(app, p, detail),
    }
}

/// Sığmayan metnin sonunu "…" ile keser.
fn fit(p: &Painter, s: &str, w: f32, size: f32) -> String {
    if p.fonts.width(s, size, false) <= w {
        return s.to_string();
    }
    let mut t: String = s.to_string();
    while !t.is_empty() && p.fonts.width(&format!("{t}…"), size, false) > w {
        t.pop();
    }
    format!("{}…", t.trim_end())
}
