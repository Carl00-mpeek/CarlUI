//! Saniyede bir ölçüm ve son 60 saniye / 5 dakikanın geçmişi (grafikler için). Disk
//! listesi (model, sıcaklık, sağlık) cihazları açtığı için 10 saniyede bir
//! yenilenir; etkinlik ve hızlar her saniye.

use carlui_sys::{cpu, disk, gpu, net, ram, temp};
use std::collections::VecDeque;

/// Grafik geçmişi uzunluğu (örnek sayısı = saniye); ayardan gelir.
static LEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(60);

pub fn len() -> usize {
    LEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_len(secs: u32) {
    LEN.store((secs as usize).clamp(30, 600), std::sync::atomic::Ordering::Relaxed);
}

#[derive(Clone, Default)]
pub struct History(pub VecDeque<f32>);

impl History {
    pub fn push(&mut self, v: f32) {
        while self.0.len() >= len() {
            self.0.pop_front();
        }
        self.0.push_back(v);
    }
}

/// Görülen en düşük ve en yüksek sıcaklık (°C).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Range(pub Option<(f32, f32)>);

impl Range {
    /// 0 ve altı "okunamadı" demektir, aralığa girmez.
    pub fn add(&mut self, t: f32) {
        if t > 0.0 {
            self.0 = Some(self.0.map_or((t, t), |(lo, hi)| (lo.min(t), hi.max(t))));
        }
    }
}

/// CPU'nun sıcaklık aralığı, kaynak başına ayrı: okuyucu bir an susup yaklaşık
/// ACPI değerine düşülürse gerçek en düşük/en yüksek bozulmaz.
#[derive(Default)]
pub struct CpuRange {
    seen: Vec<(temp::Source, Range)>,
    last: temp::Source,
}

impl CpuRange {
    pub fn add(&mut self, source: temp::Source, t: f32) {
        if t <= 0.0 {
            return;
        }
        self.last = source;
        match self.seen.iter_mut().find(|(s, _)| *s == source) {
            Some((_, r)) => r.add(t),
            None => self.seen.push((source, Range(Some((t, t))))),
        }
    }

    /// Son okunan kaynağın aralığı.
    pub fn current(&self) -> Range {
        self.seen.iter().find(|(s, _)| *s == self.last).map(|(_, r)| *r).unwrap_or_default()
    }
}

pub struct Sampler {
    cpu: cpu::Cpu,
    meter: disk::Meter,
    ticks: u32,
    pub name: String,
    pub physical: u32,
    pub now: cpu::Sample,
    pub cpu_hist: History,
    pub core_hist: Vec<History>,
    pub temps: Option<temp::Temps>,
    /// Görev yöneticisi açıldığından beri görülen sıcaklık aralıkları.
    pub cpu_range: CpuRange,
    pub gpu_range: Range,
    pub gpu: Option<gpu::Gpu>,
    pub gpu_hist: History,
    pub vram_hist: History,
    pub ram: ram::Ram,
    pub ram_hist: History,
    pub disks: Vec<disk::Disk>,
    pub disk_hist: Vec<History>,
    /// Ağ: son ölçüm, alma/gönderme hızı (bayt/sn) ve geçmişleri (bayt/sn;
    /// grafikte en yüksek değere göre ölçeklenir).
    pub net: net::Link,
    net_prev: Option<(u64, u64, std::time::Instant)>,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub rx_hist: History,
    pub tx_hist: History,
}

impl Sampler {
    pub fn new() -> Self {
        let cpu = cpu::Cpu::new();
        let mut s = Self {
            name: cpu.name.clone(),
            physical: cpu.physical,
            cpu,
            meter: disk::Meter::new(),
            ticks: 0,
            now: Default::default(),
            cpu_hist: History::default(),
            core_hist: Vec::new(),
            temps: None,
            cpu_range: CpuRange::default(),
            gpu_range: Range::default(),
            gpu: None,
            gpu_hist: History::default(),
            vram_hist: History::default(),
            ram: Default::default(),
            ram_hist: History::default(),
            disks: disk::list(),
            disk_hist: Vec::new(),
            net: Default::default(),
            net_prev: None,
            rx_bps: 0.0,
            tx_bps: 0.0,
            rx_hist: History::default(),
            tx_hist: History::default(),
        };
        s.tick();
        s
    }

    pub fn tick(&mut self) {
        self.now = self.cpu.sample();
        self.cpu_hist.push(self.now.usage);
        self.core_hist.resize(self.now.cores.len(), History::default());
        for (h, c) in self.core_hist.iter_mut().zip(&self.now.cores) {
            h.push(c.usage);
        }
        self.temps = temp::read();
        if let Some(t) = &self.temps {
            self.cpu_range.add(t.source, t.package);
        }
        self.gpu = gpu::read();
        if let Some(g) = &self.gpu {
            self.gpu_range.add(g.temp);
            self.gpu_hist.push(g.load);
            self.vram_hist.push(if g.vram_total > 0.0 { (g.vram_used / g.vram_total * 100.0) as f32 } else { 0.0 });
        }
        self.ram = ram::read();
        self.ram_hist.push(self.ram.percent());
        self.ticks += 1;
        if self.ticks.is_multiple_of(10) {
            self.disks = disk::list();
        }
        self.meter.update(&mut self.disks);
        self.disk_hist.resize(self.disks.len(), History::default());
        for (h, d) in self.disk_hist.iter_mut().zip(&self.disks) {
            h.push(d.active);
        }
        self.net = net::link();
        let now = std::time::Instant::now();
        if let Some((rx, tx, at)) = self.net_prev {
            let dt = now.duration_since(at).as_secs_f64().max(0.2);
            // Sayaç geri giderse (bağdaştırıcı değişti) 0.
            self.rx_bps = self.net.rx.saturating_sub(rx) as f64 / dt;
            self.tx_bps = self.net.tx.saturating_sub(tx) as f64 / dt;
            self.rx_hist.push(self.rx_bps as f32);
            self.tx_hist.push(self.tx_bps as f32);
        }
        self.net_prev = Some((self.net.rx, self.net.tx, now));
    }

    /// Fiziksel çekirdeğin sıcaklığı (sürücü kuruluysa).
    /// Okuyucu sıcaklıkları fiziksel çekirdek numarası sırasıyla yazar.
    pub fn core_temp(&self, core: u32) -> Option<f32> {
        let mut ids: Vec<u32> = self.now.cores.iter().map(|c| c.core).collect();
        ids.sort();
        ids.dedup();
        let pos = ids.iter().position(|&c| c == core)?;
        self.temps.as_ref().and_then(|t| t.cores.get(pos).copied()).filter(|t| *t > 0.0)
    }
}

/// Mutlak değerli geçmişi (ör. bayt/sn) grafiğin 0..100 ölçeğine çevirir; tavan
/// en yüksek değer ama en az `floor` (boşta çizgi tavana yapışmasın).
pub fn scaled(h: &History, floor: f32) -> (VecDeque<f32>, f32) {
    let top = h.0.iter().copied().fold(floor, f32::max);
    (h.0.iter().map(|v| v / top * 100.0).collect(), top)
}

/// Grafiğin üstündeki süre yazısı ("60 saniye", "5 dakika").
pub fn span_label() -> String {
    let n = len();
    if n.is_multiple_of(60) && n >= 120 {
        t!(format!("{} dakika", n / 60), format!("{} minutes", n / 60))
    } else {
        t!(format!("{n} saniye"), format!("{n} seconds"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_tracks_min_and_max() {
        let mut r = Range::default();
        r.add(0.0);
        assert_eq!(r.0, None, "okunamayan değer sayılmaz");
        for t in [50.0, 42.0, 71.0, 0.0, 60.0] {
            r.add(t);
        }
        assert_eq!(r.0, Some((42.0, 71.0)));
    }

    #[test]
    fn cpu_range_keeps_sources_apart() {
        use temp::Source;
        let mut r = CpuRange::default();
        assert_eq!(r.current().0, None);
        r.add(Source::Msr, 45.0);
        r.add(Source::Msr, 80.0);
        r.add(Source::Acpi, 28.0);
        assert_eq!(r.current().0, Some((28.0, 28.0)));
        r.add(Source::Msr, 60.0);
        assert_eq!(r.current().0, Some((45.0, 80.0)), "ACPI değeri karışmaz");
    }

    #[test]
    fn history_keeps_last_n() {
        set_len(5);
        assert_eq!(len(), 30, "en az 30 saniye");
        set_len(10_000);
        assert_eq!(len(), 600, "en çok 10 dakika");
        set_len(60);
        let mut h = History::default();
        for i in 0..100 {
            h.push(i as f32);
        }
        assert_eq!(h.0.len(), 60);
        assert_eq!(h.0.front(), Some(&40.0));
        assert_eq!(h.0.back(), Some(&99.0));
    }
}
