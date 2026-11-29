//! İşlem tablosu: çekirdekten gelen süreç listesinden (carlui_sys::process)
//! iki ölçüm arasındaki farkla CPU yüzdesi ve G/Ç hızı hesaplanır. Exe yolu
//! (pid, oluşturulma zamanı) başına bir kez okunur; aynı pid'i yeni bir süreç
//! alırsa yeniden okunur.

use crate::util::is_windows_path;
use carlui_sys::process;
use std::{collections::HashMap, time::Instant};

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub cpu: f32,
    pub mem: u64,
    pub io: f64,
    /// Ağ hızı (bayt/sn); yalnızca yönetici yetkisiyle ölçülür (bkz. `net`).
    pub net: f64,
    pub gpu: f32,
    pub threads: u32,
    pub suspended: bool,
    pub windows: bool,
}

pub struct Procs {
    prev: HashMap<u32, (i64, u64)>,
    net_prev: HashMap<u32, u64>,
    paths: HashMap<(u32, i64), String>,
    last: Instant,
    ncpu: f32,
    gpu: carlui_sys::gpu_procs::Meter,
    pub rows: Vec<Row>,
}

impl Procs {
    pub fn new() -> Self {
        let mut p = Self { prev: HashMap::new(), net_prev: HashMap::new(), paths: HashMap::new(), last: Instant::now(), ncpu: carlui_sys::cpu::logical_count().max(1) as f32, gpu: carlui_sys::gpu_procs::Meter::new(), rows: Vec::new() };
        p.tick();
        p
    }

    pub fn tick(&mut self) {
        let list = process::list();
        let gpu = self.gpu.read();
        let net = crate::net::totals();
        let dt = self.last.elapsed().as_secs_f64().max(0.05);
        self.last = Instant::now();
        let mut prev = HashMap::with_capacity(list.len());
        let mut rows = Vec::with_capacity(list.len());
        let mut live = HashMap::with_capacity(list.len());
        for p in list {
            let io = p.read_bytes + p.write_bytes;
            let (cpu, iops) = match self.prev.get(&p.pid) {
                Some(&(t, b)) if p.pid != 0 => (((p.cpu_time - t).max(0) as f64 / (dt * 1e7) / self.ncpu as f64 * 100.0) as f32, io.saturating_sub(b) as f64 / dt),
                _ => (0.0, 0.0),
            };
            prev.insert(p.pid, (p.cpu_time, io));
            let key = (p.pid, p.create_time);
            let path = match self.paths.get(&key) {
                Some(s) => s.clone(),
                None => {
                    
                    if p.pid <= 4 { String::new() } else { process::exe_path(p.pid) }
                }
            };
            live.insert(key, path.clone());
            if p.pid == 0 {
                continue;
            }
            rows.push(Row { windows: path.is_empty() || is_windows_path(&path), pid: p.pid, name: p.name, path, cpu: cpu.clamp(0.0, 100.0), mem: p.working_set, io: iops, net: net_rate(&self.net_prev, &net, p.pid, self.prev.contains_key(&p.pid), dt), gpu: gpu.get(&p.pid).copied().unwrap_or(0.0), threads: p.threads, suspended: p.suspended });
        }
        self.paths = live;
        self.prev = prev;
        crate::net::retain(|pid| self.prev.contains_key(&pid));
        self.net_prev = net;
        self.rows = rows;
    }
}

/// İki ölçüm arasındaki ağ hızı. Önceki ölçümde sayacı olmayan ama yaşayan
/// (`seen`) süreç için önceki değer 0 sayılır; yeni süreçte 0.
fn net_rate(prev: &HashMap<u32, u64>, now: &HashMap<u32, u64>, pid: u32, seen: bool, dt: f64) -> f64 {
    match (prev.get(&pid), now.get(&pid)) {
        (Some(a), Some(b)) => b.saturating_sub(*a) as f64 / dt,
        (None, Some(b)) if seen => *b as f64 / dt,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::net_rate;
    use std::collections::HashMap;

    #[test]
    fn network_rate_between_samples() {
        let prev: HashMap<u32, u64> = [(1, 1000), (2, 500)].into();
        let now: HashMap<u32, u64> = [(1, 3000), (2, 100), (3, 800)].into();
        assert_eq!(net_rate(&prev, &now, 1, true, 2.0), 1000.0);
        // Sayaç geri gittiyse (süreç yeniden başladı) negatif hız çıkmaz.
        assert_eq!(net_rate(&prev, &now, 2, true, 1.0), 0.0);
        // Önceden görülen süreç: önceki değer 0; yeni süreç: 0.
        assert_eq!(net_rate(&prev, &now, 3, true, 1.0), 800.0);
        assert_eq!(net_rate(&prev, &now, 3, false, 1.0), 0.0);
        assert_eq!(net_rate(&prev, &now, 9, true, 1.0), 0.0);
    }
}
