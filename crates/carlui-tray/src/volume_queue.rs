//! Bu modül "ses kaydırıcısını hızlı çekince takılıyor" sorununu çözüyor.
//! Windows'a tek bir ses yazması yaklaşık 1 ms sürer; fare saniyede 1000'e
//! kadar hareket gönderdiği için arayüz iş parçacığı yazmaları beklemekten
//! çizime sıra veremiyordu. Yazmalar burada ayrı bir iş parçacığında yapılır:
//! beklerken yenisi gelen değer atlanır, sonuncusu mutlaka yazılır.

use carlui_core::quick::Volume;
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, Once},
    time::{Duration, Instant},
};
use windows::{
    core::AgileReference,
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, ISimpleAudioVolume},
        System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
    },
};

/// İki yazma turu arası: kulak farkı duymaz, ses hizmeti de boğulmaz.
const PACE: Duration = Duration::from_millis(8);

#[derive(Clone)]
pub enum Target {
    Master(AgileReference<IAudioEndpointVolume>),
    /// Bir uygulamanın bütün ses oturumları.
    App(Arc<Vec<AgileReference<ISimpleAudioVolume>>>),
}

struct Job<T> {
    /// Aynı anahtarlı bekleyen iş yenisiyle birleşir.
    key: String,
    to: T,
    volume: Option<f32>,
    muted: Option<bool>,
}

struct Queue<T> {
    waiting: Vec<Job<T>>,
    /// Alınmış ama henüz yazılmamış iş var.
    busy: bool,
}

impl<T> Queue<T> {
    fn push(&mut self, new: Job<T>) {
        match self.waiting.iter_mut().find(|j| j.key == new.key) {
            Some(j) => {
                j.to = new.to;
                j.volume = new.volume.or(j.volume);
                j.muted = new.muted.or(j.muted);
            }
            None => self.waiting.push(new),
        }
    }
}

static QUEUE: Mutex<Queue<Target>> = Mutex::new(Queue { waiting: Vec::new(), busy: false });
static WAKE: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Queue<Target>> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Değişikliği sıraya koyar ve hemen döner. `None` olan bilgi değişmez.
pub fn send(key: &str, to: Target, volume: Option<f32>, muted: Option<bool>) {
    static START: Once = Once::new();
    START.call_once(|| {
        std::thread::spawn(run);
    });
    lock().push(Job { key: key.into(), to, volume, muted });
    WAKE.notify_one();
}

/// Bekleyen yazmaların bitmesini en çok `limit` kadar bekler (süreç kapanırken).
pub fn finish(limit: Duration) {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        let q = lock();
        if q.waiting.is_empty() && !q.busy {
            return;
        }
        drop(q);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    loop {
        let jobs = {
            let mut q = WAKE.wait_while(lock(), |q| q.waiting.is_empty()).unwrap_or_else(|e| e.into_inner());
            q.busy = true;
            std::mem::take(&mut q.waiting)
        };
        jobs.iter().for_each(write);
        lock().busy = false;
        std::thread::sleep(PACE);
    }
}

fn write(j: &Job<Target>) {
    match &j.to {
        Target::Master(r) => {
            let Some(vol) = Volume::from_shared(r) else { return };
            if let Some(v) = j.volume {
                vol.set(v);
            }
            if let Some(m) = j.muted {
                vol.set_mute(m);
            }
        }
        Target::App(list) => {
            for c in list.iter().filter_map(|r| r.resolve().ok()) {
                unsafe {
                    if let Some(v) = j.volume {
                        let _ = c.SetMasterVolume(v, std::ptr::null());
                    }
                    if let Some(m) = j.muted {
                        let _ = c.SetMute(m, std::ptr::null());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(key: &str, volume: Option<f32>, muted: Option<bool>) -> Job<()> {
        Job { key: key.into(), to: (), volume, muted }
    }

    #[test]
    fn bekleyenlerden_yalniz_sonuncusu_yazilir() {
        let mut q = Queue { waiting: Vec::new(), busy: false };
        for n in 0..100 {
            q.push(job("ana", Some(n as f32 / 100.0), None));
        }
        q.push(job("discord.exe", Some(0.3), None));
        assert_eq!(q.waiting.len(), 2);
        assert_eq!(q.waiting[0].volume, Some(0.99));
        assert_eq!(q.waiting[1].volume, Some(0.3));
    }

    #[test]
    fn sessizden_cikarma_sonraki_harekette_kaybolmaz() {
        let mut q = Queue { waiting: Vec::new(), busy: false };
        q.push(job("a", Some(0.1), Some(false)));
        q.push(job("a", Some(0.2), None));
        assert_eq!((q.waiting[0].volume, q.waiting[0].muted), (Some(0.2), Some(false)));
        q.push(job("a", None, Some(true)));
        assert_eq!((q.waiting[0].volume, q.waiting[0].muted), (Some(0.2), Some(true)));
    }
}
