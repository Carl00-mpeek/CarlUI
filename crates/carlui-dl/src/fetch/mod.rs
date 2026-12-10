//! Bir dosyayı yarım dosyaya indirir. Sunucu parça veriyorsa birden çok
//! bağlantıyla (bkz. `worker`), vermiyorsa ya da boyut bilinmiyorsa tek
//! bağlantıyla (bkz. `single`). Yeniden adlandırma çağıranın işi.

mod single;
mod worker;

use crate::{probe::Info, segments::Table, side};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Bir bağlantının en az indireceği bayt: küçük dosyayı 64 parçaya bölmek
/// yalnızca sunucuyu yorar.
pub const MIN_PER_CONN: u64 = 2 * 1024 * 1024;
const BUF: usize = 256 * 1024;
/// Ağ hatasında aynı parça için en çok deneme.
const RETRIES: u32 = 5;
/// Sunucu çok bağlantıyı reddedince inilen sayı.
pub const FALLBACK: usize = 8;

/// İndirmenin canlı durumu (arayüz okur) ve kumandası (arayüz yazar).
#[derive(Default)]
pub struct Ctl {
    pub got: AtomicU64,
    pub total: AtomicU64,
    /// Bayt/sn (f64 bitleri).
    pub speed: AtomicU64,
    /// Şu an açık bağlantı sayısı.
    pub conns: AtomicU32,
    pub cancel: AtomicBool,
    pub pause: AtomicBool,
    /// İstenen en çok bağlantı; indirme sürerken değiştirilebilir (0 = `fetch`e
    /// verilen). Sunucu fazlasını reddederse kendiliğinden `FALLBACK`e iner.
    pub want: AtomicUsize,
}

impl Ctl {
    pub fn speed(&self) -> f64 {
        f64::from_bits(self.speed.load(Ordering::Relaxed))
    }

    /// Bağlantı sayısını değiştirir (süren indirmede de geçerli).
    pub fn set_conns(&self, n: usize) {
        self.want.store(n.clamp(1, 64), Ordering::Relaxed);
    }

    fn want(&self) -> usize {
        self.want.load(Ordering::Relaxed).max(1)
    }

    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.pause.load(Ordering::Relaxed)
    }
}

#[derive(Debug, PartialEq)]
pub enum End {
    Done,
    Paused,
    Cancelled,
    Failed(String),
}

/// Parçalı indirmeyi bütünüyle durduran sebepler.
#[derive(Debug, Clone, PartialEq)]
enum Stop {
    /// Sunucu parça istemine tam dosyayla (200) yanıt verdi.
    NoRanges,
    /// Dosya sunucuda değişti (ETag, boyut ya da 416).
    Changed,
    Failed(String),
}

/// İndirir. `info` hemen önce yapılmış `probe` sonucudur.
pub fn fetch(info: &Info, part: &Path, conns: usize, ctl: &Ctl) -> End {
    let _ = ctl.want.compare_exchange(0, conns.clamp(1, 64), Ordering::Relaxed, Ordering::Relaxed);
    ctl.total.store(info.total, Ordering::Relaxed);
    if !(info.ranges && info.total > 0) {
        side::remove(part);
        return single::run(info, part, ctl);
    }
    let mut info = info.clone();
    for round in 0..2 {
        match segmented(&info, part, ctl) {
            Ok(end) => return end,
            Err(Stop::Failed(e)) => return End::Failed(e),
            Err(Stop::NoRanges) => {
                info!("sunucu parça vermedi; tek bağlantıyla baştan iniyor");
                side::remove(part);
                return single::run(&info, part, ctl);
            }
            Err(Stop::Changed) if round == 0 => {
                info!("dosya sunucuda değişti; baştan iniyor");
                side::remove(part);
                let _ = std::fs::remove_file(part);
                match crate::probe::probe(&info.url, &info.headers) {
                    Ok(fresh) if fresh.ranges && fresh.total > 0 => info = fresh,
                    Ok(fresh) => {
                        ctl.total.store(fresh.total, Ordering::Relaxed);
                        return single::run(&fresh, part, ctl);
                    }
                    Err(e) => return End::Failed(e.text()),
                }
                ctl.total.store(info.total, Ordering::Relaxed);
            }
            Err(Stop::Changed) => return End::Failed(t!("dosya indirilirken sunucuda değişti", "the file changed on the server").into()),
        }
    }
    End::Failed(t!("indirilemedi", "download failed").into())
}

/// Bağlantı sayısı: her bağlantıya en az `MIN_PER_CONN` düşecek kadar.
pub fn workers(total: u64, conns: usize) -> usize {
    ((total / MIN_PER_CONN) as usize).clamp(1, conns.max(1))
}

