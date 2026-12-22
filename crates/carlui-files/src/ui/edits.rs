//! Zip içinden açılan dosyalar: başka uygulamada kaydedilince arşive geri yazılır.
//!
//! Dosya geçici bir kopyadan açılır; kopyanın değişme zamanı ve boyutu
//! izlenir. Yazma bitince (iki bakış arasında değişmeyince) öğe arşivde
//! yenilenir. Pencere kapansa da uygulama açık kaldıkça izleme sürer (`linger`).

use super::*;
use std::time::Duration;
use windows::Win32::System::Threading::WaitForSingleObject;

/// Son değişiklikten sonra beklenen süre: uygulama hâlâ yazıyor olabilir.
const SETTLE: Duration = Duration::from_millis(400);
/// Yazılamayan değişiklik bu aralıkla yeniden denenir.
const RETRY: Duration = Duration::from_secs(5);
/// Hangi süreçte açıldığı bilinmeyen dosya, pencere kapandıktan sonra bu kadar izlenir.
const UNKNOWN: Duration = Duration::from_secs(2 * 3600);
/// Pencere kapandıktan sonra en uzun izleme.
const LONGEST: Duration = Duration::from_secs(12 * 3600);

/// (değişme zamanı, boyut)
pub(super) type Stamp = (u64, u64);

pub(super) fn stamp(p: &Path) -> Option<Stamp> {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| (m.last_write_time(), m.len()))
}

/// Dosyayı açan uygulamanın süreci.
struct Proc(HANDLE);

impl Drop for Proc {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) struct Edit {
    pub zip: PathBuf,
    pub inner: String,
    pub temp: PathBuf,
    /// Arşivdekiyle aynı olan hâl.
    saved: Stamp,
    /// Arşivin o andaki damgası: dışarıdan değişmediyse kopya yeniden kullanılır.
    zip_stamp: u64,
    /// Son görülen hâl ve ne zaman görüldüğü.
    last: (Stamp, Instant),
    retry: Option<Instant>,
    told: bool,
    proc: Option<Proc>,
    /// Süreç dosyayı açık olan örneğe devretmez: bitince düzenleme de bitmiştir.
    own: bool,
    opened: Instant,
}

impl Edit {
    fn dirty(&self) -> bool {
        stamp(&self.temp).is_some_and(|s| s != self.saved)
    }

    /// Yazılmaya hazır değişikliğin damgası.
    fn due(&mut self) -> Option<Stamp> {
        let now = stamp(&self.temp)?;
        if now != self.last.0 {
            self.last = (now, Instant::now());
        }
        let ready = now != self.saved && self.last.1.elapsed() >= SETTLE && self.retry.is_none_or(|t| Instant::now() >= t);
        ready.then_some(now)
    }

    fn done(&mut self, s: Stamp, ok: bool) {
        if ok {
            self.saved = s;
            self.zip_stamp = dir_stamp(&self.zip);
            self.retry = None;
            self.told = false;
        } else {
            self.retry = Some(Instant::now() + RETRY);
        }
    }

    /// Dosyayı açan uygulama hâlâ çalışıyor mu (`None`: bilinmiyor).
    fn running(&mut self) -> Option<bool> {
        let p = self.proc.as_ref()?;
        let on = unsafe { WaitForSingleObject(p.0, 0) } == WAIT_TIMEOUT;
        // Hemen biten süreç, dosyayı açık olan örneğe devretmiştir.
        if !on && !self.own && self.opened.elapsed() < Duration::from_secs(8) {
            self.proc = None;
            return None;
        }
        Some(on)
    }
}

impl Ui {
    /// Bu öğe zaten açılmışsa ve kopyası geçerliyse onu döndürür: kaydedilmemiş
    /// bir değişikliğin üstüne arşivdeki eski hâli çıkarılmasın.
    pub(super) fn open_copy(&self, zip: &Path, inner: &str) -> Option<PathBuf> {
        self.edits.iter().rev().find(|e| e.zip == zip && e.inner == inner && e.temp.exists() && (e.dirty() || e.zip_stamp == dir_stamp(zip))).map(|e| e.temp.clone())
    }

    /// Zip'ten çıkarılan kopyayı açar ve izlemeye başlar.
    pub(super) fn launch_copy(&mut self, zip: PathBuf, inner: String, temp: PathBuf, notepad: bool) {
        let known = self.edits.iter().position(|e| e.temp == temp);
        let before = stamp(&temp);
        let proc = if notepad { fsx::notepad(&temp) } else { fsx::launch(&temp) }.map(Proc);
        // Windows 11'in Not Defteri sekmelidir, dosyayı açık pencereye devredebilir.
        let own = notepad && !carlui_core::os::is_win11();
        if let Some(e) = known.map(|i| &mut self.edits[i]) {
            e.proc = proc;
            e.own = own;
            e.opened = Instant::now();
        } else if let Some(s) = before {
            let zip_stamp = dir_stamp(&zip);
            self.edits.push(Edit { zip, inner, temp, saved: s, zip_stamp, last: (s, Instant::now()), retry: None, told: false, proc, own, opened: Instant::now() });
        }
    }

    /// Kaydedilmiş bir değişiklik varsa arşive yazma işini başlatır.
    pub(super) fn sync_edits(&mut self) {
        for e in &mut self.edits {
            e.running();
        }
        if self.job.is_some() {
            return;
        }
        let Some((temp, s, zip, inner)) = self.edits.iter_mut().find_map(|e| e.due().map(|s| (e.temp.clone(), s, e.zip.clone(), e.inner.clone()))) else { return };
        let name = temp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.start(t!(format!("“{name}” arşive kaydediliyor"), format!("Saving “{name}” to the archive")), move |prog| (arc::zip_replace(&zip, &inner, &temp, prog), After::Saved { temp, stamp: s }));
    }

    /// Arşive yazma bitti; `true`: sonuç kullanıcıya gösterilsin.
    pub(super) fn edit_saved(&mut self, temp: &Path, s: Stamp, rep: &mut Report) -> bool {
        let Some(e) = self.edits.iter_mut().find(|e| e.temp == temp) else { return true };
        let ok = rep.failed.is_empty() && !rep.cancelled;
        e.done(s, ok);
        if ok {
            return true;
        }
        // Yeniden denenirken aynı hata her seferinde gösterilmez.
        rep.failed.push(t!(format!("Değişiklik şurada duruyor: {}", temp.display()), format!("Your change is kept at: {}", temp.display())));
        !std::mem::replace(&mut e.told, true)
    }
}

/// Pencere kapandıktan sonra: açık kalan dosyalar kaydedildikçe arşive yazılır.
/// Uygulamalar kapanınca (ya da süre dolunca) döner.
pub(super) fn linger(mut edits: Vec<Edit>) {
    let start = Instant::now();
    while start.elapsed() < LONGEST {
        edits.retain_mut(|e| {
            let on = e.running().unwrap_or(start.elapsed() < UNKNOWN);
            on || e.dirty()
        });
        if edits.is_empty() {
            return;
        }
        for e in &mut edits {
            if let Some(s) = e.due() {
                let rep = arc::zip_replace(&e.zip, &e.inner, &e.temp, &Progress::default());
                if !rep.failed.is_empty() {
                    warn!("arşive yazılamadı: {}", rep.failed.join("; "));
                }
                e.done(s, rep.failed.is_empty());
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