fn open(part: &Path, total: u64, validator: &str, n: usize) -> Result<(std::fs::File, Table), Stop> {
    let fail = |e: std::io::Error| Stop::Failed(format!("{}: {e}", t!("dosya açılamadı", "could not open the file")));
    if let Some(s) = side::load(part, total, validator) {
        let f = std::fs::OpenOptions::new().write(true).open(part).map_err(fail)?;
        info!("indirme kaldığı yerden sürüyor ({} parça)", s.segs.len());
        return Ok((f, Table::resume(&s.segs)));
    }
    let f = std::fs::File::create(part).map_err(fail)?;
    // Yer baştan ayrılır: disk dolarsa indirme başlamadan anlaşılır.
    f.set_len(total).map_err(|e| Stop::Failed(format!("{}: {e}", t!("diskte yer yok", "not enough disk space"))))?;
    Ok((f, Table::initial(total, n)))
}

fn segmented(info: &Info, part: &Path, ctl: &Ctl) -> Result<End, Stop> {
    let total = info.total;
    let n = workers(total, ctl.want());
    let (file, table) = open(part, total, &info.validator, n)?;
    let table = Mutex::new(table);
    let stop: Mutex<Option<Stop>> = Mutex::new(None);
    let alive = AtomicUsize::new(n);
    let snapshot = || side::Side { url: info.url.clone(), total, validator: info.validator.clone(), segs: table.lock().map(|t| t.snapshot()).unwrap_or_default() };
    ctl.got.store(table.lock().map(|t| t.written(total)).unwrap_or(0), Ordering::Relaxed);
    side::save(part, &snapshot());
    let job = worker::Job { info, file: &file, table: &table, stop: &stop, alive: &alive, ctl };
    std::thread::scope(|s| {

        for k in 0..n {
            let job = &job;
            // Bağlantılar azar azar açılır: sunucuya aynı anda 64 istek yağmasın.
            let delay = Duration::from_millis(k as u64 * 40);
            s.spawn(move || {
                std::thread::sleep(delay);
                job.run();
            });
        }
        let (mut mark, mut mark_got, mut saved) = (Instant::now(), ctl.got.load(Ordering::Relaxed), Instant::now());
        let mut speed = 0.0f64;
        while alive.load(Ordering::Relaxed) > 0 {
            std::thread::sleep(Duration::from_millis(200));
            let got = table.lock().map(|t| t.written(total)).unwrap_or(0);
            grow(s, &job, total);
            ctl.got.store(got, Ordering::Relaxed);
            let el = mark.elapsed().as_secs_f64();
            if el >= 1.0 {
                let now = got.saturating_sub(mark_got) as f64 / el;
                // Yumuşatma: hız sayısı her saniye zıplamasın.
                speed = if speed == 0.0 { now } else { speed * 0.6 + now * 0.4 };
                ctl.speed.store(speed.to_bits(), Ordering::Relaxed);
                (mark, mark_got) = (Instant::now(), got);
            }
            if saved.elapsed() >= Duration::from_secs(2) {
                side::save(part, &snapshot());
                saved = Instant::now();
            }
        }
    });
    ctl.speed.store(0f64.to_bits(), Ordering::Relaxed);
    ctl.conns.store(0, Ordering::Relaxed);
    let _ = file.sync_all();
    drop(file);
    let t = table.into_inner().unwrap_or_default();
    ctl.got.store(t.written(total), Ordering::Relaxed);
    if let Some(stop) = stop.into_inner().ok().flatten() {
        if let Stop::Failed(_) = stop {
            // Kalan kısım "Yeniden dene" ile sürdürülebilsin.
            side::save(part, &side::Side { url: info.url.clone(), total, validator: info.validator.clone(), segs: t.snapshot() });
        }
        return Err(stop);
    }
    if ctl.cancel.load(Ordering::Relaxed) {
        side::remove(part);
        let _ = std::fs::remove_file(part);
        return Ok(End::Cancelled);
    }
    if !t.finished() {
        side::save(part, &side::Side { url: info.url.clone(), total, validator: info.validator.clone(), segs: t.snapshot() });
        if ctl.pause.load(Ordering::Relaxed) {
            return Ok(End::Paused);
        }
        return Ok(End::Failed(t!("eksik indi", "incomplete download").into()));
    }
    side::remove(part);
    Ok(End::Done)
}

/// İstenen bağlantı sayısı arttıysa (ayardan) bir bağlantı daha açar; her
/// turda en çok bir tane, kalan iş yeni bağlantıya yetecekse.
fn grow<'s, 'e>(s: &'s std::thread::Scope<'s, 'e>, job: &'s worker::Job<'s>, total: u64) {
    if job.ctl.stopped() || job.stop.lock().map(|g| g.is_some()).unwrap_or(true) {
        return;
    }
    let want = workers(total, job.ctl.want());
    {
        let Ok(t) = job.table.lock() else { return };
        let alive = job.alive.load(Ordering::Relaxed);
        if alive == 0 || alive >= want || total.saturating_sub(t.written(total)) / MIN_PER_CONN <= alive as u64 {
            return;
        }
        job.alive.fetch_add(1, Ordering::Relaxed);
    }
    s.spawn(move || job.run());
}

/// Bekleme; durdurma isteği gelirse erken döner.
fn nap(ctl: &Ctl, secs: u64) {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until && !ctl.stopped() {
        std::thread::sleep(Duration::from_millis(100));
    }
}
